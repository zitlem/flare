//! Writes a PDF. Shapes and text stay vectors; what a PDF cannot say, such as live effects,
//! is put in as a picture of just that object. Flare's layers become PDF layers.

use crate::{Error, Pixels};
use flare_model::kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape as _};
use flare_model::{Blend, Cap, Color, Content, Document, Join, Node, Paint, StrokeAlign, Style};
use flare_render::{Outlines, Renderer, arrowheads};
use std::fmt::Write as _;
use std::io::Write as _;
use std::sync::Arc;

/// Picture pixels to a canvas pixel where an object has to be drawn.
const SHARPNESS: f64 = 2.0;

fn n(v: f64) -> String {
    let v = if v.is_finite() { v } else { 0.0 };
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

#[derive(Default)]
struct Objects(Vec<Vec<u8>>);

impl Objects {
    /// A number for an object whose body comes later.
    fn reserve(&mut self) -> usize {
        self.0.push(Vec::new());
        self.0.len()
    }

    fn set(&mut self, id: usize, body: impl Into<Vec<u8>>) {
        self.0[id - 1] = body.into();
    }

    fn add(&mut self, body: impl Into<Vec<u8>>) -> usize {
        let id = self.reserve();
        self.set(id, body);
        id
    }

    fn stream(&mut self, extra: &str, data: &[u8]) -> Result<usize, Error> {
        let mut packed =
            flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        packed.write_all(data).map_err(crate::error)?;
        let packed = packed.finish().map_err(crate::error)?;
        let mut body = format!(
            "<< {extra} /Filter /FlateDecode /Length {} >>\nstream\n",
            packed.len()
        )
        .into_bytes();
        body.extend(packed);
        body.extend(b"\nendstream");
        Ok(self.add(body))
    }
}

/// What one page refers to.
#[derive(Default)]
struct Resources {
    images: Vec<usize>,
    states: Vec<String>,
    shadings: Vec<usize>,
    layers: Vec<usize>,
}

impl Resources {
    fn state(&mut self, body: String) -> usize {
        match self.states.iter().position(|s| *s == body) {
            Some(i) => i,
            None => {
                self.states.push(body);
                self.states.len() - 1
            }
        }
    }
}

struct Writer<'a> {
    objects: Objects,
    renderer: &'a mut Renderer,
    text: &'a mut dyn Outlines,
    page: Document,
    resources: Resources,
    content: String,
}

fn path_ops(out: &mut String, path: &BezPath) {
    let mut last = Point::ORIGIN;
    for element in path.elements() {
        match *element {
            PathEl::MoveTo(p) => {
                let _ = writeln!(out, "{} {} m", n(p.x), n(p.y));
                last = p;
            }
            PathEl::LineTo(p) => {
                let _ = writeln!(out, "{} {} l", n(p.x), n(p.y));
                last = p;
            }
            PathEl::QuadTo(c, p) => {
                let a = last + (c - last) * (2.0 / 3.0);
                let b = p + (c - p) * (2.0 / 3.0);
                let _ = writeln!(
                    out,
                    "{} {} {} {} {} {} c",
                    n(a.x),
                    n(a.y),
                    n(b.x),
                    n(b.y),
                    n(p.x),
                    n(p.y)
                );
                last = p;
            }
            PathEl::CurveTo(a, b, p) => {
                let _ = writeln!(
                    out,
                    "{} {} {} {} {} {} c",
                    n(a.x),
                    n(a.y),
                    n(b.x),
                    n(b.y),
                    n(p.x),
                    n(p.y)
                );
                last = p;
            }
            PathEl::ClosePath => out.push_str("h\n"),
        }
    }
}

fn matrix(out: &mut String, t: Affine) {
    let c = t.as_coeffs().map(n);
    let _ = writeln!(out, "{} cm", c.join(" "));
}

fn rgb(c: Color) -> String {
    let [r, g, b, _] = c.0.map(|v| n(f64::from(v) / 255.0));
    format!("{r} {g} {b}")
}

fn blend_name(blend: Blend) -> Option<&'static str> {
    Some(match blend {
        Blend::Normal => "Normal",
        Blend::Multiply => "Multiply",
        Blend::Screen => "Screen",
        Blend::Overlay => "Overlay",
        Blend::Darken => "Darken",
        Blend::Lighten => "Lighten",
        Blend::ColorDodge => "ColorDodge",
        Blend::ColorBurn => "ColorBurn",
        Blend::HardLight => "HardLight",
        Blend::SoftLight => "SoftLight",
        Blend::Difference => "Difference",
        Blend::Exclusion => "Exclusion",
        Blend::Hue => "Hue",
        Blend::Saturation => "Saturation",
        Blend::Color => "Color",
        Blend::Luminosity => "Luminosity",
        _ => return None,
    })
}

/// A paint a PDF can say: one color, or a straight or round gradient without see-through.
fn sayable(paint: &Paint) -> bool {
    match paint {
        Paint::Solid { .. } => true,
        Paint::Linear { stops, .. } | Paint::Radial { stops, .. } => {
            stops.len() > 1 && stops.iter().all(|s| s.color.0[3] == 255)
        }
        _ => false,
    }
}

fn vector_style(style: &Style) -> bool {
    style.fill.as_ref().is_none_or(sayable)
        && style.stroke.as_ref().is_none_or(|s| {
            matches!(s.paint, Paint::Solid { .. })
                && s.texture.is_none()
                && s.tip.is_none()
                && s.soft == 0.0
                && s.align == StrokeAlign::Center
        })
}

/// Whether the node can be written as it is, or has to be drawn.
fn is_vector(node: &Node) -> bool {
    if !node.effects.is_empty() || node.mask.is_some() || blend_name(node.blend).is_none() {
        return false;
    }
    match &node.content {
        Content::Shape { style, .. } | Content::Boolean { style, .. } => {
            // Where fill and line are both see-through together, they must be faded as one.
            vector_style(style)
                && (node.opacity >= 1.0 || style.fill.is_none() || style.stroke.is_none())
        }
        Content::Text { text, style } => {
            style.stroke.is_none()
                && style
                    .fill
                    .as_ref()
                    .is_none_or(|f| matches!(f, Paint::Solid { .. }))
                && text.options.smoothing != flare_model::Smoothing::None
        }
        Content::Group { .. } | Content::Instance { .. } => {
            node.opacity >= 1.0 && node.blend == Blend::Normal
        }
        Content::Image { image } => image.nine.is_none() && node.paint.is_none(),
        Content::Bitmap { .. } => true,
    }
}

impl Writer<'_> {
    fn alpha(&mut self, fill: f64, stroke: f64, blend: Blend) {
        let name = blend_name(blend).unwrap_or("Normal");
        if fill >= 1.0 && stroke >= 1.0 && blend == Blend::Normal {
            return;
        }
        let i = self.resources.state(format!(
            "<< /ca {} /CA {} /BM /{name} >>",
            n(fill.clamp(0.0, 1.0)),
            n(stroke.clamp(0.0, 1.0))
        ));
        let _ = writeln!(self.content, "/S{i} gs");
    }

    /// Places pixels over `area` of the current coordinates.
    fn image(&mut self, pixels: &Pixels, area: Rect) -> Result<(), Error> {
        let rgb: Vec<u8> = pixels
            .rgba
            .chunks(4)
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        let alpha: Vec<u8> = pixels.rgba.chunks(4).map(|p| p[3]).collect();
        let size = format!(
            "/Type /XObject /Subtype /Image /Width {} /Height {} /BitsPerComponent 8",
            pixels.width, pixels.height
        );
        let mask = if alpha.iter().any(|&a| a < 255) {
            let id = self
                .objects
                .stream(&format!("{size} /ColorSpace /DeviceGray"), &alpha)?;
            format!("/SMask {id} 0 R")
        } else {
            String::new()
        };
        let id = self
            .objects
            .stream(&format!("{size} /ColorSpace /DeviceRGB {mask}"), &rgb)?;
        self.place_image(id, area);
        Ok(())
    }

    fn place_image(&mut self, object: usize, area: Rect) {
        self.resources.images.push(object);
        let i = self.resources.images.len() - 1;
        // The picture's first row is at the top, and our y grows downward.
        let _ = writeln!(
            self.content,
            "q {} 0 0 {} {} {} cm /I{i} Do Q",
            n(area.width()),
            n(-area.height()),
            n(area.x0),
            n(area.y1)
        );
    }

    /// Draws one object alone and puts in the picture of it.
    fn drawn(&mut self, node: &Node, parent: Affine) -> Result<(), Error> {
        let reach = node
            .style()
            .and_then(|s| s.stroke.as_ref())
            .map_or(0.0, flare_model::Stroke::reach)
            + node
                .effects
                .iter()
                .map(flare_model::Effect::reach)
                .sum::<f64>()
            + 2.0;
        let Some(bounds) = node.bounds(parent) else {
            return Ok(());
        };
        let area = bounds
            .inflate(reach, reach)
            .intersect(self.page.canvas())
            .expand();
        if area.width() < 1.0 || area.height() < 1.0 {
            return Ok(());
        }
        let mut alone = node.clone();
        alone.transform = parent * node.transform;
        alone.blend = Blend::Normal;
        alone.visible = true;
        let mut document = self.page.clone();
        document.background = Color::CLEAR;
        document.set_master(false);
        let layer = Node::new(u64::MAX, "Drawn", Content::layer(vec![Arc::new(alone)]));
        document.layers = vec![Arc::new(layer)];
        let part = crate::cropped(&document, area);
        let scale = SHARPNESS.min((4000.0 / area.width().max(area.height())).max(0.05));
        let (width, height, rgba) = self
            .renderer
            .export(&part, self.text, scale, None)
            .ok_or_else(|| Error("An object is too large to draw.".into()))?;
        self.content.push_str("q\n");
        // The canvas is where objects are placed, whatever the groups above did.
        if parent.determinant().abs() > 1e-12 {
            matrix(&mut self.content, parent.inverse());
        }
        self.alpha(1.0, 1.0, node.blend);
        self.image(
            &Pixels {
                width,
                height,
                rgba,
            },
            area,
        )?;
        self.content.push_str("Q\n");
        Ok(())
    }

    fn paint_fill(&mut self, path: &BezPath, paint: &Paint, opacity: f64, blend: Blend) {
        match paint {
            Paint::Solid { color } => {
                self.content.push_str("q\n");
                self.alpha(opacity * f64::from(color.0[3]) / 255.0, 1.0, blend);
                let _ = writeln!(self.content, "{} rg", rgb(*color));
                path_ops(&mut self.content, path);
                self.content.push_str("f\nQ\n");
            }
            Paint::Linear { from, to, stops } | Paint::Radial { from, to, stops } => {
                let area = path.bounding_box();
                let place = |f: &Point| {
                    Point::new(area.x0 + f.x * area.width(), area.y0 + f.y * area.height())
                };
                let (a, b) = (place(from), place(to));
                let mut sorted = stops.clone();
                sorted.sort_by(|a, b| a.offset.total_cmp(&b.offset));
                // One piece between each pair of colors.
                let mut pieces = Vec::new();
                for pair in sorted.windows(2) {
                    pieces.push(self.objects.add(format!(
                        "<< /FunctionType 2 /Domain [0 1] /C0 [{}] /C1 [{}] /N 1 >>",
                        rgb(pair[0].color),
                        rgb(pair[1].color)
                    )));
                }
                let function = if pieces.len() == 1 {
                    pieces[0]
                } else {
                    let parts: Vec<String> = pieces.iter().map(|p| format!("{p} 0 R")).collect();
                    let bounds: Vec<String> = sorted[1..sorted.len() - 1]
                        .iter()
                        .map(|s| n(s.offset))
                        .collect();
                    self.objects.add(format!(
                        "<< /FunctionType 3 /Domain [0 1] /Functions [{}] /Bounds [{}] /Encode [{}] >>",
                        parts.join(" "),
                        bounds.join(" "),
                        "0 1 ".repeat(pieces.len())
                    ))
                };
                let coords = if matches!(paint, Paint::Linear { .. }) {
                    format!(
                        "/ShadingType 2 /Coords [{} {} {} {}]",
                        n(a.x),
                        n(a.y),
                        n(b.x),
                        n(b.y)
                    )
                } else {
                    format!(
                        "/ShadingType 3 /Coords [{} {} 0 {} {} {}]",
                        n(a.x),
                        n(a.y),
                        n(a.x),
                        n(a.y),
                        n(a.distance(b))
                    )
                };
                let shading = self.objects.add(format!(
                    "<< {coords} /ColorSpace /DeviceRGB /Extend [true true] /Function {function} 0 R >>"
                ));
                self.resources.shadings.push(shading);
                let i = self.resources.shadings.len() - 1;
                self.content.push_str("q\n");
                self.alpha(opacity, 1.0, blend);
                path_ops(&mut self.content, path);
                let _ = writeln!(self.content, "W n /H{i} sh\nQ");
            }
            _ => {}
        }
    }

    fn shape(&mut self, path: &BezPath, style: &Style, opacity: f64, blend: Blend) {
        if let Some(fill) = &style.fill {
            self.paint_fill(path, fill, opacity, blend);
        }
        let Some(stroke) = style.stroke.as_ref().filter(|s| s.width > 0.0) else {
            return;
        };
        let Paint::Solid { color } = stroke.paint else {
            return;
        };
        let cap = match stroke.cap {
            Cap::Butt => 0,
            Cap::Round => 1,
            Cap::Square => 2,
        };
        let join = match stroke.join {
            Join::Miter => 0,
            Join::Round => 1,
            Join::Bevel => 2,
        };
        self.content.push_str("q\n");
        let alpha = opacity * f64::from(color.0[3]) / 255.0;
        self.alpha(alpha, alpha, blend);
        let _ = writeln!(
            self.content,
            "{} RG {} w {cap} J {join} j",
            rgb(color),
            n(stroke.width)
        );
        if let Some([on, off]) = stroke.dash
            && on >= 0.0
            && off > 0.0
        {
            let _ = writeln!(self.content, "[{} {}] 0 d", n(on), n(off));
        }
        path_ops(&mut self.content, path);
        self.content.push_str("S\n");
        if stroke.start_arrow || stroke.end_arrow {
            let _ = writeln!(self.content, "{} rg", rgb(color));
            path_ops(&mut self.content, &arrowheads(path, stroke));
            self.content.push_str("f\n");
        }
        self.content.push_str("Q\n");
    }

    fn node(&mut self, node: &Node, parent: Affine) -> Result<(), Error> {
        if !node.visible || node.opacity <= 0.0 {
            return Ok(());
        }
        if !is_vector(node) {
            return self.drawn(node, parent);
        }
        let to = parent * node.transform;
        self.content.push_str("q\n");
        matrix(&mut self.content, node.transform);
        match &node.content {
            Content::Shape { style, .. } | Content::Boolean { style, .. } => {
                let outline = node.outline().unwrap_or_default();
                self.shape(&outline, style, node.opacity, node.blend);
            }
            Content::Text { text, style } => {
                for (own, glyphs) in self.text.colored(text) {
                    let fill = own.map(Paint::solid).or_else(|| style.fill.clone());
                    if let Some(fill) = fill {
                        self.paint_fill(&glyphs, &fill, node.opacity, node.blend);
                    }
                }
            }
            Content::Image { image } => {
                if let Some(asset) = self.page.images.get(&image.image).cloned() {
                    let crop = image.crop;
                    let k = (
                        image.width / crop.width().max(1e-9),
                        image.height / crop.height().max(1e-9),
                    );
                    let whole = Rect::new(
                        -crop.x0 * k.0,
                        -crop.y0 * k.1,
                        (f64::from(asset.width) - crop.x0) * k.0,
                        (f64::from(asset.height) - crop.y0) * k.1,
                    );
                    self.alpha(node.opacity, node.opacity, node.blend);
                    let _ = writeln!(
                        self.content,
                        "0 0 {} {} re W n",
                        n(image.width),
                        n(image.height)
                    );
                    let pixels = Pixels {
                        width: asset.width,
                        height: asset.height,
                        rgba: asset.rgba.clone(),
                    };
                    self.image(&pixels, whole)?;
                }
            }
            Content::Bitmap {
                width,
                height,
                pixels,
            } => {
                self.alpha(node.opacity, node.opacity, node.blend);
                let area = Rect::new(0.0, 0.0, (*width).into(), (*height).into());
                let pixels = Pixels {
                    width: *width,
                    height: *height,
                    rgba: pixels.to_rgba(),
                };
                self.image(&pixels, area)?;
            }
            Content::Group { .. } => {
                if let Some(clip) = node.clip_path() {
                    path_ops(&mut self.content, &clip);
                    self.content.push_str("W n\n");
                }
                for child in node.painted_children() {
                    self.node(child, to)?;
                }
            }
            Content::Instance { shown, .. } => {
                for child in shown.0.iter() {
                    self.node(child, to)?;
                }
            }
        }
        self.content.push_str("Q\n");
        Ok(())
    }
}

/// A text string as UTF-16 in hexadecimal.
fn text_string(text: &str) -> String {
    let mut out = String::from("<FEFF");
    for unit in text.encode_utf16() {
        let _ = write!(out, "{unit:04X}");
    }
    out.push('>');
    out
}

/// Every page of the drawing, leaving out symbols and the master page.
pub fn write_pdf(
    renderer: &mut Renderer,
    text: &mut dyn Outlines,
    document: &Document,
) -> Result<Vec<u8>, Error> {
    let mut writer = Writer {
        objects: Objects::default(),
        renderer,
        text,
        page: document.clone(),
        resources: Resources::default(),
        content: String::new(),
    };
    let catalog = writer.objects.reserve();
    let tree = writer.objects.reserve();
    let mut pages = Vec::new();
    let mut layers: Vec<(String, usize)> = Vec::new();
    for (index, (_, master, symbol)) in document.page_list().into_iter().enumerate() {
        if master || symbol {
            continue;
        }
        let mut page = document.clone();
        page.go_to_page(index);
        // One canvas pixel at the drawing's resolution, in points.
        let k = 72.0 / page.ppi.max(1.0);
        let (width, height) = (page.width * k, page.height * k);
        writer.page = page.clone();
        writer.resources = Resources::default();
        writer.content = String::new();
        // Canvas coordinates grow downward.
        matrix(
            &mut writer.content,
            Affine::new([k, 0.0, 0.0, -k, 0.0, height]),
        );
        if page.background.0[3] > 0 {
            let canvas = page.canvas().to_path(0.1);
            writer.paint_fill(&canvas, &Paint::solid(page.background), 1.0, Blend::Normal);
        }
        for layer in page.master_layers().to_vec() {
            writer.node(&layer, Affine::IDENTITY)?;
        }
        for layer in &page.layers {
            if !layer.visible {
                continue;
            }
            let found = layers.iter().find(|l| l.0 == layer.name).map(|l| l.1);
            let group = found.unwrap_or_else(|| {
                let body = format!("<< /Type /OCG /Name {} >>", text_string(&layer.name));
                let id = writer.objects.add(body);
                layers.push((layer.name.clone(), id));
                id
            });
            writer.resources.layers.push(group);
            let i = writer.resources.layers.len() - 1;
            let _ = writeln!(writer.content, "/OC /L{i} BDC");
            writer.node(layer, Affine::IDENTITY)?;
            writer.content.push_str("EMC\n");
        }
        let content = std::mem::take(&mut writer.content);
        let content = writer.objects.stream("", content.as_bytes())?;
        let list = |prefix: &str, ids: &[usize]| -> String {
            ids.iter()
                .enumerate()
                .map(|(i, id)| format!("/{prefix}{i} {id} 0 R "))
                .collect()
        };
        let states: String = writer
            .resources
            .states
            .iter()
            .enumerate()
            .map(|(i, s)| format!("/S{i} {s} "))
            .collect();
        let resources = format!(
            "<< /XObject << {}>> /ExtGState << {states}>> /Shading << {}>> /Properties << {}>> >>",
            list("I", &writer.resources.images),
            list("H", &writer.resources.shadings),
            list("L", &writer.resources.layers),
        );
        let id = writer.objects.add(format!(
            "<< /Type /Page /Parent {tree} 0 R /MediaBox [0 0 {} {}] /Resources {resources} /Contents {content} 0 R >>",
            n(width),
            n(height)
        ));
        pages.push(id);
    }
    let kids: Vec<String> = pages.iter().map(|p| format!("{p} 0 R")).collect();
    writer.objects.set(
        tree,
        format!(
            "<< /Type /Pages /Kids [{}] /Count {} >>",
            kids.join(" "),
            pages.len()
        ),
    );
    let groups: Vec<String> = layers.iter().map(|l| format!("{} 0 R", l.1)).collect();
    writer.objects.set(
        catalog,
        format!(
            "<< /Type /Catalog /Pages {tree} 0 R /OCProperties << /OCGs [{0}] /D << /Order [{0}] >> >> >>",
            groups.join(" ")
        ),
    );
    let mut out = b"%PDF-1.6\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in writer.objects.0.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).into_bytes());
        out.extend(body);
        out.extend(b"\nendobj\n");
    }
    let table = out.len();
    let count = offsets.len() + 1;
    out.extend(format!("xref\n0 {count}\n0000000000 65535 f \n").into_bytes());
    for offset in offsets {
        out.extend(format!("{offset:010} 00000 n \n").into_bytes());
    }
    out.extend(
        format!("trailer\n<< /Size {count} /Root {catalog} 0 R >>\nstartxref\n{table}\n%%EOF\n")
            .into_bytes(),
    );
    Ok(out)
}
