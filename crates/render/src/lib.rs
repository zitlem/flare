//! Draws a document into an RGBA buffer. The same code serves the screen and export.

#![cfg_attr(test, allow(clippy::unwrap_used))]

mod filters;
mod gradient;
mod marks;
#[cfg(test)]
mod tests;

pub use gradient::{Filled, gradient_image};
pub use marks::Mark;

use flare_model::kurbo::{self, Affine, BezPath, Circle, Point, Rect, Shape as _};
use flare_model::{
    Blend, Cap, Color, Content, Document, Effect, ImageSpec, Join, Node, NodeId, Paint, Smoothing,
    Stroke, Style, TextSpec, arrow_size,
};
use flare_model::{BoolOp, StrokeAlign, TEXTURE_SIDE, combine_paths, surround};
use std::collections::HashMap;
use std::sync::Arc;
use vello_cpu::filter_effects::{EdgeMode, Filter, FilterPrimitive};
use vello_cpu::peniko::{
    self, BlendMode, Compose, Fill, Gradient, ImageQuality, ImageSampler, Mix,
};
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
    /// Show the state before this one faintly underneath.
    pub onion: bool,
}

/// Lays out text as outlines in the text box's own coordinates.
pub trait Outlines {
    /// The glyphs apart by color; `None` is the text object's own paint.
    fn colored(&mut self, text: &TextSpec) -> Vec<(Option<Color>, BezPath)> {
        vec![(None, self.outline(text))]
    }

    /// The same glyphs apart letter by letter.
    fn letters(&mut self, text: &TextSpec) -> Vec<(Option<Color>, BezPath)> {
        self.colored(text)
    }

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
    pictures: Pictures,
    /// Bitmap objects ready to paint, by node, with the version each was made from.
    bitmaps: Bitmaps,
    effects: Effects,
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
fn set_paint(
    context: &mut RenderContext,
    paint: &Paint,
    area: Rect,
    pattern: Option<&Arc<Pixmap>>,
) {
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
        Paint::Pattern { scale, .. } => {
            let Some(pixmap) = pattern else {
                context.set_paint(peniko::Color::TRANSPARENT);
                return;
            };
            let scale = scale.clamp(0.01, 100.0);
            context.set_paint_transform(
                Affine::translate(area.origin().to_vec2()) * Affine::scale(scale),
            );
            context.set_paint(Image {
                image: ImageSource::Pixmap(pixmap.clone()),
                sampler: ImageSampler {
                    x_extend: peniko::Extend::Repeat,
                    y_extend: peniko::Extend::Repeat,
                    quality: ImageQuality::Medium,
                    ..Default::default()
                },
            });
        }
        // Painted by `set_shaped`, which has the outline.
        Paint::Shaped { .. } => context.set_paint(peniko::Color::TRANSPARENT),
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

/// A color after the adjustments of the objects it is inside.
pub fn adjusted(color: Color, adjust: &[[f64; 3]]) -> Color {
    let mut rgb = [color.0[0], color.0[1], color.0[2]].map(f64::from);
    for &[brightness, contrast, saturation] in adjust {
        let gray = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
        rgb = rgb.map(|c| {
            let c = gray + (c - gray) * (1.0 + saturation.clamp(-1.0, 1.0));
            let c = (c - 128.0) * (1.0 + contrast.clamp(-1.0, 1.0)) + 128.0;
            c + brightness.clamp(-1.0, 1.0) * 255.0
        });
        rgb = rgb.map(|c| c.clamp(0.0, 255.0));
    }
    let [r, g, b] = rgb.map(|c| c.round() as u8);
    Color([r, g, b, color.0[3]])
}

fn adjusted_paint(paint: &Paint, adjust: &[[f64; 3]]) -> Paint {
    let mut paint = paint.clone();
    if !adjust.is_empty() {
        if let Paint::Solid { color } = &mut paint {
            *color = adjusted(*color, adjust);
        }
        for s in paint.stops_mut().into_iter().flatten() {
            s.color = adjusted(s.color, adjust);
        }
    }
    paint
}

/// Like `set_paint`, for a paint that may need the outline it fills.
#[allow(clippy::too_many_arguments)]
fn set_paint_for(
    context: &mut RenderContext,
    paint: &Paint,
    area: Rect,
    pattern: Option<&Arc<Pixmap>>,
    path: &BezPath,
    reach: f64,
    scale: f64,
) {
    let Paint::Shaped {
        shape,
        from,
        to,
        cross,
        stops,
    } = paint
    else {
        set_paint(context, paint, area, pattern);
        return;
    };
    let place = |f: &Point| Point::new(area.x0 + f.x * area.width(), area.y0 + f.y * area.height());
    let filled = gradient_image(
        *shape,
        place(from),
        place(to),
        *cross,
        stops,
        path,
        gradient::cover(path, reach),
        scale,
    );
    let ready = filled.and_then(|f| {
        let pixels = pixmap(f.width.into(), f.height.into(), &f.rgba, &[])?;
        Some((f.area, f.width, pixels))
    });
    let Some((covered, width, pixels)) = ready else {
        context.set_paint(peniko::Color::TRANSPARENT);
        return;
    };
    context.set_paint_transform(
        Affine::translate(covered.origin().to_vec2())
            * Affine::scale(covered.width() / f64::from(width)),
    );
    context.set_paint(Image {
        image: ImageSource::Pixmap(pixels),
        sampler: ImageSampler {
            quality: ImageQuality::Medium,
            ..Default::default()
        },
    });
}

fn line_style(stroke: &Stroke) -> kurbo::Stroke {
    let cap = match stroke.cap {
        Cap::Butt => kurbo::Cap::Butt,
        Cap::Round => kurbo::Cap::Round,
        Cap::Square => kurbo::Cap::Square,
    };
    let join = match stroke.join {
        Join::Miter => kurbo::Join::Miter,
        Join::Round => kurbo::Join::Round,
        Join::Bevel => kurbo::Join::Bevel,
    };
    let style = kurbo::Stroke::new(stroke.width)
        .with_caps(cap)
        .with_join(join);
    match stroke.dash {
        Some([on, off]) if on >= 0.0 && off > 0.0 && on + off >= 0.5 => {
            style.with_dashes(0.0, [on, off])
        }
        _ => style,
    }
}

/// The area a line covers, as a path to fill.
pub fn line_path(path: &BezPath, stroke: &Stroke) -> BezPath {
    let options = kurbo::StrokeOpts::default();
    let align = stroke.align_on(path);
    // A one-sided line is a wider line with the other half taken away.
    let style = line_style(&stroke.drawn(align));
    let line = kurbo::stroke(path.elements().iter().copied(), &style, &options, 0.05);
    match align {
        StrokeAlign::Center => line,
        StrokeAlign::Inside => combine_paths(&line, path, BoolOp::Intersect),
        StrokeAlign::Outside => combine_paths(&line, path, BoolOp::Subtract),
    }
}

/// Triangles at the ends of the open runs of a path, pointing along it.
pub fn arrowheads(path: &BezPath, stroke: &Stroke) -> BezPath {
    let size = arrow_size(stroke.width);
    let mut heads = BezPath::new();
    let mut head = |end: Point, from: Point| {
        let along = end - from;
        if along.hypot() < 1e-9 {
            return;
        }
        let along = along / along.hypot();
        let across = kurbo::Vec2::new(-along.y, along.x);
        // The tip reaches a little past the end, so that the line does not show beyond it.
        let tip = end + along * (size * 0.4);
        heads.move_to(tip);
        heads.line_to(tip - along * size + across * (size * 0.5));
        heads.line_to(tip - along * size - across * (size * 0.5));
        heads.close_path();
    };
    let mut runs: Vec<(Vec<kurbo::PathSeg>, bool)> = Vec::new();
    for element in path.elements() {
        if matches!(element, kurbo::PathEl::MoveTo(_)) {
            runs.push((Vec::new(), false));
        }
    }
    let mut at = 0;
    let mut start = Point::ZERO;
    let mut last = Point::ZERO;
    for element in path.elements() {
        let segment = match *element {
            kurbo::PathEl::MoveTo(p) => {
                (start, last) = (p, p);
                at += 1;
                continue;
            }
            kurbo::PathEl::LineTo(p) => kurbo::PathSeg::Line(kurbo::Line::new(last, p)),
            kurbo::PathEl::QuadTo(a, p) => kurbo::PathSeg::Quad(kurbo::QuadBez::new(last, a, p)),
            kurbo::PathEl::CurveTo(a, b, p) => {
                kurbo::PathSeg::Cubic(kurbo::CubicBez::new(last, a, b, p))
            }
            kurbo::PathEl::ClosePath => {
                if let Some(run) = runs.get_mut(at - 1) {
                    run.1 = true;
                }
                last = start;
                continue;
            }
        };
        last = kurbo::ParamCurve::end(&segment);
        if let Some(run) = at.checked_sub(1).and_then(|i| runs.get_mut(i)) {
            run.0.push(segment);
        }
    }
    for (segments, closed) in runs {
        if closed {
            continue;
        }
        use kurbo::ParamCurve as _;
        if stroke.start_arrow
            && let Some(s) = segments.first()
        {
            head(s.start(), s.eval(0.02));
        }
        if stroke.end_arrow
            && let Some(s) = segments.last()
        {
            head(s.end(), s.eval(0.98));
        }
    }
    heads
}

fn paint_path(
    context: &mut RenderContext,
    to: Affine,
    path: &BezPath,
    style: &Style,
    area: Rect,
    adjust: &[[f64; 3]],
    patterns: &HashMap<u32, Arc<Pixmap>>,
) {
    let found = |paint: &Paint| match paint {
        Paint::Pattern { image, .. } => patterns.get(image),
        _ => None,
    };
    let resolution = to.determinant().abs().sqrt();
    if let Some(fill) = &style.fill {
        set_paint_for(
            context,
            &adjusted_paint(fill, adjust),
            area,
            found(fill),
            path,
            1.0,
            resolution,
        );
        context.fill_path(path);
        context.reset_paint_transform();
    }
    if let Some(stroke) = style.stroke.as_ref().filter(|s| s.width > 0.0) {
        // A textured line is drawn apart, so that only it loses the grain.
        let grain = stroke.texture.filter(|t| t.amount > 0.0).and_then(|t| {
            let black: Vec<u8> = t.tile().iter().flat_map(|&a| [0, 0, 0, a]).collect();
            pixmap(TEXTURE_SIDE, TEXTURE_SIDE, &black, &[])
        });
        if grain.is_some() {
            context.push_opacity_layer(1.0);
        }
        // A soft line is a narrower one, blurred.
        let (width, spread) = stroke.softened();
        if spread > 0.0 {
            let pixels = (spread * to.determinant().abs().sqrt()).min(500.0) as f32;
            context.set_transform(Affine::IDENTITY);
            context.push_filter_layer(Filter::from_primitive(FilterPrimitive::GaussianBlur {
                std_deviation_x: pixels,
                std_deviation_y: pixels,
                edge_mode: EdgeMode::None,
            }));
            context.set_transform(to);
        }
        set_paint_for(
            context,
            &adjusted_paint(&stroke.paint, adjust),
            area,
            found(&stroke.paint),
            path,
            stroke.reach() + 1.0,
            resolution,
        );
        let align = if stroke.tip.is_some() {
            // Stamps are set on the path itself.
            StrokeAlign::Center
        } else {
            stroke.align_on(path)
        };
        let mut line = stroke.drawn(align);
        line.width *= if stroke.width > 0.0 {
            width / stroke.width
        } else {
            1.0
        };
        context.set_stroke(line_style(&line));
        match align {
            StrokeAlign::Center if stroke.tip.is_some() => {
                stamp(context, path, stroke, width, patterns);
            }
            StrokeAlign::Center => {
                context.stroke_path(path);
            }
            StrokeAlign::Inside => {
                context.push_clip_path(path);
                context.stroke_path(path);
                context.pop_clip();
            }
            StrokeAlign::Outside => {
                context.push_opacity_layer(1.0);
                context.stroke_path(path);
                context.push_blend_layer(BlendMode::new(Mix::Normal, Compose::DestOut));
                context.set_paint(color(Color::BLACK));
                context.fill_path(path);
                context.pop_layer();
                context.pop_layer();
            }
        }
        if stroke.start_arrow || stroke.end_arrow {
            context.fill_path(&arrowheads(path, stroke));
        }
        context.reset_paint_transform();
        if spread > 0.0 {
            context.pop_layer();
        }
        if let Some(grain) = grain {
            context.push_blend_layer(BlendMode::new(Mix::Normal, Compose::DestOut));
            context.set_paint(Image {
                image: ImageSource::Pixmap(grain),
                sampler: ImageSampler {
                    x_extend: peniko::Extend::Repeat,
                    y_extend: peniko::Extend::Repeat,
                    quality: ImageQuality::Low,
                    ..Default::default()
                },
            });
            let reach = stroke.reach();
            context.fill_rect(&path.bounding_box().inflate(reach, reach));
            context.pop_layer();
            context.pop_layer();
        }
    }
}

/// Draws a brush tip along a path, with the paint already set.
fn stamp(
    context: &mut RenderContext,
    path: &BezPath,
    stroke: &Stroke,
    width: f64,
    patterns: &HashMap<u32, Arc<Pixmap>>,
) {
    let Some(brush) = stroke.tip else {
        return;
    };
    let Some(pixmap) = brush.picture.and_then(|image| patterns.get(&image)) else {
        context.fill_path(&brush.outline(path, width));
        return;
    };
    let (w, h) = (f64::from(pixmap.width()), f64::from(pixmap.height()));
    let base = *context.transform();
    for stamp in brush.stamps(path, width).into_iter().take(1000) {
        let k = stamp.size / w.max(h).max(1.0);
        context.set_transform(
            base * Affine::translate(stamp.at.to_vec2())
                * Affine::rotate(stamp.angle)
                * Affine::scale(k)
                * Affine::translate((-w / 2.0, -h / 2.0)),
        );
        context.reset_paint_transform();
        context.set_paint(Image {
            image: ImageSource::Pixmap(pixmap.clone()),
            sampler: ImageSampler {
                quality: ImageQuality::Medium,
                ..Default::default()
            },
        });
        context.fill_rect(&Rect::new(0.0, 0.0, w, h));
    }
    context.set_transform(base);
}

fn blend_mode(blend: Blend) -> Option<BlendMode> {
    let mix = match blend {
        // Average is half opacity; the last three are made from several of the others.
        Blend::Normal | Blend::Average | Blend::Negation | Blend::Subtractive => return None,
        Blend::Invert => Mix::Difference,
        Blend::Erase => return Some(BlendMode::new(Mix::Normal, Compose::DestOut)),
        Blend::Additive => return Some(BlendMode::new(Mix::Normal, Compose::Plus)),
        Blend::Multiply => Mix::Multiply,
        Blend::Screen => Mix::Screen,
        Blend::Overlay => Mix::Overlay,
        Blend::Darken => Mix::Darken,
        Blend::Lighten => Mix::Lighten,
        Blend::ColorDodge => Mix::ColorDodge,
        Blend::ColorBurn => Mix::ColorBurn,
        Blend::HardLight => Mix::HardLight,
        Blend::SoftLight => Mix::SoftLight,
        Blend::Difference => Mix::Difference,
        Blend::Exclusion => Mix::Exclusion,
        Blend::Hue => Mix::Hue,
        Blend::Saturation => Mix::Saturation,
        Blend::Color => Mix::Color,
        Blend::Luminosity => Mix::Luminosity,
    };
    Some(BlendMode::new(mix, Compose::SrcOver))
}

/// The filter for an effect, at `scale` buffer pixels per document pixel.
fn filter(effect: &Effect, scale: f64) -> Option<Filter> {
    let px = |v: f64| (v * scale).clamp(-2000.0, 2000.0) as f32;
    let soft = |v: f64| px(v.abs()).min(500.0);
    let primitive = match *effect {
        Effect::Shadow {
            dx,
            dy,
            blur,
            color: c,
            ..
        } => FilterPrimitive::DropShadow {
            dx: px(dx),
            dy: px(dy),
            std_deviation: soft(blur),
            color: color(c),
            edge_mode: EdgeMode::None,
        },
        Effect::Glow { blur, color: c, .. } => FilterPrimitive::DropShadow {
            dx: 0.0,
            dy: 0.0,
            std_deviation: soft(blur),
            color: color(c),
            edge_mode: EdgeMode::None,
        },
        Effect::Blur { radius } => FilterPrimitive::GaussianBlur {
            std_deviation_x: soft(radius),
            std_deviation_y: soft(radius),
            edge_mode: EdgeMode::None,
        },
        _ => return None,
    };
    Some(Filter::from_primitive(primitive))
}

/// Decoded pictures ready to paint, by the address of their asset and their adjustments.
type Pictures = HashMap<(usize, Vec<u64>), Arc<Pixmap>>;

type Bitmaps = HashMap<u64, ((u64, Vec<u64>), Arc<Pixmap>)>;

/// The most bytes of object pictures kept so that their effects are not worked out again.
const MOST_KEPT: usize = 64 << 20;

/// What the effects of one object were last worked out from, and what came of it.
struct Effected {
    /// The object alone, before its effects.
    from: Vec<u8>,
    size: (u16, u16),
    effects: Vec<Effect>,
    scale: f64,
    middle: Point,
    ready: Arc<Pixmap>,
}

/// Results of effects that are worked out on pixels, by node. Looking one up compares all that
/// it was made from, so it can never be stale.
#[derive(Default)]
struct Effects {
    found: HashMap<NodeId, Effected>,
    bytes: usize,
}

impl Effects {
    fn keep(&mut self, id: NodeId, entry: Effected) {
        // The picture before and the one after.
        let size = entry.from.len() * 2;
        if size > MOST_KEPT / 4 {
            return;
        }
        if self.bytes + size > MOST_KEPT {
            self.clear();
        }
        self.bytes += size;
        if let Some(old) = self.found.insert(id, entry) {
            self.bytes -= old.from.len() * 2;
        }
    }

    fn clear(&mut self) {
        self.found.clear();
        self.bytes = 0;
    }
}

/// Straight RGBA made ready to paint.
fn pixmap(width: u32, height: u32, rgba: &[u8], adjust: &[[f64; 3]]) -> Option<Arc<Pixmap>> {
    let width = u16::try_from(width).ok()?;
    let height = u16::try_from(height).ok()?;
    if rgba.len() != usize::from(width) * usize::from(height) * 4 {
        return None;
    }
    let mut pixmap = Pixmap::new(width, height);
    for (out, p) in pixmap.data_mut().iter_mut().zip(rgba.as_chunks::<4>().0) {
        let p = adjusted(Color(*p), adjust).0;
        let a = u16::from(p[3]);
        let pre = |c: u8| ((u16::from(c) * a + 127) / 255) as u8;
        (out.r, out.g, out.b, out.a) = (pre(p[0]), pre(p[1]), pre(p[2]), p[3]);
    }
    pixmap.recompute_may_have_transparency();
    Some(Arc::new(pixmap))
}

/// The picture of an object with its effects worked out on it. It depends on nothing else.
fn with_effects(
    alone: &Pixmap,
    effects: &[Effect],
    scale: f64,
    middle: Point,
) -> Option<Arc<Pixmap>> {
    let mut canvas = filters::Canvas {
        width: alone.width().into(),
        height: alone.height().into(),
        pixels: alone
            .data()
            .iter()
            .map(|p| {
                let a = f32::from(p.a);
                if p.a == 0 {
                    [0.0; 4]
                } else {
                    [
                        (f32::from(p.r) / a).min(1.0),
                        (f32::from(p.g) / a).min(1.0),
                        (f32::from(p.b) / a).min(1.0),
                        a / 255.0,
                    ]
                }
            })
            .collect(),
    };
    for effect in effects {
        canvas.apply(effect, scale, middle);
    }
    // Rounds as `f32::round` does, without the call that costs in WebAssembly.
    let byte = |v: f32| {
        let v = (v * 255.0).clamp(0.0, 255.0);
        let whole = v as u8;
        whole + u8::from(v - f32::from(whole) >= 0.5)
    };
    let rgba: Vec<u8> = canvas.pixels.iter().flat_map(|p| p.map(byte)).collect();
    pixmap(alone.width().into(), alone.height().into(), &rgba, &[])
}

/// Everything needed while walking the document.
struct Walk<'a> {
    context: &'a mut RenderContext,
    resources: &'a mut Resources,
    pictures: &'a mut Pictures,
    bitmaps: &'a mut Bitmaps,
    effects: &'a mut Effects,
    document: &'a Document,
    text: &'a mut dyn Outlines,
    /// The part on screen, in buffer pixels.
    screen: Rect,
    drawn: u32,
    hide: Option<NodeId>,
    /// Show the previous state faintly.
    onion: bool,
    /// Color adjustments in force, outermost first.
    adjust: Vec<[f64; 3]>,
}

impl Walk<'_> {
    fn picture(&mut self, image: u32) -> Option<Arc<Pixmap>> {
        let asset = self.document.images.get(&image)?;
        let adjustments: Vec<u64> = self.adjust.iter().flatten().map(|v| v.to_bits()).collect();
        let key = (Arc::as_ptr(asset) as usize, adjustments);
        if let Some(found) = self.pictures.get(&key) {
            return Some(found.clone());
        }
        let pixmap = pixmap(asset.width, asset.height, &asset.rgba, &self.adjust)?;
        self.pictures.insert(key, pixmap.clone());
        Some(pixmap)
    }

    /// Opens the layers that effects, blending and opacity need, and returns how many.
    fn push(&mut self, node: &Node, scale: f64) -> usize {
        let mut layers = 0;
        if let Some(mode) = blend_mode(node.blend) {
            self.context.push_blend_layer(mode);
            layers += 1;
        }
        let opacity = if node.blend == Blend::Average {
            node.opacity / 2.0
        } else {
            node.opacity
        };
        if opacity < 1.0 {
            self.context.push_opacity_layer(opacity as f32);
            layers += 1;
        }
        // The last effect goes outermost, so effects apply in their listed order.
        for effect in node.effects.iter().rev() {
            if let Some(filter) = filter(effect, scale) {
                // The filter's sizes are in buffer pixels, so no transform applies to them.
                self.context.set_transform(Affine::IDENTITY);
                self.context.push_filter_layer(filter);
                layers += 1;
            }
        }
        layers
    }

    fn pop(&mut self, layers: usize) {
        (0..layers).for_each(|_| self.context.pop_layer());
    }

    /// Gathers a masked object into its own layer, so that only it is cut.
    fn begin_mask(&mut self, node: &Node) -> bool {
        let masked = node.mask.is_some();
        if masked {
            self.context.push_opacity_layer(1.0);
        }
        masked
    }

    /// Takes away what the mask hides.
    fn end_mask(&mut self, node: &Node, to: Affine, masked: bool) {
        if !masked {
            return;
        }
        if let (Some(mask), Some(placement)) = (&node.mask, node.mask_placement()) {
            let key = (mask.pixels.version(), Vec::new());
            // Masks share the cache of bitmaps, under numbers no node has.
            let slot = node.id | 1 << 63;
            let ready = match self.bitmaps.get(&slot) {
                Some((found, pixmap)) if *found == key => Some(pixmap.clone()),
                _ => pixmap(
                    mask.pixels.width(),
                    mask.pixels.height(),
                    &mask.pixels.to_rgba(),
                    &[],
                ),
            };
            if let Some(pixmap) = ready {
                self.bitmaps.insert(slot, (key, pixmap.clone()));
                self.context
                    .push_blend_layer(BlendMode::new(Mix::Normal, Compose::DestOut));
                self.context.set_transform(to * placement);
                self.context.set_paint(Image {
                    image: ImageSource::Pixmap(pixmap),
                    sampler: ImageSampler {
                        quality: ImageQuality::Low,
                        ..Default::default()
                    },
                });
                let area = Rect::new(
                    0.0,
                    0.0,
                    mask.pixels.width().into(),
                    mask.pixels.height().into(),
                );
                self.context.fill_rect(&area);
                self.context.pop_layer();
            }
        }
        self.context.pop_layer();
    }

    /// The pictures a style repeats, ready to paint.
    fn patterns(&mut self, style: &Style) -> HashMap<u32, Arc<Pixmap>> {
        [style.fill.as_ref(), style.stroke.as_ref().map(|s| &s.paint)]
            .into_iter()
            .filter_map(|p| match p {
                Some(&Paint::Pattern { image, .. }) => Some(image),
                _ => None,
            })
            .chain(style.stroke.as_ref().and_then(|s| s.tip?.picture))
            .filter_map(|image| Some((image, self.picture(image)?)))
            .collect()
    }

    fn node(&mut self, node: &Node, parent: Affine) {
        if !node.visible || node.opacity <= 0.0 || self.hide == Some(node.id) {
            return;
        }
        if matches!(
            node.blend,
            Blend::Invert | Blend::Negation | Blend::Subtractive
        ) {
            self.composed_blend(node, parent);
            return;
        }
        if node.effects.iter().any(Effect::needs_pixels) {
            self.filtered(node, parent);
            return;
        }
        let to = parent * node.transform;
        let scale = parent.determinant().abs().sqrt();
        let adjustments = self.adjust.len();
        self.adjust
            .extend(node.effects.iter().filter_map(|e| match *e {
                Effect::Adjust {
                    brightness,
                    contrast,
                    saturation,
                } => Some([brightness, contrast, saturation]),
                _ => None,
            }));
        let inner = match &node.content {
            Content::Group { .. } => Some(node.painted_children()),
            Content::Instance { shown, .. } => Some(shown.0.as_slice()),
            _ => None,
        };
        if let Some(children) = inner {
            let layers = self.push(node, scale);
            let masked = self.begin_mask(node);
            let clip = node.clip_path();
            if let Some(path) = &clip {
                self.context.set_transform(to);
                self.context.push_clip_path(path);
            }
            children.iter().for_each(|c| self.node(c, to));
            if clip.is_some() {
                self.context.pop_clip();
            }
            self.end_mask(node, to, masked);
            self.pop(layers);
        } else {
            self.leaf(node, to, scale);
        }
        self.adjust.truncate(adjustments);
    }

    /// Turns what is behind the object's shape to its negative.
    fn invert_behind(&mut self, shape: &Node, parent: Affine) {
        self.context
            .push_blend_layer(BlendMode::new(Mix::Difference, Compose::SrcOver));
        self.context.push_opacity_layer(1.0);
        self.node(shape, parent);
        self.fill_screen(Compose::SrcIn, Color::WHITE);
        self.context.pop_layer();
        self.context.pop_layer();
    }

    fn fill_screen(&mut self, compose: Compose, with: Color) {
        self.context
            .push_blend_layer(BlendMode::new(Mix::Normal, compose));
        self.context.set_transform(Affine::IDENTITY);
        self.context.set_paint(color(with));
        self.context.fill_rect(&self.screen);
        self.context.pop_layer();
    }

    /// Blend modes the drawing engine lacks, built from those it has.
    fn composed_blend(&mut self, node: &Node, parent: Affine) {
        let mut plain = node.clone();
        plain.blend = Blend::Normal;
        match node.blend {
            Blend::Invert => self.invert_behind(&plain, parent),
            // 1 - |1 - back - front|
            Blend::Negation => {
                self.invert_behind(&plain, parent);
                self.context
                    .push_blend_layer(BlendMode::new(Mix::Difference, Compose::SrcOver));
                self.node(&plain, parent);
                self.context.pop_layer();
                self.invert_behind(&plain, parent);
            }
            // back + front - 1, as 1 - min(1, (1 - back) + (1 - front))
            _ => {
                self.invert_behind(&plain, parent);
                self.context
                    .push_blend_layer(BlendMode::new(Mix::Normal, Compose::Plus));
                self.node(&plain, parent);
                self.context
                    .push_blend_layer(BlendMode::new(Mix::Difference, Compose::SrcAtop));
                self.context.set_transform(Affine::IDENTITY);
                self.context.set_paint(color(Color::WHITE));
                self.context.fill_rect(&self.screen);
                self.context.pop_layer();
                self.context.pop_layer();
                self.invert_behind(&plain, parent);
            }
        }
    }

    /// Draws the object alone, works its effects out on those pixels, and puts them back.
    fn filtered(&mut self, node: &Node, parent: Affine) {
        /// Larger sides are cut off.
        const MOST: f64 = 8192.0;
        let to = parent * node.transform;
        let scale = to.determinant().abs().sqrt();
        let Some(bounds) = node.bounds(parent) else {
            return;
        };
        let line = node
            .style()
            .and_then(|s| s.stroke.as_ref())
            .map_or(0.0, Stroke::reach);
        let spill = match &node.content {
            Content::Text { text, .. } => text.size,
            _ => 0.0,
        };
        let reach = (node.effects.iter().map(Effect::reach).sum::<f64>() * scale).min(1000.0) + 2.0;
        let whole = bounds.inflate(
            (line + spill) * scale + reach,
            (line + spill) * scale + reach,
        );
        // Only what can show on screen, with room for what reaches in from outside it.
        let area = whole.intersect(self.screen.inflate(reach, reach)).expand();
        let width = area.width().clamp(0.0, MOST) as u16;
        let height = area.height().clamp(0.0, MOST) as u16;
        if width == 0 || height == 0 {
            return;
        }
        let mut alone = node.clone();
        alone.effects.clear();
        alone.opacity = 1.0;
        alone.blend = Blend::Normal;
        let mut context = RenderContext::new(width, height);
        let mut walk = Walk {
            context: &mut context,
            resources: self.resources,
            pictures: self.pictures,
            bitmaps: self.bitmaps,
            effects: self.effects,
            document: self.document,
            text: self.text,
            screen: Rect::new(0.0, 0.0, width.into(), height.into()),
            drawn: 0,
            hide: self.hide,
            onion: false,
            adjust: self.adjust.clone(),
        };
        walk.node(&alone, Affine::translate(-area.origin().to_vec2()) * parent);
        self.drawn += walk.drawn;
        context.flush();
        let mut pixmap = Pixmap::new(width, height);
        context.render(&mut pixmap, self.resources);
        let middle = bounds.center() - area.origin().to_vec2();
        let from = pixmap.data_as_u8_slice();
        let kept = self.effects.found.get(&node.id).filter(|k| {
            k.size == (width, height)
                && k.scale.to_bits() == scale.to_bits()
                && k.middle == middle
                && k.effects == node.effects
                && k.from == from
        });
        let ready = match kept {
            Some(kept) => kept.ready.clone(),
            None => {
                let Some(ready) = with_effects(&pixmap, &node.effects, scale, middle) else {
                    return;
                };
                let entry = Effected {
                    from: from.to_vec(),
                    size: (width, height),
                    effects: node.effects.clone(),
                    scale,
                    middle,
                    ready: ready.clone(),
                };
                self.effects.keep(node.id, entry);
                ready
            }
        };
        let mut layered = node.clone();
        layered.effects.clear();
        let layers = self.push(&layered, scale);
        self.context
            .set_transform(Affine::translate(area.origin().to_vec2()));
        self.context.set_paint(Image {
            image: ImageSource::Pixmap(ready),
            sampler: ImageSampler {
                quality: ImageQuality::Low,
                ..Default::default()
            },
        });
        self.context
            .fill_rect(&Rect::new(0.0, 0.0, width.into(), height.into()));
        self.pop(layers);
    }

    fn leaf(&mut self, node: &Node, to: Affine, scale: f64) {
        // The outline is needed both to skip what is off screen and to draw.
        let (outline, area) = match &node.content {
            Content::Shape { .. } | Content::Boolean { .. } => {
                let outline = node.outline().unwrap_or_default();
                let area = outline.bounding_box();
                (outline, area)
            }
            _ => (BezPath::new(), node.local_box().unwrap_or_default()),
        };
        let reach = node
            .style()
            .and_then(|s| s.stroke.as_ref())
            .map_or(0.0, Stroke::reach);
        // Glyphs may overhang their box.
        let spill = match &node.content {
            Content::Text { text, .. } => text.size,
            _ => 0.0,
        };
        let effects: f64 = node.effects.iter().map(Effect::reach).sum();
        let covered = to
            .transform_rect_bbox(area.inflate(reach + spill, reach + spill))
            .inflate(effects * scale, effects * scale);
        if !covered.overlaps(self.screen) {
            return;
        }
        let layers = self.push(node, scale);
        let masked = self.begin_mask(node);
        self.context.set_transform(to);
        match &node.content {
            Content::Shape { style, .. } | Content::Boolean { style, .. } => {
                let patterns = self.patterns(style);
                paint_path(
                    self.context,
                    to,
                    &outline,
                    style,
                    area,
                    &self.adjust,
                    &patterns,
                );
            }
            Content::Text { text, style } => {
                let patterns = self.patterns(style);
                if text.options.smoothing == Smoothing::None {
                    self.context.set_aliasing_threshold(Some(128));
                }
                for (own, glyphs) in self.text.colored(text) {
                    let mut style = style.clone();
                    if let Some(color) = own {
                        style.fill = Some(Paint::solid(color));
                    }
                    if text.options.smoothing == Smoothing::Strong && style.stroke.is_none() {
                        style.stroke = style
                            .fill
                            .clone()
                            .map(|fill| Stroke::new(fill, text.size / 60.0));
                    }
                    paint_path(
                        self.context,
                        to,
                        &glyphs,
                        &style,
                        area,
                        &self.adjust,
                        &patterns,
                    );
                }
                self.context.set_aliasing_threshold(None);
            }
            Content::Image { image } => {
                if let Some(pixmap) = self.picture(image.image) {
                    // Nine pieces meet edge to edge; soft edges would show as seams.
                    if image.nine.is_some() {
                        self.context.set_aliasing_threshold(Some(128));
                    }
                    for (from, into) in image.parts() {
                        let kx = into.width() / from.width().max(1e-9);
                        let ky = into.height() / from.height().max(1e-9);
                        self.context.set_transform(
                            to * Affine::translate(into.origin().to_vec2())
                                * Affine::scale_non_uniform(kx, ky)
                                * Affine::translate(-from.origin().to_vec2()),
                        );
                        self.context.set_paint(Image {
                            image: ImageSource::Pixmap(pixmap.clone()),
                            sampler: ImageSampler {
                                quality: ImageQuality::Medium,
                                ..Default::default()
                            },
                        });
                        self.context.fill_rect(&from);
                    }
                    self.context.set_aliasing_threshold(None);
                }
                self.paint_layer(node, image, to);
            }
            Content::Bitmap {
                width,
                height,
                pixels,
            } => {
                let key = (
                    pixels.version(),
                    self.adjust
                        .iter()
                        .flatten()
                        .map(|v| v.to_bits())
                        .collect::<Vec<_>>(),
                );
                let ready = match self.bitmaps.get(&node.id) {
                    Some((found, pixmap)) if *found == key => Some(pixmap.clone()),
                    _ => pixmap(*width, *height, &pixels.to_rgba(), &self.adjust),
                };
                if let Some(pixmap) = ready {
                    self.bitmaps.insert(node.id, (key, pixmap.clone()));
                    self.context.set_paint(Image {
                        image: ImageSource::Pixmap(pixmap),
                        sampler: ImageSampler {
                            quality: ImageQuality::Low,
                            ..Default::default()
                        },
                    });
                    self.context.fill_rect(&area);
                }
            }
            Content::Group { .. } | Content::Instance { .. } => {}
        }
        self.inner_effects(node, &outline, area, to, scale);
        self.end_mask(node, to, masked);
        self.pop(layers);
        self.drawn += 1;
    }

    /// The paint over a placed picture.
    fn paint_layer(&mut self, node: &Node, image: &ImageSpec, to: Affine) {
        let Some(paint) = &node.paint else {
            return;
        };
        let crop = image.crop;
        let visible = paint.area.intersect(crop);
        if visible.width() <= 0.0 || visible.height() <= 0.0 {
            return;
        }
        let key = (paint.pixels.version(), Vec::new());
        // Shares the cache of bitmaps, under numbers no node has.
        let slot = node.id | 1 << 62;
        let ready = match self.bitmaps.get(&slot) {
            Some((found, pixmap)) if *found == key => Some(pixmap.clone()),
            _ => pixmap(
                paint.pixels.width(),
                paint.pixels.height(),
                &paint.pixels.to_rgba(),
                &self.adjust,
            ),
        };
        let Some(ready) = ready else {
            return;
        };
        self.bitmaps.insert(slot, (key, ready.clone()));
        // From the original picture's pixels into the node's box.
        let place = Affine::scale_non_uniform(
            image.width / crop.width().max(1e-9),
            image.height / crop.height().max(1e-9),
        ) * Affine::translate(-crop.origin().to_vec2());
        let own = paint.to_original();
        self.context.set_transform(to * place * own);
        self.context.set_paint(Image {
            image: ImageSource::Pixmap(ready),
            sampler: ImageSampler {
                quality: ImageQuality::Low,
                ..Default::default()
            },
        });
        self.context
            .fill_rect(&own.inverse().transform_rect_bbox(visible));
    }

    /// Inner shadows and bevels, over what was just drawn.
    fn inner_effects(
        &mut self,
        node: &Node,
        outline: &BezPath,
        area: Rect,
        to: Affine,
        scale: f64,
    ) {
        for inner in node.effects.iter().filter_map(Effect::inner) {
            let shape = match &node.content {
                Content::Shape { style, .. } | Content::Boolean { style, .. } => {
                    if style.fill.is_none() {
                        continue;
                    }
                    outline.clone()
                }
                Content::Text { text, .. } => self.text.outline(text).clone(),
                _ => area.to_path(0.1),
            };
            let frame = surround(&shape, inner.reach);
            let soft = ((inner.blur * scale) as f32).min(500.0);
            // What a shift fixed to the screen is in the object's own coordinates.
            let [a, b, c, d, ..] = to.as_coeffs();
            let back = Affine::new([a, b, c, d, 0.0, 0.0]).inverse();
            self.context.set_transform(to);
            // A layer, so that what the blur spreads is cut off too.
            self.context.push_clip_layer(&shape);
            for &(shift, c) in &inner.sides {
                let shift = if inner.turns {
                    shift
                } else {
                    (back * (shift * scale).to_point()).to_vec2()
                };
                self.context.set_transform(Affine::IDENTITY);
                self.context.push_filter_layer(Filter::from_primitive(
                    FilterPrimitive::GaussianBlur {
                        std_deviation_x: soft,
                        std_deviation_y: soft,
                        edge_mode: EdgeMode::None,
                    },
                ));
                self.context.set_transform(to * Affine::translate(shift));
                self.context.set_fill_rule(Fill::EvenOdd);
                self.context.set_paint(color(c));
                self.context.fill_path(&frame);
                self.context.set_fill_rule(Fill::NonZero);
                self.context.pop_layer();
            }
            self.context.pop_layer();
        }
    }

    /// The canvas color and every layer, clipped to the canvas.
    fn document(&mut self, view: Affine) {
        let canvas = self.document.canvas();
        self.context.set_transform(view);
        self.context.set_paint(color(self.document.background));
        self.context.fill_rect(&canvas);
        self.context.push_clip_path(&canvas.to_path(0.1));
        let document = self.document;
        document
            .master_layers()
            .iter()
            .for_each(|l| self.node(l, view));
        if self.onion && !document.previous_state().is_empty() {
            self.context.push_opacity_layer(0.3);
            document
                .previous_state()
                .iter()
                .for_each(|l| self.node(l, view));
            self.context.pop_layer();
        }
        document.layers.iter().for_each(|l| self.node(l, view));
        fn erases(nodes: &[Arc<Node>]) -> bool {
            nodes
                .iter()
                .any(|n| n.blend == Blend::Erase || erases(n.children()))
        }
        if erases(&document.layers) {
            // What was cut through shows the canvas again.
            self.context
                .push_blend_layer(BlendMode::new(Mix::Normal, Compose::DestOver));
            self.context.set_transform(view);
            self.context.set_paint(color(document.background));
            self.context.fill_rect(&canvas);
            self.context.pop_layer();
        }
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
            bitmaps: HashMap::new(),
            effects: Effects::default(),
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
                        resources: &mut self.resources,
                        pictures: &mut self.pictures,
                        bitmaps: &mut self.bitmaps,
                        effects: &mut self.effects,
                        document,
                        text,
                        screen: shown,
                        drawn: 0,
                        hide: screen.hide,
                        onion: screen.onion,
                        adjust: Vec::new(),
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
            resources: &mut self.resources,
            pictures: &mut self.pictures,
            bitmaps: &mut self.bitmaps,
            effects: &mut self.effects,
            document,
            text,
            screen: Rect::new(0.0, 0.0, width.into(), height.into()),
            drawn: 0,
            hide: None,
            onion: false,
            adjust: Vec::new(),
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
        self.bitmaps.clear();
        self.effects.clear();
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
