//! Reads SVG as editable objects: shapes stay shapes, text stays text, and groups stay
//! groups. Written for the drawings other design programs write; what is not understood is
//! named in the warnings.

#[cfg(test)]
mod tests;
mod values;

use crate::{Error, decode};
use flare_model::kurbo::{Affine, BezPath, Point, Rect, Shape as _};
use flare_model::{
    Blend, Cap, Color, Content, Document, Geometry, GradientStop, ImageSpec, Join, Node, Paint,
    Path, Stroke, Style, TextAlign, TextSpec,
};
use roxmltree::Node as Xml;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use values::{color, length, numbers, transform};

/// Larger files are refused.
const MOST_BYTES: usize = 32 << 20;
/// Elements nested deeper than this are refused before parsing.
const DEEPEST_XML: usize = 200;
/// More objects than this are left out.
const MOST_OBJECTS: usize = 50_000;
/// Groups are kept this deep; further in, their objects join the parent.
const DEEPEST_GROUP: usize = 20;
/// `use` inside `use` is followed this far.
const DEEPEST_USE: usize = 8;

/// Whether these bytes look like an SVG file.
pub fn is_svg(bytes: &[u8]) -> bool {
    let start = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    let head = String::from_utf8_lossy(&start[..start.len().min(4096)]);
    let head = head.trim_start();
    head.starts_with("<svg") || (head.starts_with('<') && head.contains("<svg"))
}

/// The deepest nesting of tags, counted roughly, so that the parser cannot run out of stack.
fn nesting(text: &str) -> usize {
    let bytes = text.as_bytes();
    let (mut depth, mut most) = (0usize, 0usize);
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            match bytes.get(i + 1) {
                Some(b'/') => depth = depth.saturating_sub(1),
                Some(b'!' | b'?') => {}
                _ => {
                    depth += 1;
                    most = most.max(depth);
                    // A tag that closes itself adds no depth.
                    let end = bytes[i..].iter().position(|&b| b == b'>');
                    if end.is_some_and(|e| e > 0 && bytes[i + e - 1] == b'/') {
                        depth -= 1;
                    }
                }
            }
        }
        i += 1;
    }
    most
}

/// The painting settings in force at an element, as written.
#[derive(Clone, Default)]
struct Look {
    values: HashMap<String, String>,
}

/// Properties that children take from their parents.
const INHERITED: &[&str] = &[
    "color",
    "fill",
    "fill-opacity",
    "stroke",
    "stroke-width",
    "stroke-opacity",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-dasharray",
    "font-family",
    "font-size",
    "font-weight",
    "font-style",
    "text-anchor",
    "text-decoration",
    "letter-spacing",
    "visibility",
];
/// Properties of one element alone.
const OWN: &[&str] = &[
    "opacity",
    "display",
    "clip-path",
    "mask",
    "filter",
    "mix-blend-mode",
    "stop-color",
    "stop-opacity",
    "fill-rule",
];

/// One selector of a style sheet and its declarations.
struct Rule {
    selector: String,
    declarations: Vec<(String, String)>,
}

fn declarations(text: &str) -> impl Iterator<Item = (String, String)> + '_ {
    text.split(';').filter_map(|d| {
        let (name, value) = d.split_once(':')?;
        let value = value.trim().trim_end_matches("!important").trim();
        Some((name.trim().to_ascii_lowercase(), value.to_string()))
    })
}

fn style_sheet(text: &str, rules: &mut Vec<Rule>) {
    // Comments go first.
    let mut clean = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("/*") {
        clean.push_str(&rest[..start]);
        rest = rest[start..]
            .find("*/")
            .map_or("", |end| &rest[start + end + 2..]);
    }
    clean.push_str(rest);
    for block in clean.split('}').take(10_000) {
        let Some((selectors, body)) = block.split_once('{') else {
            continue;
        };
        let list: Vec<(String, String)> = declarations(body).collect();
        for selector in selectors.split(',') {
            rules.push(Rule {
                selector: selector.trim().to_string(),
                declarations: list.clone(),
            });
        }
    }
}

struct Import<'a, 'input> {
    document: Document,
    ids: HashMap<&'a str, Xml<'a, 'input>>,
    rules: Vec<Rule>,
    warnings: BTreeSet<String>,
    /// The size that percentages are of.
    view: (f64, f64),
    objects: usize,
    uses: usize,
}

impl<'a, 'input> Import<'a, 'input> {
    fn warn(&mut self, what: &str) {
        self.warnings.insert(what.into());
    }

    /// The settings at an element: the parent's inherited ones, then its own attributes, style
    /// sheet rules and `style` attribute, each winning over the one before.
    fn look(&self, element: Xml, parent: &Look) -> Look {
        let mut values: HashMap<String, String> = parent
            .values
            .iter()
            .filter(|(k, _)| INHERITED.contains(&k.as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let mut set = |name: &str, value: &str| {
            if value.trim() != "inherit" && (INHERITED.contains(&name) || OWN.contains(&name)) {
                values.insert(name.into(), value.trim().into());
            }
        };
        for attribute in element.attributes() {
            set(attribute.name(), attribute.value());
        }
        let tag = element.tag_name().name();
        let classes: Vec<&str> = element
            .attribute("class")
            .unwrap_or("")
            .split_whitespace()
            .collect();
        let id = element.attribute("id");
        // Tag rules first, then classes, then ids.
        for rank in 0..3 {
            for rule in &self.rules {
                let s = rule.selector.as_str();
                let matches = match rank {
                    0 => s == tag || s == "*",
                    1 => s
                        .split_once('.')
                        .is_some_and(|(t, c)| (t.is_empty() || t == tag) && classes.contains(&c)),
                    _ => s.strip_prefix('#').is_some_and(|i| Some(i) == id),
                };
                if matches {
                    for (name, value) in &rule.declarations {
                        set(name, value);
                    }
                }
            }
        }
        if let Some(style) = element.attribute("style") {
            for (name, value) in declarations(style) {
                set(&name, &value);
            }
        }
        Look { values }
    }

    /// The element a `url(#id)` or `#id` names.
    fn referred(&self, value: &str) -> Option<Xml<'a, 'input>> {
        let value = value.trim();
        let value = value
            .strip_prefix("url(")
            .map_or(value, |v| v.split(')').next().unwrap_or(""));
        let id = value.trim().trim_matches(['"', '\'']).strip_prefix('#')?;
        self.ids.get(id).copied()
    }

    fn attribute_length(&self, element: Xml, name: &str, whole: f64) -> f64 {
        element
            .attribute(name)
            .and_then(|v| length(v, whole))
            .unwrap_or(0.0)
    }

    /// A gradient and whatever it takes from the ones it refers to.
    fn gradient_chain(&self, first: Xml<'a, 'input>) -> Vec<Xml<'a, 'input>> {
        let mut chain = vec![first];
        while chain.len() < 8 {
            let Some(next) = chain
                .last()
                .and_then(|g| href(*g))
                .and_then(|h| self.referred(h))
            else {
                break;
            };
            chain.push(next);
        }
        chain
    }

    /// The paint a `fill` or `stroke` value means. `area` is the object's box in its own
    /// coordinates.
    fn paint(&mut self, value: &str, look: &Look, opacity: f64, area: Rect) -> Option<Paint> {
        let value = value.trim();
        if value == "none" || value == "transparent" {
            return None;
        }
        if value.starts_with("url(") {
            let Some(target) = self.referred(value) else {
                self.warn("some paints that refer to nothing");
                return None;
            };
            return match target.tag_name().name() {
                kind @ ("linearGradient" | "radialGradient") => {
                    self.gradient(target, kind == "radialGradient", look, opacity, area)
                }
                _ => {
                    self.warn("pattern paints (shown gray)");
                    Some(Paint::solid(faded(Color([128, 128, 128, 255]), opacity)))
                }
            };
        }
        let current = look.values.get("color").and_then(|c| color(c));
        let found = if value.eq_ignore_ascii_case("currentcolor") {
            current.or(Some(Color::BLACK))
        } else {
            color(value)
        };
        match found {
            Some(c) => Some(Paint::solid(faded(c, opacity))),
            None => {
                self.warn("some colors (shown black)");
                Some(Paint::solid(faded(Color::BLACK, opacity)))
            }
        }
    }

    fn gradient(
        &mut self,
        element: Xml<'a, 'input>,
        radial: bool,
        look: &Look,
        opacity: f64,
        area: Rect,
    ) -> Option<Paint> {
        let chain = self.gradient_chain(element);
        let find = |name: &str| chain.iter().find_map(|g| g.attribute(name));
        let mut stops = Vec::new();
        if let Some(owner) = chain
            .iter()
            .find(|g| g.children().any(|c| c.tag_name().name() == "stop"))
        {
            let mut last = 0.0f64;
            for stop in owner
                .children()
                .filter(|c| c.tag_name().name() == "stop")
                .take(256)
            {
                let own = self.look(stop, look);
                let offset = stop.attribute("offset").and_then(|v| length(v, 1.0));
                last = offset.unwrap_or(0.0).clamp(last, 1.0);
                let c = own
                    .values
                    .get("stop-color")
                    .and_then(|v| color(v))
                    .unwrap_or(Color::BLACK);
                let alpha = own
                    .values
                    .get("stop-opacity")
                    .and_then(|v| length(v, 1.0))
                    .unwrap_or(1.0);
                stops.push(GradientStop {
                    offset: last,
                    color: faded(c, alpha * opacity),
                });
            }
        }
        match stops.as_slice() {
            [] => return None,
            [only] => return Some(Paint::solid(only.color)),
            _ => {}
        }
        let user = find("gradientUnits") == Some("userSpaceOnUse");
        let matrix = find("gradientTransform").map_or(Affine::IDENTITY, transform);
        let (vw, vh) = if user { self.view } else { (1.0, 1.0) };
        let at = |name: &str, whole: f64, or: &str| {
            find(name)
                .or(Some(or))
                .and_then(|v| length(v, whole))
                .unwrap_or(0.0)
        };
        let (from, to) = if radial {
            let c = Point::new(at("cx", vw, "50%"), at("cy", vh, "50%"));
            let r = at("r", vw, "50%");
            (c, Point::new(c.x + r, c.y))
        } else {
            (
                Point::new(at("x1", vw, "0%"), at("y1", vh, "0%")),
                Point::new(at("x2", vw, "100%"), at("y2", vh, "0%")),
            )
        };
        // Handles are kept as fractions of the object's box.
        let place = |p: Point| {
            let p = matrix * p;
            if user {
                Point::new(
                    (p.x - area.x0) / area.width().max(1e-6),
                    (p.y - area.y0) / area.height().max(1e-6),
                )
            } else {
                p
            }
        };
        let (from, to) = (place(from), place(to));
        Some(if radial {
            Paint::Radial { from, to, stops }
        } else {
            Paint::Linear { from, to, stops }
        })
    }

    /// Fill and line for an outline whose box is `area`.
    fn style(&mut self, look: &Look, area: Rect) -> Style {
        let number = |name: &str, or: f64| {
            look.values
                .get(name)
                .and_then(|v| length(v, 1.0))
                .unwrap_or(or)
        };
        let fill_value = look.values.get("fill").cloned();
        let fill = self.paint(
            fill_value.as_deref().unwrap_or("black"),
            look,
            number("fill-opacity", 1.0),
            area,
        );
        let stroke_value = look.values.get("stroke").cloned();
        let opacity = number("stroke-opacity", 1.0);
        let width = look
            .values
            .get("stroke-width")
            .and_then(|v| length(v, self.view.0))
            .unwrap_or(1.0);
        let stroke = stroke_value
            .and_then(|v| self.paint(&v, look, opacity, area))
            .filter(|_| width > 0.0)
            .map(|paint| {
                let mut stroke = Stroke::new(paint, width);
                stroke.cap = match look.values.get("stroke-linecap").map(String::as_str) {
                    Some("round") => Cap::Round,
                    Some("square") => Cap::Square,
                    _ => Cap::Butt,
                };
                stroke.join = match look.values.get("stroke-linejoin").map(String::as_str) {
                    Some("round") => Join::Round,
                    Some("bevel") => Join::Bevel,
                    _ => Join::Miter,
                };
                let dash = look
                    .values
                    .get("stroke-dasharray")
                    .map(|v| numbers(v))
                    .unwrap_or_default();
                stroke.dash = match dash.as_slice() {
                    [] => None,
                    [on] if *on > 0.0 => Some([*on, *on]),
                    [on, off, ..] if *off > 0.0 && *on >= 0.0 => {
                        if dash.len() > 2 {
                            self.warn("dash patterns of more than two lengths");
                        }
                        Some([*on, *off])
                    }
                    _ => None,
                };
                stroke
            });
        Style { fill, stroke }
    }

    fn node(&mut self, name: &str, content: Content, at: Affine) -> Node {
        self.objects += 1;
        let mut node = self.document.new_node(name, content);
        node.transform = at;
        node
    }

    /// A drawn shape, with `at` placing its own coordinates.
    fn shape(
        &mut self,
        name: &str,
        geometry: Geometry,
        at: Affine,
        look: &Look,
        origin: Point,
    ) -> Node {
        // Gradients in page units are given in the element's coordinates, which for boxed
        // shapes start at `origin`.
        let area = geometry.outline().bounding_box() + origin.to_vec2();
        let style = self.style(look, area);
        self.node(
            name,
            Content::shape(geometry, style),
            at * Affine::translate(origin.to_vec2()),
        )
    }

    fn path_shape(&mut self, name: &str, path: &BezPath, at: Affine, look: &Look) -> Node {
        let style = self.style(look, path.bounding_box());
        let geometry = Geometry::Path {
            path: Path::from_bez(path),
        };
        self.node(name, Content::shape(geometry, style), at)
    }

    fn text(&mut self, element: Xml, at: Affine, look: &Look) -> Option<Node> {
        let mut words = String::new();
        let mut inner = None;
        let (mut x, mut y) = (None, None);
        let mut line = f64::NEG_INFINITY;
        for part in element.descendants().take(10_000) {
            if part.is_element() {
                let first = |n: &str| part.attribute(n).and_then(|v| numbers(v).first().copied());
                x = x.or_else(|| first("x"));
                if let Some(py) = first("y") {
                    y = y.or(Some(py));
                    // A span placed lower starts a new line.
                    if py > line + 0.5 && !words.is_empty() {
                        words.push('\n');
                    }
                    line = py;
                }
                if part != element && inner.is_none() {
                    inner = Some(self.look(part, look));
                }
            } else if part.is_text() {
                let t = part.text().unwrap_or("").replace(['\n', '\t', '\r'], " ");
                if !t.trim().is_empty() {
                    words.push_str(&t);
                }
            }
            if words.len() > 100_000 {
                break;
            }
        }
        let words = words.trim().to_string();
        if words.is_empty() {
            return None;
        }
        // The first span often carries the look.
        let look = inner.unwrap_or_else(|| look.clone());
        let value = |n: &str| look.values.get(n).map(String::as_str);
        let size = value("font-size")
            .and_then(|v| length(v, 16.0))
            .filter(|s| *s > 0.0)
            .unwrap_or(16.0)
            .min(2000.0);
        let font = value("font-family")
            .and_then(|f| f.split(',').next())
            .map(|f| f.trim().trim_matches(['"', '\'']).to_string())
            .filter(|f| !f.is_empty())
            .map_or_else(
                || "Helvetica Neue".into(),
                |f| match f.as_str() {
                    "sans-serif" => "Helvetica Neue".into(),
                    "serif" => "Times New Roman".into(),
                    "monospace" => "Menlo".into(),
                    _ => f,
                },
            );
        let weight = match value("font-weight") {
            Some("bold" | "bolder") => 700,
            Some("lighter") => 300,
            Some(w) => w.parse::<u16>().unwrap_or(400).clamp(100, 900),
            None => 400,
        };
        let align = match value("text-anchor") {
            Some("middle") => TextAlign::Center,
            Some("end") => TextAlign::Right,
            _ => TextAlign::Left,
        };
        let spacing = value("letter-spacing")
            .and_then(|v| length(v, size))
            .unwrap_or(0.0);
        // Centred and right-aligned text needs a box, wide enough not to wrap.
        let longest = words.lines().map(|l| l.chars().count()).max().unwrap_or(1);
        let width = (align != TextAlign::Left).then_some((longest as f64 + 2.0) * size);
        let shift = match (align, width) {
            (TextAlign::Center, Some(w)) => -w / 2.0,
            (TextAlign::Right, Some(w)) => -w,
            _ => 0.0,
        };
        let spec = TextSpec {
            text: words.clone(),
            font,
            weight,
            italic: matches!(value("font-style"), Some("italic" | "oblique")),
            underline: value("text-decoration").is_some_and(|d| d.contains("underline")),
            size,
            line_height: 1.2,
            spacing,
            align,
            width,
            along: None,
            runs: Vec::new(),
            measured: (0.0, 0.0),
            options: Default::default(),
        };
        let area = Rect::new(0.0, 0.0, size * longest as f64 * 0.6, size * 1.2);
        let style = self.style(&look, area);
        let name: String = words.chars().take(40).collect();
        // SVG places the baseline; a text box starts about this far above it.
        let top = y.unwrap_or(0.0) - size * 0.95;
        let at = at * Affine::translate((x.unwrap_or(0.0) + shift, top));
        Some(self.node(&name, Content::Text { text: spec, style }, at))
    }

    fn image(&mut self, element: Xml, at: Affine) -> Option<Node> {
        let data = href(element)
            .and_then(|h| h.strip_prefix("data:"))
            .and_then(|h| h.split_once(";base64,"))
            .and_then(|(_, data)| {
                use base64::Engine as _;
                let clean: String = data.chars().filter(|c| !c.is_ascii_whitespace()).collect();
                base64::engine::general_purpose::STANDARD.decode(clean).ok()
            });
        let Some(asset) = data.and_then(|d| decode(d).ok()) else {
            self.warn("pictures that are linked rather than inside the file");
            return None;
        };
        let (w, h) = (f64::from(asset.width), f64::from(asset.height));
        let width = self.attribute_length(element, "width", self.view.0);
        let height = self.attribute_length(element, "height", self.view.1);
        let spec = ImageSpec {
            image: self.document.add_image(asset),
            width: if width > 0.0 { width } else { w },
            height: if height > 0.0 { height } else { h },
            crop: Rect::new(0.0, 0.0, w, h),
            nine: None,
        };
        let origin = (
            self.attribute_length(element, "x", self.view.0),
            self.attribute_length(element, "y", self.view.1),
        );
        Some(self.node(
            "Picture",
            Content::Image { image: spec },
            at * Affine::translate(origin),
        ))
    }

    fn children(&mut self, element: Xml<'a, 'input>, look: &Look, depth: usize) -> Vec<Arc<Node>> {
        element
            .children()
            .filter(Xml::is_element)
            .flat_map(|c| self.element(c, look, depth, Affine::IDENTITY))
            .map(Arc::new)
            .collect()
    }

    /// The objects an element becomes: usually one; several where groups are too deep to keep.
    fn element(
        &mut self,
        element: Xml<'a, 'input>,
        parent: &Look,
        depth: usize,
        outer: Affine,
    ) -> Vec<Node> {
        if self.objects >= MOST_OBJECTS {
            self.warn("objects beyond the first 50,000");
            return Vec::new();
        }
        let tag = element.tag_name().name();
        if matches!(
            tag,
            "defs"
                | "style"
                | "title"
                | "desc"
                | "metadata"
                | "linearGradient"
                | "radialGradient"
                | "pattern"
                | "clipPath"
                | "mask"
                | "marker"
                | "symbol"
                | "filter"
                | "namedview"
                | "script"
        ) {
            if matches!(tag, "script") {
                self.warn("scripts (never run)");
            }
            return Vec::new();
        }
        let look = self.look(element, parent);
        if look.values.get("display").map(String::as_str) == Some("none") {
            return Vec::new();
        }
        let at = outer
            * element
                .attribute("transform")
                .map_or(Affine::IDENTITY, transform);
        let (vw, vh) = self.view;
        let get = |name: &str, whole: f64| {
            element
                .attribute(name)
                .and_then(|v| length(v, whole))
                .unwrap_or(0.0)
        };
        let made: Option<Node> = match tag {
            "g" | "a" | "svg" | "switch" => {
                let children = self.children(element, &look, depth + 1);
                let simple = at == Affine::IDENTITY
                    && !["opacity", "clip-path", "mix-blend-mode"]
                        .iter()
                        .any(|k| look.values.contains_key(*k));
                if children.is_empty() {
                    None
                } else if depth >= DEEPEST_GROUP && simple {
                    return children.into_iter().map(Arc::unwrap_or_clone).collect();
                } else {
                    let content = Content::Group {
                        children,
                        layer: false,
                    };
                    Some(self.node("Group", content, at))
                }
            }
            "use" => {
                let target = href(element).and_then(|h| self.referred(h));
                let offset = at * Affine::translate((get("x", vw), get("y", vh)));
                match target {
                    Some(target) if self.uses < DEEPEST_USE => {
                        self.uses += 1;
                        let nodes = if target.tag_name().name() == "symbol" {
                            self.children(target, &look, depth + 1)
                        } else {
                            self.element(target, &look, depth + 1, Affine::IDENTITY)
                                .into_iter()
                                .map(Arc::new)
                                .collect()
                        };
                        self.uses -= 1;
                        (!nodes.is_empty()).then(|| {
                            let content = Content::Group {
                                children: nodes,
                                layer: false,
                            };
                            self.node("Group", content, offset)
                        })
                    }
                    _ => {
                        self.warn("some reused parts");
                        None
                    }
                }
            }
            "rect" => {
                let (w, h) = (get("width", vw), get("height", vh));
                let rx = element
                    .attribute("rx")
                    .or_else(|| element.attribute("ry"))
                    .and_then(|v| length(v, vw))
                    .unwrap_or(0.0);
                (w > 0.0 && h > 0.0).then(|| {
                    let geometry = Geometry::Rect {
                        width: w,
                        height: h,
                        radius: rx.clamp(0.0, w.min(h) / 2.0),
                    };
                    let origin = Point::new(get("x", vw), get("y", vh));
                    self.shape("Rectangle", geometry, at, &look, origin)
                })
            }
            "circle" | "ellipse" => {
                let (rx, ry) = if tag == "circle" {
                    (get("r", vw), get("r", vw))
                } else {
                    (get("rx", vw), get("ry", vh))
                };
                (rx > 0.0 && ry > 0.0).then(|| {
                    let geometry = Geometry::Ellipse {
                        width: rx * 2.0,
                        height: ry * 2.0,
                    };
                    let origin = Point::new(get("cx", vw) - rx, get("cy", vh) - ry);
                    self.shape("Ellipse", geometry, at, &look, origin)
                })
            }
            "line" => {
                let mut path = BezPath::new();
                path.move_to((get("x1", vw), get("y1", vh)));
                path.line_to((get("x2", vw), get("y2", vh)));
                let mut node = self.path_shape("Line", &path, at, &look);
                if let Some(style) = node.style_mut() {
                    style.fill = None;
                }
                Some(node)
            }
            "polyline" | "polygon" => {
                let points = numbers(element.attribute("points").unwrap_or(""));
                let mut path = BezPath::new();
                for (i, p) in points.as_chunks::<2>().0.iter().take(100_000).enumerate() {
                    if i == 0 {
                        path.move_to((p[0], p[1]));
                    } else {
                        path.line_to((p[0], p[1]));
                    }
                }
                if tag == "polygon" && !path.elements().is_empty() {
                    path.close_path();
                }
                (path.elements().len() > 1).then(|| self.path_shape("Path", &path, at, &look))
            }
            "path" => {
                let data = element.attribute("d").unwrap_or("");
                match values::path(data) {
                    Some(path) => Some(self.path_shape("Path", &path, at, &look)),
                    None => {
                        self.warn("some paths that could not be read");
                        None
                    }
                }
            }
            "text" => self.text(element, at, &look),
            "image" => self.image(element, at),
            "foreignObject" => {
                self.warn("embedded web content");
                None
            }
            _ => None,
        };
        let Some(mut node) = made else {
            return Vec::new();
        };
        if look.values.get("fill-rule").map(String::as_str) == Some("evenodd")
            && node.outline().is_some()
        {
            self.warn("even-odd filling (holes may show filled)");
        }
        if let Some(name) = element
            .attribute(("http://www.inkscape.org/namespaces/inkscape", "label"))
            .or_else(|| element.attribute("id"))
        {
            node.name = name.chars().take(80).collect();
        }
        if let Some(opacity) = look.values.get("opacity").and_then(|v| length(v, 1.0)) {
            node.opacity = opacity.clamp(0.0, 1.0);
        }
        if look.values.get("visibility").map(String::as_str) == Some("hidden") {
            node.visible = false;
        }
        if let Some(mode) = look.values.get("mix-blend-mode") {
            node.blend = blend(mode);
        }
        if look.values.contains_key("filter") {
            self.warn("filters");
        }
        if look.values.contains_key("mask") {
            self.warn("masks");
        }
        if let Some(clip) = look.values.get("clip-path").cloned() {
            node = self.clipped(node, &clip);
        }
        vec![node]
    }

    /// The node inside a group that a clip path cuts.
    fn clipped(&mut self, node: Node, value: &str) -> Node {
        let shape = self
            .referred(value)
            .filter(|c| c.tag_name().name() == "clipPath")
            .filter(|c| c.attribute("clipPathUnits") != Some("objectBoundingBox"))
            .and_then(|c| {
                let outline = c.children().find(Xml::is_element)?;
                let nodes = self.element(outline, &Look::default(), DEEPEST_GROUP, node.transform);
                nodes.into_iter().next().filter(|n| n.outline().is_some())
            });
        let Some(mut shape) = shape else {
            self.warn("some clip paths");
            return node;
        };
        shape.name = "Clip".into();
        if let Some(style) = shape.style_mut() {
            style.stroke = None;
        }
        let name = node.name.clone();
        let content = Content::Group {
            children: vec![Arc::new(node), Arc::new(shape)],
            layer: false,
        };
        let mut group = self.node(&name, content, Affine::IDENTITY);
        group.clip = true;
        group
    }
}

fn href<'a>(element: Xml<'a, '_>) -> Option<&'a str> {
    element
        .attribute("href")
        .or_else(|| element.attribute(("http://www.w3.org/1999/xlink", "href")))
}

fn faded(color: Color, opacity: f64) -> Color {
    let Color([r, g, b, a]) = color;
    Color([
        r,
        g,
        b,
        (f64::from(a) * opacity.clamp(0.0, 1.0)).round() as u8,
    ])
}

fn blend(name: &str) -> Blend {
    match name {
        "multiply" => Blend::Multiply,
        "screen" => Blend::Screen,
        "overlay" => Blend::Overlay,
        "darken" => Blend::Darken,
        "lighten" => Blend::Lighten,
        "color-dodge" => Blend::ColorDodge,
        "color-burn" => Blend::ColorBurn,
        "hard-light" => Blend::HardLight,
        "soft-light" => Blend::SoftLight,
        "difference" => Blend::Difference,
        "exclusion" => Blend::Exclusion,
        "hue" => Blend::Hue,
        "saturation" => Blend::Saturation,
        "color" => Blend::Color,
        "luminosity" => Blend::Luminosity,
        _ => Blend::Normal,
    }
}

/// The document an SVG file describes, and what could not be carried over.
pub fn import_svg(bytes: &[u8]) -> Result<(Document, Vec<String>), Error> {
    if bytes.len() > MOST_BYTES {
        return Err(Error("The SVG file is too large.".into()));
    }
    let text =
        std::str::from_utf8(bytes).map_err(|_| Error("The SVG file is not UTF-8 text.".into()))?;
    if nesting(text) > DEEPEST_XML {
        return Err(Error("The SVG file is nested too deeply.".into()));
    }
    let options = roxmltree::ParsingOptions {
        // Files from Illustrator carry a DTD. Entities are limited by the parser.
        allow_dtd: true,
        nodes_limit: 1_000_000,
        ..Default::default()
    };
    let xml = roxmltree::Document::parse_with_options(text, options)
        .map_err(|e| Error(format!("The SVG file could not be read: {e}")))?;
    let root = xml.root_element();
    if root.tag_name().name() != "svg" {
        return Err(Error("This is not an SVG file.".into()));
    }
    let view_box = root
        .attribute("viewBox")
        .map(numbers)
        .filter(|v| v.len() == 4 && v[2] > 0.0 && v[3] > 0.0);
    let (bw, bh) = view_box.as_ref().map_or((300.0, 150.0), |v| (v[2], v[3]));
    let side = |name: &str, or: f64| {
        root.attribute(name)
            .and_then(|v| length(v, or))
            .filter(|v| *v > 0.0)
            .unwrap_or(or)
    };
    let (width, height) = (side("width", bw), side("height", bh));
    let mut import = Import {
        document: Document::new(width.round(), height.round()),
        ids: HashMap::new(),
        rules: Vec::new(),
        warnings: BTreeSet::new(),
        view: (bw, bh),
        objects: 0,
        uses: 0,
    };
    import.document.background = Color::CLEAR;
    for element in xml.descendants().filter(Xml::is_element) {
        if let Some(id) = element.attribute("id") {
            import.ids.entry(id).or_insert(element);
        }
        if element.tag_name().name() == "style" {
            let text: String = element.children().filter_map(|c| c.text()).collect();
            style_sheet(&text, &mut import.rules);
        }
    }
    import.rules.truncate(2000);
    // The view box is fitted into the canvas, keeping its shape.
    let fit = view_box.map_or(Affine::IDENTITY, |v| {
        let k = (width / v[2]).min(height / v[3]);
        Affine::translate(((width - v[2] * k) / 2.0, (height - v[3] * k) / 2.0))
            * Affine::scale(k)
            * Affine::translate((-v[0], -v[1]))
    });
    let look = import.look(root, &Look::default());
    let mut nodes = import.children(root, &look, 1);
    for node in &mut nodes {
        let node = Arc::make_mut(node);
        node.transform = fit * node.transform;
    }
    let layer = import.document.layers[0].id;
    if let Some(list) = import.document.children_mut(Some(layer)) {
        *list = nodes;
    }
    import.document.repair();
    Ok((import.document, import.warnings.into_iter().collect()))
}
