//! SVG and CSS, for using a drawing on the web.

use crate::{Error, Pixels};
use base64::Engine as _;
use flare_model::kurbo::{Affine, BezPath, Point, Rect, Shape as _};
use flare_model::{
    Blend, Cap, Color, Content, Document, Effect, Geometry, Join, Node, Paint, Stroke, TextAlign,
};
use flare_model::{StrokeAlign, bevel_sides, surround};
use flare_render::{Outlines, adjusted, arrowheads, gradient_image};
use std::fmt::Write as _;

/// A number without needless digits.
fn n(v: f64) -> String {
    let v = (v * 1000.0).round() / 1000.0;
    if v == 0.0 { "0".into() } else { format!("{v}") }
}

fn hex(Color([r, g, b, _]): Color) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn alpha(c: Color) -> f64 {
    f64::from(c.0[3]) / 255.0
}

/// A CSS color.
fn css_color(c: Color) -> String {
    match c.0 {
        [_, _, _, 255] => hex(c),
        [r, g, b, _] => format!("rgba({r}, {g}, {b}, {})", n(alpha(c))),
    }
}

fn blend_name(blend: Blend) -> Option<&'static str> {
    Some(match blend {
        Blend::Normal => return None,
        Blend::Multiply => "multiply",
        Blend::Screen => "screen",
        Blend::Overlay => "overlay",
        Blend::Darken => "darken",
        Blend::Lighten => "lighten",
        Blend::ColorDodge => "color-dodge",
        Blend::ColorBurn => "color-burn",
        Blend::HardLight => "hard-light",
        Blend::SoftLight => "soft-light",
        Blend::Difference => "difference",
        Blend::Exclusion => "exclusion",
        Blend::Hue => "hue",
        Blend::Saturation => "saturation",
        Blend::Color => "color",
        Blend::Luminosity => "luminosity",
        Blend::Additive => "plus-lighter",
        // The web has no such modes.
        Blend::Invert => "difference",
        Blend::Erase | Blend::Average | Blend::Negation | Blend::Subtractive => return None,
    })
}

struct Svg<'a> {
    document: &'a Document,
    text: &'a mut dyn Outlines,
    definitions: String,
    body: String,
    count: u32,
    adjust: Vec<[f64; 3]>,
}

impl Svg<'_> {
    fn next(&mut self) -> String {
        self.count += 1;
        format!("f{}", self.count)
    }

    fn color(&self, c: Color) -> Color {
        adjusted(c, &self.adjust)
    }

    /// The `fill` or `stroke` attributes for a paint; gradient points are fractions of `area`.
    fn paint(&mut self, attribute: &str, paint: &Paint, area: Rect) -> String {
        match paint {
            Paint::Pattern { image, scale } => {
                let Some(asset) = self.document.images.get(image) else {
                    return format!(" {attribute}=\"none\"");
                };
                let pixels = Pixels {
                    width: asset.width,
                    height: asset.height,
                    rgba: asset.rgba.clone(),
                };
                let Ok(png) = crate::png(&pixels) else {
                    return format!(" {attribute}=\"none\"");
                };
                let data = base64::engine::general_purpose::STANDARD.encode(png);
                let (w, h) = (
                    f64::from(asset.width) * scale,
                    f64::from(asset.height) * scale,
                );
                let id = self.next();
                let _ = write!(
                    self.definitions,
                    "<pattern id=\"{id}\" patternUnits=\"userSpaceOnUse\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\">\
                     <image width=\"{}\" height=\"{}\" href=\"data:image/png;base64,{data}\"/></pattern>",
                    n(area.x0),
                    n(area.y0),
                    n(w),
                    n(h),
                    n(w),
                    n(h),
                );
                format!(" {attribute}=\"url(#{id})\"")
            }
            Paint::Solid { color } => {
                let color = self.color(*color);
                let mut out = format!(" {attribute}=\"{}\"", hex(color));
                if color.0[3] < 255 {
                    let _ = write!(out, " {attribute}-opacity=\"{}\"", n(alpha(color)));
                }
                out
            }
            Paint::Shaped {
                shape,
                from,
                to,
                cross,
                stops,
            } => {
                let place = |f: &Point| {
                    Point::new(area.x0 + f.x * area.width(), area.y0 + f.y * area.height())
                };
                let mut stops = stops.clone();
                for s in &mut stops {
                    s.color = self.color(s.color);
                }
                // The web has no such gradients, so they are written as pictures.
                let filled = gradient_image(
                    *shape,
                    place(from),
                    place(to),
                    *cross,
                    &stops,
                    &area.to_path(0.1),
                    area.inflate(1.0, 1.0),
                    2.0,
                )
                .and_then(|f| {
                    let pixels = Pixels {
                        width: f.width.into(),
                        height: f.height.into(),
                        rgba: f.rgba,
                    };
                    Some((f.area, crate::png(&pixels).ok()?))
                });
                let Some((covered, png)) = filled else {
                    return format!(" {attribute}=\"none\"");
                };
                let data = base64::engine::general_purpose::STANDARD.encode(png);
                let id = self.next();
                let (x, y) = (n(covered.x0), n(covered.y0));
                let (w, h) = (n(covered.width()), n(covered.height()));
                let _ = write!(
                    self.definitions,
                    "<pattern id=\"{id}\" patternUnits=\"userSpaceOnUse\" x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\">\
                     <image width=\"{w}\" height=\"{h}\" preserveAspectRatio=\"none\" href=\"data:image/png;base64,{data}\"/></pattern>"
                );
                format!(" {attribute}=\"url(#{id})\"")
            }
            Paint::Linear { from, to, stops } | Paint::Radial { from, to, stops } => {
                let id = self.next();
                let at = |f: Point| {
                    Point::new(area.x0 + f.x * area.width(), area.y0 + f.y * area.height())
                };
                let (a, b) = (at(*from), at(*to));
                let (tag, geometry) = if matches!(paint, Paint::Linear { .. }) {
                    let line = format!(
                        "x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"",
                        n(a.x),
                        n(a.y),
                        n(b.x),
                        n(b.y)
                    );
                    ("linearGradient", line)
                } else {
                    let circle = format!(
                        "cx=\"{}\" cy=\"{}\" r=\"{}\"",
                        n(a.x),
                        n(a.y),
                        n(a.distance(b))
                    );
                    ("radialGradient", circle)
                };
                let mut sorted = stops.clone();
                sorted.sort_by(|a, b| a.offset.total_cmp(&b.offset));
                let mut list = String::new();
                for stop in sorted {
                    let color = self.color(stop.color);
                    let _ = write!(
                        list,
                        "<stop offset=\"{}\" stop-color=\"{}\" stop-opacity=\"{}\"/>",
                        n(stop.offset),
                        hex(color),
                        n(alpha(color)),
                    );
                }
                let _ = write!(
                    self.definitions,
                    "<{tag} id=\"{id}\" gradientUnits=\"userSpaceOnUse\" {geometry}>{list}</{tag}>"
                );
                format!(" {attribute}=\"url(#{id})\"")
            }
        }
    }

    /// A line on one side of a closed path: the fill, then the line with the other half cut
    /// away.
    fn one_sided(
        &mut self,
        path: &BezPath,
        attributes: &str,
        fill: Option<&Paint>,
        stroke: &Stroke,
        align: StrokeAlign,
        area: Rect,
    ) {
        let d = path.to_svg();
        let mut line = attributes.to_string();
        // A grained line has had its fill drawn already.
        if let Some(paint) = fill {
            let paint = self.paint("fill", paint, area);
            if line.contains(&paint) {
                let _ = write!(self.body, "<path d=\"{d}\"{paint}/>");
                line = line.replacen(&paint, " fill=\"none\"", 1);
            }
        }
        let id = self.next();
        if align == StrokeAlign::Inside {
            let _ = write!(
                self.definitions,
                "<clipPath id=\"{id}\"><path d=\"{d}\"/></clipPath>"
            );
            let _ = write!(
                self.body,
                "<g clip-path=\"url(#{id})\"><path d=\"{d}\"{line}/></g>"
            );
        } else {
            let reach = stroke.reach();
            let cover = path.bounding_box().inflate(reach, reach);
            let (x, y) = (n(cover.x0), n(cover.y0));
            let (w, h) = (n(cover.width()), n(cover.height()));
            let _ = write!(
                self.definitions,
                "<mask id=\"{id}\" maskUnits=\"userSpaceOnUse\" x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\">\
                 <rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"#fff\"/><path d=\"{d}\" fill=\"#000\"/></mask>"
            );
            let _ = write!(
                self.body,
                "<g mask=\"url(#{id})\"><path d=\"{d}\"{line}/></g>"
            );
        }
    }

    fn path(&mut self, path: &BezPath, fill: Option<&Paint>, stroke: Option<&Stroke>, area: Rect) {
        let mut attributes = match fill {
            Some(paint) => self.paint("fill", paint, area),
            None => " fill=\"none\"".into(),
        };
        let stroke = stroke.filter(|s| s.width > 0.0);
        // A brush tip is written as the shapes it stamps.
        if let Some((s, brush)) = stroke.and_then(|s| Some((s, s.tip?))) {
            if fill.is_some() {
                self.path(path, fill, None, area);
            }
            let paint = self.paint("fill", &s.paint, area);
            if let Some(asset) = brush.picture.and_then(|i| self.document.images.get(&i)) {
                let (w, h) = (f64::from(asset.width), f64::from(asset.height));
                let data = base64::engine::general_purpose::STANDARD.encode(&asset.bytes);
                let kind = if asset.bytes.starts_with(b"\x89PNG") {
                    "png"
                } else {
                    "jpeg"
                };
                for stamp in brush.stamps(path, s.width).into_iter().take(500) {
                    let k = stamp.size / w.max(h).max(1.0);
                    let _ = write!(
                        self.body,
                        "<image transform=\"translate({} {}) rotate({}) scale({})\" x=\"{}\" y=\"{}\" width=\"{w}\" height=\"{h}\" href=\"data:image/{kind};base64,{data}\"/>",
                        n(stamp.at.x),
                        n(stamp.at.y),
                        n(stamp.angle.to_degrees()),
                        n(k),
                        n(-w / 2.0),
                        n(-h / 2.0),
                    );
                }
            } else {
                let stamps = brush.outline(path, s.softened().0);
                let _ = write!(self.body, "<path d=\"{}\"{paint}/>", stamps.to_svg());
            }
            return;
        }
        // A soft line is a narrower one, blurred, over the sharp fill.
        if let Some(s) = stroke.filter(|s| s.softened().1 > 0.0) {
            if fill.is_some() {
                self.path(path, fill, None, area);
            }
            let (width, spread) = s.softened();
            let id = self.next();
            let reach = s.reach();
            let cover = path.bounding_box().inflate(reach, reach);
            let _ = write!(
                self.definitions,
                "<filter id=\"{id}\" filterUnits=\"userSpaceOnUse\" x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\">\
                 <feGaussianBlur stdDeviation=\"{}\"/></filter>",
                n(cover.x0),
                n(cover.y0),
                n(cover.width()),
                n(cover.height()),
                n(spread),
            );
            let mut sharp = s.clone();
            (sharp.width, sharp.soft) = (width, 0.0);
            let _ = write!(self.body, "<g filter=\"url(#{id})\">");
            self.path(path, None, Some(&sharp), area);
            self.body.push_str("</g>");
            return;
        }
        if let Some(s) = stroke {
            attributes += &self.paint("stroke", &s.paint, area);
            let line = s.drawn(s.align_on(path));
            let cap = match line.cap {
                Cap::Butt => "butt",
                Cap::Round => "round",
                Cap::Square => "square",
            };
            let join = match s.join {
                Join::Miter => "miter",
                Join::Round => "round",
                Join::Bevel => "bevel",
            };
            let _ = write!(
                attributes,
                " stroke-width=\"{}\" stroke-linecap=\"{cap}\" stroke-linejoin=\"{join}\"",
                n(line.width),
            );
            if let Some([on, off]) = line.dash {
                let _ = write!(attributes, " stroke-dasharray=\"{} {}\"", n(on), n(off));
            }
        }
        let mut grained = false;
        let grain = stroke.and_then(|s| Some((s, s.texture.filter(|t| t.amount > 0.0)?)));
        // The fill goes first and unmasked when the line has a grain.
        if let Some((s, texture)) = grain {
            if let Some(paint) = fill {
                let paint = self.paint("fill", paint, area);
                let _ = write!(self.body, "<path d=\"{}\"{paint}/>", path.to_svg());
                attributes = attributes.replacen(&paint, " fill=\"none\"", 1);
            }
            let tile: Vec<u8> = texture
                .tile()
                .iter()
                .flat_map(|&a| [255 - a, 255 - a, 255 - a, 255])
                .collect();
            let side = flare_model::TEXTURE_SIDE;
            if let Ok(png) = crate::png(&Pixels {
                width: side,
                height: side,
                rgba: tile,
            }) {
                let data = base64::engine::general_purpose::STANDARD.encode(png);
                let (pattern, mask) = (self.next(), self.next());
                let reach = s.reach();
                let cover = path.bounding_box().inflate(reach, reach);
                let (x, y) = (n(cover.x0), n(cover.y0));
                let (w, h) = (n(cover.width()), n(cover.height()));
                let _ = write!(
                    self.definitions,
                    "<pattern id=\"{pattern}\" patternUnits=\"userSpaceOnUse\" width=\"{side}\" height=\"{side}\">\
                     <image width=\"{side}\" height=\"{side}\" href=\"data:image/png;base64,{data}\"/></pattern>\
                     <mask id=\"{mask}\" maskUnits=\"userSpaceOnUse\" x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\">\
                     <rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"url(#{pattern})\"/></mask>"
                );
                let _ = write!(self.body, "<g mask=\"url(#{mask})\">");
                grained = true;
            }
        }
        match stroke.map(|s| (s, s.align_on(path))) {
            Some((s, align)) if align != StrokeAlign::Center => {
                self.one_sided(path, &attributes, fill, s, align, area);
            }
            _ => {
                let _ = write!(self.body, "<path d=\"{}\"{attributes}/>", path.to_svg());
            }
        }
        if let Some(s) = stroke.filter(|s| s.start_arrow || s.end_arrow) {
            let paint = self.paint("fill", &s.paint, area);
            let _ = write!(
                self.body,
                "<path d=\"{}\"{paint}/>",
                arrowheads(path, s).to_svg()
            );
        }
        if grained {
            self.body.push_str("</g>");
        }
    }

    fn filter(&mut self, effect: &Effect) -> Option<String> {
        let drop = |dx: f64, dy: f64, blur: f64, c: Color| {
            format!(
                "<feDropShadow dx=\"{}\" dy=\"{}\" stdDeviation=\"{}\" flood-color=\"{}\" flood-opacity=\"{}\"/>",
                n(dx),
                n(dy),
                n(blur.abs()),
                hex(c),
                n(alpha(c)),
            )
        };
        let primitive = match *effect {
            Effect::Shadow {
                dx,
                dy,
                blur,
                color,
                ..
            } => drop(dx, dy, blur, color),
            Effect::Glow { blur, color, .. } => drop(0.0, 0.0, blur, color),
            Effect::Blur { radius } => {
                format!("<feGaussianBlur stdDeviation=\"{}\"/>", n(radius.abs()))
            }
            _ => {
                return None;
            }
        };
        let id = self.next();
        let _ = write!(
            self.definitions,
            "<filter id=\"{id}\" x=\"-100%\" y=\"-100%\" width=\"300%\" height=\"300%\" \
             color-interpolation-filters=\"sRGB\">{primitive}</filter>"
        );
        Some(id)
    }

    /// Opens a group that hides what the node's mask hides; returns how many it opened.
    fn mask(&mut self, node: &Node) -> Result<usize, Error> {
        let (Some(mask), Some(placement)) = (&node.mask, node.mask_placement()) else {
            return Ok(0);
        };
        let (width, height) = (mask.pixels.width(), mask.pixels.height());
        let data = base64::engine::general_purpose::STANDARD.encode(crate::png(&Pixels {
            width,
            height,
            rgba: mask.pixels.to_rgba(),
        })?);
        let id = self.next();
        let m = placement.as_coeffs().map(n).join(" ");
        // White shows; the hidden pixels are black on top of it. The white reaches well past
        // the mask, because everything outside it shows.
        let (w, h) = (f64::from(width), f64::from(height));
        let (x, y, wide, high) = (
            n(-w - 100.0),
            n(-h - 100.0),
            n(w * 3.0 + 200.0),
            n(h * 3.0 + 200.0),
        );
        let _ = write!(
            self.definitions,
            "<mask id=\"{id}\" maskUnits=\"userSpaceOnUse\" x=\"-100000\" y=\"-100000\" width=\"200000\" height=\"200000\">\
             <g transform=\"matrix({m})\"><rect x=\"{x}\" y=\"{y}\" width=\"{wide}\" height=\"{high}\" fill=\"#fff\"/>\
             <image width=\"{width}\" height=\"{height}\" href=\"data:image/png;base64,{data}\"/></g></mask>"
        );
        let _ = write!(self.body, "<g mask=\"url(#{id})\">");
        Ok(1)
    }

    /// Inner shadows and bevels, drawn as the renderer draws them.
    fn inner_effects(&mut self, node: &Node) {
        for inner in node.effects.iter().filter_map(Effect::inner) {
            let shape = match &node.content {
                Content::Shape { style, .. } | Content::Boolean { style, .. } => {
                    match node.outline() {
                        Some(outline) if style.fill.is_some() => outline,
                        _ => continue,
                    }
                }
                Content::Text { text, .. } => self.text.outline(text).clone(),
                Content::Image { .. } | Content::Bitmap { .. } => {
                    node.local_box().unwrap_or_default().to_path(0.1)
                }
                Content::Group { .. } | Content::Instance { .. } => continue,
            };
            let (clip, blur) = (self.next(), self.next());
            let _ = write!(
                self.definitions,
                "<clipPath id=\"{clip}\"><path d=\"{}\"/></clipPath>\
                 <filter id=\"{blur}\" x=\"-50%\" y=\"-50%\" width=\"200%\" height=\"200%\">\
                 <feGaussianBlur stdDeviation=\"{}\"/></filter>",
                shape.to_svg(),
                n(inner.blur),
            );
            let frame = surround(&shape, inner.reach).to_svg();
            let [a, b, c, d, ..] = node.transform.as_coeffs();
            let back = Affine::new([a, b, c, d, 0.0, 0.0]).inverse();
            let _ = write!(self.body, "<g clip-path=\"url(#{clip})\">");
            for &(shift, color) in &inner.sides {
                let shift = if inner.turns {
                    shift
                } else {
                    (back * shift.to_point()).to_vec2()
                };
                let _ = write!(
                    self.body,
                    "<g filter=\"url(#{blur})\"><path d=\"{frame}\" transform=\"translate({} {})\" \
                     fill-rule=\"evenodd\" fill=\"{}\" fill-opacity=\"{}\"/></g>",
                    n(shift.x),
                    n(shift.y),
                    hex(color),
                    n(alpha(color)),
                );
            }
            self.body.push_str("</g>");
        }
    }

    fn picture(&mut self, image: &flare_model::ImageSpec) -> Result<(), Error> {
        let Some(asset) = self.document.images.get(&image.image) else {
            return Ok(());
        };
        let (mime, bytes) = if self.adjust.is_empty() {
            let mime = match image::guess_format(&asset.bytes) {
                Ok(image::ImageFormat::Jpeg) => "image/jpeg",
                Ok(image::ImageFormat::Gif) => "image/gif",
                Ok(image::ImageFormat::WebP) => "image/webp",
                _ => "image/png",
            };
            (mime, asset.bytes.clone())
        } else {
            let rgba = asset
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|p| self.color(Color(*p)).0)
                .collect();
            let pixels = Pixels {
                width: asset.width,
                height: asset.height,
                rgba,
            };
            ("image/png", crate::png(&pixels)?)
        };
        let data = base64::engine::general_purpose::STANDARD.encode(bytes);
        // A nested viewport shows just one part; nine-slice pictures have nine.
        for (from, into) in image.parts() {
            let _ = write!(
                self.body,
                "<svg x=\"{}\" y=\"{}\" width=\"{}\" height=\"{}\" viewBox=\"{} {} {} {}\" preserveAspectRatio=\"none\">\
                 <image width=\"{}\" height=\"{}\" href=\"data:{mime};base64,{data}\"/></svg>",
                n(into.x0),
                n(into.y0),
                n(into.width()),
                n(into.height()),
                n(from.x0),
                n(from.y0),
                n(from.width()),
                n(from.height()),
                asset.width,
                asset.height,
            );
        }
        Ok(())
    }

    fn node(&mut self, node: &Node) -> Result<(), Error> {
        if !node.visible || node.opacity <= 0.0 {
            return Ok(());
        }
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
        // Blending, opacity and filters wrap the placed object, so their sizes are unscaled.
        let mut open = 0;
        let mut wrap = String::new();
        if let Some(mode) = blend_name(node.blend) {
            let _ = write!(wrap, " style=\"mix-blend-mode:{mode}\"");
        }
        if node.opacity < 1.0 {
            let _ = write!(wrap, " opacity=\"{}\"", n(node.opacity));
        }
        if !wrap.is_empty() {
            let _ = write!(self.body, "<g{wrap}>");
            open += 1;
        }
        for effect in node.effects.iter().rev() {
            if let Some(id) = self.filter(effect) {
                let _ = write!(self.body, "<g filter=\"url(#{id})\">");
                open += 1;
            }
        }
        if node.transform != Affine::IDENTITY {
            let m = node.transform.as_coeffs().map(n).join(" ");
            let _ = write!(self.body, "<g transform=\"matrix({m})\">");
            open += 1;
        }
        open += self.mask(node)?;
        match &node.content {
            Content::Shape { style, .. } | Content::Boolean { style, .. } => {
                if let Some(outline) = node.outline() {
                    let area = outline.bounding_box();
                    self.path(&outline, style.fill.as_ref(), style.stroke.as_ref(), area);
                }
            }
            // Letters become outlines, so they look the same without the font.
            Content::Text { text, style } => {
                let area = node.local_box().unwrap_or_default();
                for (own, glyphs) in self.text.colored(text) {
                    let own = own.map(Paint::solid);
                    let fill = own.as_ref().or(style.fill.as_ref());
                    self.path(&glyphs, fill, style.stroke.as_ref(), area);
                }
            }
            Content::Image { image } => self.picture(image)?,
            Content::Bitmap {
                width,
                height,
                pixels,
            } => {
                let rgba = pixels
                    .to_rgba()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|p| self.color(Color(*p)).0)
                    .collect();
                let data = base64::engine::general_purpose::STANDARD.encode(crate::png(&Pixels {
                    width: *width,
                    height: *height,
                    rgba,
                })?);
                let _ = write!(
                    self.body,
                    "<image width=\"{width}\" height=\"{height}\" href=\"data:image/png;base64,{data}\"/>"
                );
            }
            Content::Group { .. } => {
                let clip = node.clip_path().map(|path| {
                    let id = self.next();
                    let d = path.to_svg();
                    let _ = write!(
                        self.definitions,
                        "<clipPath id=\"{id}\"><path d=\"{d}\"/></clipPath>"
                    );
                    let _ = write!(self.body, "<g clip-path=\"url(#{id})\">");
                });
                for child in node.painted_children() {
                    self.node(child)?;
                }
                if clip.is_some() {
                    self.body.push_str("</g>");
                }
            }
            Content::Instance { shown, .. } => {
                for layer in shown.0.iter() {
                    self.node(layer)?;
                }
            }
        }
        self.inner_effects(node);
        for _ in 0..open {
            self.body.push_str("</g>");
        }
        self.adjust.truncate(adjustments);
        Ok(())
    }
}

/// The drawing as SVG.
pub fn svg(document: &Document, text: &mut dyn Outlines) -> Result<String, Error> {
    let mut svg = Svg {
        document,
        text,
        definitions: String::new(),
        body: String::new(),
        count: 0,
        adjust: Vec::new(),
    };
    let (w, h) = (n(document.width), n(document.height));
    if document.background.0[3] > 0 {
        let paint = svg.paint(
            "fill",
            &Paint::solid(document.background),
            document.canvas(),
        );
        let _ = write!(svg.body, "<rect width=\"{w}\" height=\"{h}\"{paint}/>");
    }
    for layer in document.master_layers().iter().chain(&document.layers) {
        svg.node(layer)?;
    }
    let definitions = if svg.definitions.is_empty() {
        String::new()
    } else {
        format!("<defs>{}</defs>", svg.definitions)
    };
    Ok(format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\">{definitions}{}</svg>",
        svg.body
    ))
}

fn css_paint(paint: &Paint, width: f64, height: f64) -> String {
    let stops = |stops: &[flare_model::GradientStop]| {
        let mut sorted = stops.to_vec();
        sorted.sort_by(|a, b| a.offset.total_cmp(&b.offset));
        sorted
            .iter()
            .map(|s| format!("{} {}%", css_color(s.color), n(s.offset * 100.0)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    match paint {
        Paint::Pattern { .. } => "/* a repeated picture */ transparent".into(),
        Paint::Solid { color } => css_color(*color),
        Paint::Linear {
            from,
            to,
            stops: list,
        } => {
            // CSS measures the angle clockwise from "to top".
            let angle = ((to.x - from.x) * width)
                .atan2(-(to.y - from.y) * height)
                .to_degrees();
            format!("linear-gradient({}deg, {})", n(angle), stops(list))
        }
        // The nearest CSS has: a sweep for the cone, rings for the rest.
        Paint::Shaped {
            shape: flare_model::GradientShape::Cone,
            from,
            stops: list,
            ..
        } => format!(
            "conic-gradient(from 90deg at {}% {}%, {})",
            n(from.x * 100.0),
            n(from.y * 100.0),
            stops(list),
        ),
        Paint::Shaped {
            from,
            to,
            stops: list,
            ..
        }
        | Paint::Radial {
            from,
            to,
            stops: list,
        } => {
            let radius = ((to.x - from.x) * width).hypot((to.y - from.y) * height);
            format!(
                "radial-gradient(circle {}px at {}% {}%, {})",
                n(radius),
                n(from.x * 100.0),
                n(from.y * 100.0),
                stops(list),
            )
        }
    }
}

/// CSS that looks like an object, as far as CSS can.
pub fn css(node: &Node) -> String {
    let Some(area) = node.local_box() else {
        return String::new();
    };
    let [a, b, c, d, ..] = node.transform.as_coeffs();
    let (w, h) = (area.width() * a.hypot(b), area.height() * c.hypot(d));
    let mut out = format!("width: {}px;\nheight: {}px;\n", n(w), n(h));
    let angle = b.atan2(a).to_degrees();
    if angle.abs() > 0.001 {
        let _ = writeln!(out, "transform: rotate({}deg);", n(angle));
    }
    match &node.content {
        Content::Text { text, style } => {
            let _ = writeln!(
                out,
                "font-family: \"{}\";",
                text.font.replace(['"', '\\'], "")
            );
            let _ = writeln!(out, "font-size: {}px;", n(text.size));
            let _ = writeln!(out, "font-weight: {};", text.weight);
            if text.italic {
                out.push_str("font-style: italic;\n");
            }
            if text.underline {
                out.push_str("text-decoration: underline;\n");
            }
            let _ = writeln!(out, "line-height: {};", n(text.line_height));
            if text.spacing != 0.0 {
                let _ = writeln!(out, "letter-spacing: {}px;", n(text.spacing));
            }
            if text.align != TextAlign::Left {
                let align = match text.align {
                    TextAlign::Center => "center",
                    TextAlign::Justify => "justify",
                    _ => "right",
                };
                let _ = writeln!(out, "text-align: {align};");
            }
            if let Some(Paint::Solid { color }) = &style.fill {
                let _ = writeln!(out, "color: {};", css_color(*color));
            }
        }
        _ => {
            if let Some(style) = node.style() {
                if let Some(fill) = &style.fill {
                    let _ = writeln!(out, "background: {};", css_paint(fill, w, h));
                }
                if let Some(s) = style.stroke.as_ref().filter(|s| s.width > 0.0) {
                    let line = if s.dash.is_some() { "dashed" } else { "solid" };
                    let color = match &s.paint {
                        Paint::Solid { color } => *color,
                        Paint::Linear { stops, .. }
                        | Paint::Radial { stops, .. }
                        | Paint::Shaped { stops, .. } => {
                            stops.first().map_or(Color::BLACK, |s| s.color)
                        }
                        Paint::Pattern { .. } => Color::BLACK,
                    };
                    // An outline is drawn around a box, a border within it.
                    let side = if s.align == StrokeAlign::Outside {
                        "outline"
                    } else {
                        "border"
                    };
                    let _ = writeln!(out, "{side}: {}px {line} {};", n(s.width), css_color(color));
                }
            }
            match &node.content {
                Content::Shape {
                    geometry: Geometry::Rect { radius, .. },
                    ..
                } if *radius > 0.0 => {
                    let _ = writeln!(out, "border-radius: {}px;", n(*radius));
                }
                Content::Shape {
                    geometry: Geometry::Ellipse { .. },
                    ..
                } => {
                    out.push_str("border-radius: 50%;\n");
                }
                Content::Shape {
                    geometry: Geometry::Rect { .. },
                    ..
                }
                | Content::Image { .. }
                | Content::Bitmap { .. } => {}
                _ => out.push_str("/* This outline is not a box: copy it as SVG instead. */\n"),
            }
        }
    }
    let shadows: Vec<String> = node
        .effects
        .iter()
        .filter_map(|e| match *e {
            Effect::Shadow {
                dx,
                dy,
                blur,
                color,
                ..
            } => Some(format!(
                "{}px {}px {}px {}",
                n(dx),
                n(dy),
                n(blur.abs() * 2.0),
                css_color(color)
            )),
            Effect::Glow { blur, color, .. } => Some(format!(
                "0 0 {}px {}",
                n(blur.abs() * 2.0),
                css_color(color)
            )),
            Effect::Bevel {
                width,
                strength,
                angle,
            } => Some(
                bevel_sides(width, strength, angle)
                    .map(|(shift, color)| {
                        format!(
                            "inset {}px {}px {}px {}",
                            n(shift.x),
                            n(shift.y),
                            n(width.abs()),
                            css_color(color)
                        )
                    })
                    .join(", "),
            ),
            // Text shadows cannot point inward.
            Effect::InnerShadow {
                dx,
                dy,
                blur,
                color,
            } if !matches!(node.content, Content::Text { .. }) => Some(format!(
                "inset {}px {}px {}px {}",
                n(dx),
                n(dy),
                n(blur.abs() * 2.0),
                css_color(color)
            )),
            _ => None,
        })
        .collect();
    if !shadows.is_empty() {
        let property = if matches!(node.content, Content::Text { .. }) {
            "text-shadow"
        } else {
            "box-shadow"
        };
        let _ = writeln!(out, "{property}: {};", shadows.join(", "));
    }
    for effect in &node.effects {
        if let Effect::Blur { radius } = effect {
            let _ = writeln!(out, "filter: blur({}px);", n(radius.abs()));
        }
    }
    if node.opacity < 1.0 {
        let _ = writeln!(out, "opacity: {};", n(node.opacity));
    }
    if let Some(mode) = blend_name(node.blend) {
        let _ = writeln!(out, "mix-blend-mode: {mode};");
    }
    out
}
