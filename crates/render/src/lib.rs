//! Draws a document into an RGBA buffer. The same code serves the screen and export.

#![cfg_attr(test, allow(clippy::unwrap_used))]

mod marks;
#[cfg(test)]
mod tests;

pub use marks::Mark;

use flare_model::kurbo::{self, Affine, BezPath, Circle, Point, Rect, Shape as _};
use flare_model::{Color, Content, Document, ImageSpec, Node, NodeId, Paint, Style, TextSpec};
use std::collections::HashMap;
use std::sync::Arc;
use vello_cpu::peniko::{self, Gradient, ImageQuality, ImageSampler};
use vello_cpu::{Image, ImageSource, Pixmap, RenderContext, Resources};

/// The area around the canvas, in the dark theme.
pub const PASTEBOARD: Color = Color([0x33, 0x33, 0x36, 0xff]);
const ACCENT: Color = Color([0x2f, 0x8c, 0xff, 0xff]);
const GUIDE: Color = Color([0x12, 0xc8, 0xc8, 0xff]);
const GRID: Color = Color([0x80, 0x80, 0x80, 0x50]);
const CHECK: Color = Color([0xcc, 0xcc, 0xcc, 0xff]);
/// Largest side of an exported picture or of a placed one.
pub const MAX_PIXELS: u32 = 16_384;
/// Most pixels in an exported picture: the engine's memory holds about this many safely.
pub const MAX_AREA: u64 = 1 << 26;

/// Maps document to buffer pixels: `pixel = document * scale + (tx, ty)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// Buffer pixels per document pixel.
    pub scale: f64,
    /// Buffer x of the document origin.
    pub tx: f64,
    /// Buffer y of the document origin.
    pub ty: f64,
}

impl View {
    fn is_usable(self) -> bool {
        self.scale.is_finite() && self.scale > 0.0 && self.tx.is_finite() && self.ty.is_finite()
    }

    fn transform(self) -> Affine {
        Affine::new([self.scale, 0.0, 0.0, self.scale, self.tx, self.ty])
    }
}

/// What to show on screen besides the document.
#[derive(Debug, Clone, Default)]
pub struct Screen<'a> {
    /// Editing marks.
    pub marks: &'a [Mark],
    /// Grid spacing in document pixels.
    pub grid: Option<f64>,
    /// Show the document as its exported pixels would look when enlarged.
    pub pixel_preview: bool,
    /// Color around the canvas; the dark theme's when not given.
    pub pasteboard: Option<Color>,
    /// Screen pixels per interface point, to size the marks.
    pub ratio: f64,
    /// An object left out, such as text while it is being typed.
    pub hide: Option<NodeId>,
}

/// Lays out text as outlines in the text box's own coordinates.
pub trait Outlines {
    /// The glyphs of a text object.
    fn outline(&mut self, text: &TextSpec) -> BezPath;
}

/// Draws no text.
pub struct NoText;

impl Outlines for NoText {
    fn outline(&mut self, _: &TextSpec) -> BezPath {
        BezPath::new()
    }
}

/// Keeps its buffers between frames. Nothing drawn is cached: each frame reads the objects.
pub struct Renderer {
    context: RenderContext,
    resources: Resources,
    pixmap: Pixmap,
    /// Decoded pictures ready to paint, by the address of their asset.
    pictures: HashMap<usize, Arc<Pixmap>>,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

fn color(Color([r, g, b, a]): Color) -> peniko::Color {
    peniko::Color::from_rgba8(r, g, b, a)
}

/// Sets a fill or line paint; gradient positions are fractions of `area`.
fn set_paint(context: &mut RenderContext, paint: &Paint, area: Rect) {
    let place = |f: Point| Point::new(area.x0 + f.x * area.width(), area.y0 + f.y * area.height());
    let stops = |stops: &[flare_model::GradientStop]| {
        let mut list: Vec<(f32, peniko::Color)> = stops
            .iter()
            .map(|s| (s.offset.clamp(0.0, 1.0) as f32, color(s.color)))
            .collect();
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        list
    };
    match paint {
        Paint::Solid { color: c } => context.set_paint(color(*c)),
        Paint::Linear { from, to, stops: s } | Paint::Radial { from, to, stops: s } => {
            let list = stops(s);
            if list.len() < 2 {
                let only = list.first().map_or(peniko::Color::TRANSPARENT, |s| s.1);
                context.set_paint(only);
                return;
            }
            let (a, b) = (place(*from), place(*to));
            let gradient = if matches!(paint, Paint::Linear { .. }) {
                Gradient::new_linear(a, b)
            } else {
                Gradient::new_radial(a, (a.distance(b) as f32).max(0.01))
            };
            context.set_paint(gradient.with_stops(list.as_slice()));
        }
    }
}

fn paint_path(context: &mut RenderContext, path: &BezPath, style: &Style, area: Rect) {
    if let Some(fill) = &style.fill {
        set_paint(context, fill, area);
        context.fill_path(path);
    }
    if let Some(stroke) = style.stroke.as_ref().filter(|s| s.width > 0.0) {
        set_paint(context, &stroke.paint, area);
        context.set_stroke(kurbo::Stroke::new(stroke.width));
        context.stroke_path(path);
    }
}

/// Everything needed while walking the document.
struct Walk<'a> {
    context: &'a mut RenderContext,
    pictures: &'a mut HashMap<usize, Arc<Pixmap>>,
    document: &'a Document,
    text: &'a mut dyn Outlines,
    /// The part on screen, in buffer pixels.
    screen: Rect,
    drawn: u32,
    hide: Option<NodeId>,
}

impl Walk<'_> {
    fn picture(&mut self, spec: &ImageSpec) -> Option<Arc<Pixmap>> {
        let asset = self.document.images.get(&spec.image)?;
        let key = Arc::as_ptr(asset) as usize;
        if let Some(found) = self.pictures.get(&key) {
            return Some(found.clone());
        }
        let width = u16::try_from(asset.width).ok()?;
        let height = u16::try_from(asset.height).ok()?;
        if asset.rgba.len() != usize::from(width) * usize::from(height) * 4 {
            return None;
        }
        let mut pixmap = Pixmap::new(width, height);
        for (out, p) in pixmap
            .data_mut()
            .iter_mut()
            .zip(asset.rgba.as_chunks::<4>().0)
        {
            let a = u16::from(p[3]);
            let pre = |c: u8| ((u16::from(c) * a + 127) / 255) as u8;
            (out.r, out.g, out.b, out.a) = (pre(p[0]), pre(p[1]), pre(p[2]), p[3]);
        }
        pixmap.recompute_may_have_transparency();
        let pixmap = Arc::new(pixmap);
        self.pictures.insert(key, pixmap.clone());
        Some(pixmap)
    }

    fn node(&mut self, node: &Node, parent: Affine) {
        if !node.visible || node.opacity <= 0.0 || self.hide == Some(node.id) {
            return;
        }
        let to = parent * node.transform;
        let faded = node.opacity < 1.0;
        if let Content::Group { children, .. } = &node.content {
            if faded {
                self.context.push_opacity_layer(node.opacity as f32);
            }
            children.iter().for_each(|c| self.node(c, to));
            if faded {
                self.context.pop_layer();
            }
            return;
        }
        // The outline is needed both to skip what is off screen and to draw.
        let (outline, area) = match &node.content {
            Content::Shape { geometry, .. } => {
                let outline = geometry.outline();
                let area = outline.bounding_box();
                (outline, area)
            }
            _ => (BezPath::new(), node.local_box().unwrap_or_default()),
        };
        let reach = node
            .style()
            .and_then(|s| s.stroke.as_ref())
            .map_or(0.0, |s| s.width.max(0.0) * 2.0);
        // Glyphs may overhang their box.
        let spill = match &node.content {
            Content::Text { text, .. } => text.size,
            _ => 0.0,
        };
        let covered = to.transform_rect_bbox(area.inflate(reach + spill, reach + spill));
        if !covered.overlaps(self.screen) {
            return;
        }
        if faded {
            self.context.push_opacity_layer(node.opacity as f32);
        }
        self.context.set_transform(to);
        match &node.content {
            Content::Shape { style, .. } => paint_path(self.context, &outline, style, area),
            Content::Text { text, style } => {
                let glyphs = self.text.outline(text);
                paint_path(self.context, &glyphs, style, area);
            }
            Content::Image { image } => {
                if let Some(pixmap) = self.picture(image) {
                    let crop = image.crop;
                    let kx = image.width / crop.width().max(1e-9);
                    let ky = image.height / crop.height().max(1e-9);
                    self.context.set_transform(
                        to * Affine::scale_non_uniform(kx, ky)
                            * Affine::translate(-crop.origin().to_vec2()),
                    );
                    self.context.set_paint(Image {
                        image: ImageSource::Pixmap(pixmap),
                        sampler: ImageSampler {
                            quality: ImageQuality::Medium,
                            ..Default::default()
                        },
                    });
                    self.context.fill_rect(&crop);
                }
            }
            Content::Group { .. } => {}
        }
        if faded {
            self.context.pop_layer();
        }
        self.drawn += 1;
    }

    /// The canvas color and every layer, clipped to the canvas.
    fn document(&mut self, view: Affine) {
        let canvas = self.document.canvas();
        self.context.set_transform(view);
        self.context.set_paint(color(self.document.background));
        self.context.fill_rect(&canvas);
        self.context.push_clip_path(&canvas.to_path(0.1));
        let document = self.document;
        document.layers.iter().for_each(|l| self.node(l, view));
        self.context.pop_clip();
    }
}

impl Renderer {
    /// A renderer with a one pixel buffer; it grows on the first frame.
    pub fn new() -> Self {
        Renderer {
            context: RenderContext::new(1, 1),
            resources: Resources::new(),
            pixmap: Pixmap::new(1, 1),
            pictures: HashMap::new(),
        }
    }

    /// The last frame: `width * height * 4` bytes, opaque RGBA.
    pub fn pixels(&self) -> &[u8] {
        self.pixmap.data_as_u8_slice()
    }

    /// The color of one pixel of the last frame.
    pub fn pixel(&self, x: f64, y: f64) -> Option<Color> {
        let (w, h) = (
            f64::from(self.pixmap.width()),
            f64::from(self.pixmap.height()),
        );
        if !(x >= 0.0 && y >= 0.0 && x < w && y < h) {
            return None;
        }
        let i = (y as usize * usize::from(self.pixmap.width()) + x as usize) * 4;
        let p = self.pixels().get(i..i + 4)?;
        Some(Color([p[0], p[1], p[2], p[3]]))
    }

    fn size(&mut self, width: u16, height: u16) {
        if (self.context.width(), self.context.height()) != (width, height) {
            self.context = RenderContext::new(width, height);
            self.pixmap = Pixmap::new(width, height);
        }
        self.context.reset();
    }

    fn finish(&mut self) {
        self.context.flush();
        self.context.render(&mut self.pixmap, &mut self.resources);
    }

    /// Draws a frame and returns the number of objects drawn. With no document, or an unusable
    /// view, only the area around the canvas is drawn.
    pub fn render(
        &mut self,
        document: Option<&Document>,
        text: &mut dyn Outlines,
        view: View,
        width: u16,
        height: u16,
        screen: &Screen,
    ) -> u32 {
        let (width, height) = (width.max(1), height.max(1));
        let shown = Rect::new(0.0, 0.0, width.into(), height.into());
        let document = document.filter(|_| view.is_usable());
        let transform = view.transform();
        // For pixel preview, first draw the visible part at the document's own resolution.
        let preview = document
            .filter(|_| screen.pixel_preview && view.scale > 1.0)
            .and_then(|d| {
                let area = transform
                    .inverse()
                    .transform_rect_bbox(shown)
                    .intersect(d.canvas())
                    .expand();
                let (w, h) = (area.width() as u16, area.height() as u16);
                if w == 0 || h == 0 {
                    return None;
                }
                let pixels =
                    self.draw_plain(d, text, Affine::translate(-area.origin().to_vec2()), w, h);
                Some((area, Arc::new(pixels)))
            });

        self.size(width, height);
        self.context
            .set_paint(color(screen.pasteboard.unwrap_or(PASTEBOARD)));
        self.context.fill_rect(&shown);
        let mut drawn = 0;
        if let Some(document) = document {
            let canvas = document.canvas();
            let visible = transform.transform_rect_bbox(canvas).intersect(shown);
            if visible.width() > 0.0 && visible.height() > 0.0 {
                if document.background.0[3] < 255 {
                    checkerboard(&mut self.context, visible, 8.0 * screen.ratio.max(1.0));
                }
                if let Some((area, pixels)) = preview {
                    self.context
                        .set_transform(transform * Affine::translate(area.origin().to_vec2()));
                    let part = Rect::new(0.0, 0.0, pixels.width().into(), pixels.height().into());
                    self.context.set_paint(Image {
                        image: ImageSource::Pixmap(pixels),
                        sampler: ImageSampler {
                            quality: ImageQuality::Low,
                            ..Default::default()
                        },
                    });
                    self.context.fill_rect(&part);
                } else {
                    let mut walk = Walk {
                        context: &mut self.context,
                        pictures: &mut self.pictures,
                        document,
                        text,
                        screen: shown,
                        drawn: 0,
                        hide: screen.hide,
                    };
                    walk.document(transform);
                    drawn = walk.drawn;
                }
                if let Some(step) = screen.grid.filter(|&g| g * view.scale >= 4.0) {
                    grid(&mut self.context, transform, canvas, shown, step);
                }
            }
            marks(&mut self.context, screen, transform, shown);
        }
        self.finish();
        drawn
    }

    /// The document alone on a clear background.
    fn draw_plain(
        &mut self,
        document: &Document,
        text: &mut dyn Outlines,
        view: Affine,
        width: u16,
        height: u16,
    ) -> Pixmap {
        let mut context = RenderContext::new(width, height);
        let mut walk = Walk {
            context: &mut context,
            pictures: &mut self.pictures,
            document,
            text,
            screen: Rect::new(0.0, 0.0, width.into(), height.into()),
            drawn: 0,
            hide: None,
        };
        walk.document(view);
        context.flush();
        let mut pixmap = Pixmap::new(width, height);
        context.render(&mut pixmap, &mut self.resources);
        pixmap
    }

    /// The exported picture at `scale`: width, height and straight RGBA. With `matte`, clear
    /// areas are filled with it, as formats without transparency need.
    pub fn export(
        &mut self,
        document: &Document,
        text: &mut dyn Outlines,
        scale: f64,
        matte: Option<Color>,
    ) -> Option<(u32, u32, Vec<u8>)> {
        let side = |v: f64| {
            let pixels = (v * scale).round();
            (pixels >= 1.0 && pixels <= f64::from(MAX_PIXELS)).then_some(pixels as u16)
        };
        let (width, height) = (side(document.width)?, side(document.height)?);
        if u64::from(width) * u64::from(height) > MAX_AREA {
            return None;
        }
        let pixmap = self.draw_plain(document, text, Affine::scale(scale), width, height);
        let mut out = Vec::with_capacity(usize::from(width) * usize::from(height) * 4);
        for p in pixmap.data() {
            match matte {
                Some(Color([r, g, b, _])) => {
                    let under = |top: u8, base: u8| {
                        let base = u16::from(base) * u16::from(255 - p.a);
                        top.saturating_add(((base + 127) / 255) as u8)
                    };
                    out.extend([under(p.r, r), under(p.g, g), under(p.b, b), 255]);
                }
                None => {
                    let straight = |c: u8| match p.a {
                        0 => 0,
                        a => {
                            ((u32::from(c) * 255 + u32::from(a) / 2) / u32::from(a)).min(255) as u8
                        }
                    };
                    out.extend([straight(p.r), straight(p.g), straight(p.b), p.a]);
                }
            }
        }
        Some((u32::from(width), u32::from(height), out))
    }

    /// Forgets prepared pictures of closed documents.
    pub fn forget_pictures(&mut self) {
        self.pictures.clear();
    }
}

fn checkerboard(context: &mut RenderContext, area: Rect, size: f64) {
    context.set_transform(Affine::IDENTITY);
    context.set_paint(color(Color::WHITE));
    context.fill_rect(&area);
    context.set_paint(color(CHECK));
    let columns = (area.width() / size).ceil() as u32;
    let rows = (area.height() / size).ceil() as u32;
    for row in 0..rows {
        for column in (row % 2..columns).step_by(2) {
            let (x, y) = (
                area.x0 + f64::from(column) * size,
                area.y0 + f64::from(row) * size,
            );
            context.fill_rect(&Rect::new(x, y, x + size, y + size).intersect(area));
        }
    }
}

fn grid(context: &mut RenderContext, view: Affine, canvas: Rect, shown: Rect, step: f64) {
    let area = view.inverse().transform_rect_bbox(shown).intersect(canvas);
    context.set_transform(Affine::IDENTITY);
    context.set_paint(color(GRID));
    let on_screen = view.transform_rect_bbox(area);
    let mut x = (area.x0 / step).ceil() * step;
    while x <= area.x1 {
        let at = (view * Point::new(x, 0.0)).x.floor();
        context.fill_rect(&Rect::new(at, on_screen.y0, at + 1.0, on_screen.y1));
        x += step;
    }
    let mut y = (area.y0 / step).ceil() * step;
    while y <= area.y1 {
        let at = (view * Point::new(0.0, y)).y.floor();
        context.fill_rect(&Rect::new(on_screen.x0, at, on_screen.x1, at + 1.0));
        y += step;
    }
}

fn marks(context: &mut RenderContext, screen: &Screen, view: Affine, shown: Rect) {
    let px = screen.ratio.max(1.0);
    for mark in screen.marks {
        context.set_transform(Affine::IDENTITY);
        context.set_stroke(kurbo::Stroke::new(px));
        context.set_paint(color(ACCENT));
        match mark {
            Mark::Outline(path) => context.stroke_path(&(view * path.clone())),
            Mark::Line(a, b) => {
                context.stroke_path(&kurbo::Line::new(view * *a, view * *b).to_path(0.1));
            }
            Mark::Marquee(r) => {
                let dashed = kurbo::Stroke::new(px).with_dashes(0.0, [4.0 * px, 3.0 * px]);
                context.set_stroke(dashed);
                context.stroke_path(&view.transform_rect_bbox(*r).to_path(0.1));
            }
            Mark::Handle { at, active } => {
                let r = Rect::from_center_size(view * *at, (7.0 * px, 7.0 * px));
                context.set_paint(color(if *active { ACCENT } else { Color::WHITE }));
                context.fill_rect(&r);
                context.set_paint(color(ACCENT));
                context.stroke_path(&r.to_path(0.1));
            }
            Mark::Knob { at } => {
                let circle = Circle::new(view * *at, 3.5 * px).to_path(0.1);
                context.set_paint(color(Color::WHITE));
                context.fill_path(&circle);
                context.set_paint(color(ACCENT));
                context.stroke_path(&circle);
            }
            Mark::Guide { vertical, position } => {
                context.set_paint(color(GUIDE));
                let at = view * Point::new(*position, *position);
                let line = if *vertical {
                    Rect::new(at.x.floor(), shown.y0, at.x.floor() + px, shown.y1)
                } else {
                    Rect::new(shown.x0, at.y.floor(), shown.x1, at.y.floor() + px)
                };
                context.fill_rect(&line);
            }
        }
    }
}
