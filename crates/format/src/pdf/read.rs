//! A PDF, or an Illustrator file saved as one, as editable objects: pages, layers, paths, text,
//! gradients, clipping and pictures.

use super::parse::{Dict, File, Lexer, Obj};
use crate::{Error, decode};
use flare_model::kurbo::{Affine, BezPath, Point, Rect, Shape as _, Vec2};
use flare_model::{
    Blend, Cap, Color, Content, Document, Geometry, GradientStop, ImageSpec, Join, Node, Paint,
    Path, Raster, Stroke, Style, TextAlign, TextSpec,
};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

const MOST_PAGES: usize = 200;
const MOST_OBJECTS: usize = 50_000;
const MOST_OPERATORS: usize = 3_000_000;
/// Forms inside forms are followed this far.
const DEEPEST_FORM: usize = 12;
/// Clipping groups and layers are kept this deep.
const DEEPEST_GROUP: usize = 18;

#[derive(Clone)]
enum Ink {
    Color(Color),
    Gradient(Gradient),
}

/// A shading in the coordinates it was given in.
#[derive(Clone)]
struct Gradient {
    radial: bool,
    from: Point,
    to: Point,
    stops: Vec<GradientStop>,
    /// From the shading's coordinates into the page's.
    place: Affine,
}

#[derive(Clone)]
struct State {
    ctm: Affine,
    fill: Ink,
    stroke: Ink,
    fill_alpha: f64,
    stroke_alpha: f64,
    blend: Blend,
    width: f64,
    cap: Cap,
    join: Join,
    dash: Option<[f64; 2]>,
    font: String,
    size: f64,
    leading: f64,
    char_space: f64,
    word_space: f64,
    stretch: f64,
    rise: f64,
    invisible: bool,
    /// How many clipping groups are open.
    clips: usize,
}

/// A group being filled.
struct Open {
    name: String,
    children: Vec<Arc<Node>>,
    /// The clipping shape, or `None` for a layer.
    clip: Option<BezPath>,
}

#[derive(Clone)]
struct Font {
    two_bytes: bool,
    to_unicode: HashMap<u32, String>,
    widths: HashMap<u32, f64>,
    default_width: f64,
    family: String,
    weight: u16,
    italic: bool,
}

/// Text waiting to be joined with what follows it.
struct Line {
    words: String,
    place: Affine,
    size: f64,
    font: (String, u16, bool),
    color: Color,
    /// Where the next letters would start, along the baseline, in text units of `place`.
    end: f64,
    /// Baselines below the first, and their distance.
    lines: f64,
    leading: f64,
}

struct Page<'a> {
    file: &'a File,
    document: &'a mut Document,
    warnings: &'a mut BTreeSet<&'static str>,
    groups: Vec<Open>,
    objects: &'a mut usize,
    operators: &'a mut usize,
    fonts: HashMap<String, Font>,
    pending: Option<Line>,
    /// From PDF page coordinates, which grow upward, into the canvas.
    flip: Affine,
}

fn family_of(base: &str) -> (String, u16, bool) {
    // Subsets are prefixed "ABCDEF+".
    let base = base.split_once('+').map_or(base, |(_, rest)| rest);
    let (stem, face) = base.split_once(['-', ',']).unwrap_or((base, ""));
    let stem = stem.trim_end_matches("MT").trim_end_matches("PS");
    let mut family = String::new();
    let mut lower = false;
    for c in stem.chars() {
        if lower && c.is_uppercase() {
            family.push(' ');
        }
        lower = c.is_lowercase();
        family.push(c);
    }
    let face = face.to_ascii_lowercase();
    let weight = if face.contains("semibold") {
        600
    } else if face.contains("bold") || base.contains("Bold") {
        700
    } else if face.contains("light") {
        300
    } else {
        400
    };
    let italic = face.contains("italic") || face.contains("oblique");
    (family, weight, italic)
}

/// The character map that turns codes back into text.
fn unicode_map(data: &[u8]) -> HashMap<u32, String> {
    let mut map = HashMap::new();
    let mut lexer = Lexer::new(data);
    let code = |t: &[u8]| t.iter().take(4).fold(0u32, |v, &b| (v << 8) | u32::from(b));
    let text = |t: &[u8]| -> String {
        char::decode_utf16(t.as_chunks::<2>().0.iter().map(|p| u16::from_be_bytes(*p)))
            .map(|c| c.unwrap_or('\u{fffd}'))
            .collect()
    };
    let mut mode = 0;
    let mut held: Vec<Obj> = Vec::new();
    while let Some(obj) = lexer.next() {
        match &obj {
            Obj::Word(w) if w == b"beginbfchar" => (mode, held) = (1, Vec::new()),
            Obj::Word(w) if w == b"beginbfrange" => (mode, held) = (2, Vec::new()),
            Obj::Word(w) if w == b"endbfchar" || w == b"endbfrange" => mode = 0,
            _ if mode > 0 => held.push(obj),
            _ => {}
        }
        if mode == 1 && held.len() == 2 {
            if let (Obj::Text(a), Obj::Text(b)) = (&held[0], &held[1]) {
                map.insert(code(a), text(b));
            }
            held.clear();
        }
        if mode == 2 && held.len() == 3 {
            if let (Obj::Text(a), Obj::Text(b)) = (&held[0], &held[1]) {
                let (from, to) = (code(a), code(b));
                for (i, c) in (from..=to.min(from.saturating_add(1024))).enumerate() {
                    let value = match &held[2] {
                        Obj::Text(start) => {
                            let mut units = text(start).encode_utf16().collect::<Vec<_>>();
                            if let Some(last) = units.last_mut() {
                                *last = last.wrapping_add(i as u16);
                            }
                            Some(String::from_utf16_lossy(&units))
                        }
                        Obj::Array(a) => match a.get(i) {
                            Some(Obj::Text(t)) => Some(text(t)),
                            _ => None,
                        },
                        _ => None,
                    };
                    if let Some(value) = value {
                        map.insert(c, value);
                    }
                }
            }
            held.clear();
        }
        if map.len() > 70_000 {
            break;
        }
    }
    map
}

fn font(file: &File, dict: &Dict) -> Font {
    let base = file.name(dict.get("BaseFont")).unwrap_or("Helvetica");
    let (family, weight, italic) = family_of(base);
    let two_bytes = file.name(dict.get("Subtype")) == Some("Type0");
    let to_unicode = match dict.get("ToUnicode").map(|o| file.resolve(o)) {
        Some(Obj::Stream(d, body)) => file
            .decode(d, body)
            .map(|d| unicode_map(&d))
            .unwrap_or_default(),
        _ => HashMap::new(),
    };
    let mut widths = HashMap::new();
    let mut default_width = 500.0;
    if two_bytes {
        let descendant = file
            .array(dict.get("DescendantFonts"))
            .and_then(|a| file.dict(a.first()));
        if let Some(d) = descendant {
            default_width = file.number(d.get("DW")).unwrap_or(1000.0);
            let list = file.array(d.get("W")).unwrap_or(&[]);
            let mut i = 0;
            while i + 1 < list.len() && widths.len() < 70_000 {
                let from = file.number(list.get(i)).unwrap_or(0.0).max(0.0) as u32;
                if let Some(each) = file.array(list.get(i + 1)) {
                    for (k, w) in each.iter().enumerate() {
                        if let Some(w) = file.number(Some(w)) {
                            widths.insert(from.saturating_add(k as u32), w);
                        }
                    }
                    i += 2;
                } else {
                    let to = file.number(list.get(i + 1)).unwrap_or(0.0).max(0.0) as u32;
                    let w = file.number(list.get(i + 2)).unwrap_or(default_width);
                    for c in from..=to.min(from.saturating_add(4096)) {
                        widths.insert(c, w);
                    }
                    i += 3;
                }
            }
        }
    } else {
        let first = file.number(dict.get("FirstChar")).unwrap_or(0.0).max(0.0) as u32;
        for (k, w) in file
            .array(dict.get("Widths"))
            .unwrap_or(&[])
            .iter()
            .take(512)
            .enumerate()
        {
            if let Some(w) = file.number(Some(w)) {
                widths.insert(first.saturating_add(k as u32), w);
            }
        }
    }
    Font {
        two_bytes,
        to_unicode,
        widths,
        default_width,
        family,
        weight,
        italic,
    }
}

/// A function of one number, as shadings use for colors.
fn evaluate(file: &File, function: &Obj, t: f64, depth: usize) -> Vec<f64> {
    if depth > 4 {
        return Vec::new();
    }
    match file.resolve(function) {
        // Several functions, one number each.
        Obj::Array(list) => list
            .iter()
            .take(8)
            .filter_map(|f| evaluate(file, f, t, depth + 1).first().copied())
            .collect(),
        Obj::Dict(d) | Obj::Stream(d, _) => {
            let kind = file.number(d.get("FunctionType")).unwrap_or(-1.0) as i32;
            match kind {
                2 => {
                    let a = file.numbers(d.get("C0"));
                    let b = file.numbers(d.get("C1"));
                    let n = file.number(d.get("N")).unwrap_or(1.0);
                    let k = t.clamp(0.0, 1.0).powf(n);
                    let a = if a.is_empty() { vec![0.0] } else { a };
                    let b = if b.is_empty() { vec![1.0] } else { b };
                    a.iter().zip(&b).map(|(a, b)| a + (b - a) * k).collect()
                }
                3 => {
                    let parts = file.array(d.get("Functions")).unwrap_or(&[]);
                    let bounds = file.numbers(d.get("Bounds"));
                    let encode = file.numbers(d.get("Encode"));
                    let domain = file.numbers(d.get("Domain"));
                    let i = bounds.iter().take_while(|&&b| t >= b).count();
                    let low = if i == 0 {
                        domain.first().copied().unwrap_or(0.0)
                    } else {
                        bounds[i - 1]
                    };
                    let high = bounds
                        .get(i)
                        .copied()
                        .unwrap_or_else(|| domain.get(1).copied().unwrap_or(1.0));
                    let e0 = encode.get(i * 2).copied().unwrap_or(0.0);
                    let e1 = encode.get(i * 2 + 1).copied().unwrap_or(1.0);
                    let inner = e0 + (t - low) / (high - low).max(1e-9) * (e1 - e0);
                    parts
                        .get(i)
                        .map_or_else(Vec::new, |f| evaluate(file, f, inner, depth + 1))
                }
                _ => Vec::new(),
            }
        }
        _ => Vec::new(),
    }
}

/// A color from its components: gray, RGB or CMYK by how many there are.
fn color_of(parts: &[f64]) -> Option<Color> {
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Some(match parts {
        [g] => Color([byte(*g), byte(*g), byte(*g), 255]),
        [r, g, b] => Color([byte(*r), byte(*g), byte(*b), 255]),
        [c, m, y, k] => Color([
            byte((1.0 - c) * (1.0 - k)),
            byte((1.0 - m) * (1.0 - k)),
            byte((1.0 - y) * (1.0 - k)),
            255,
        ]),
        _ => return None,
    })
}

fn matrix(v: &[f64]) -> Affine {
    match v {
        [a, b, c, d, e, f] => Affine::new([*a, *b, *c, *d, *e, *f]),
        _ => Affine::IDENTITY,
    }
}

fn usable(t: Affine) -> bool {
    t.as_coeffs().iter().all(|v| v.is_finite() && v.abs() < 1e9) && t.determinant().abs() > 1e-12
}

impl<'a> Page<'a> {
    fn warn(&mut self, what: &'static str) {
        self.warnings.insert(what);
    }

    fn add(&mut self, node: Node) {
        if *self.objects >= MOST_OBJECTS {
            self.warn("objects beyond the first 50,000");
            return;
        }
        *self.objects += 1;
        if let Some(open) = self.groups.last_mut() {
            open.children.push(Arc::new(node));
        }
    }

    fn open_group(&mut self, name: String, clip: Option<BezPath>) -> bool {
        self.flush_text();
        if self.groups.len() >= DEEPEST_GROUP {
            return false;
        }
        self.groups.push(Open {
            name,
            children: Vec::new(),
            clip,
        });
        true
    }

    fn close_group(&mut self) {
        self.flush_text();
        if self.groups.len() < 2 {
            return;
        }
        let Some(mut open) = self.groups.pop() else {
            return;
        };
        if open.children.is_empty() {
            return;
        }
        let clip = open.clip.take();
        let clips = clip.is_some();
        if let Some(path) = clip {
            let geometry = Geometry::Path {
                path: Path::from_bez(&path),
            };
            let style = Style {
                fill: Some(Paint::solid(Color::WHITE)),
                stroke: None,
            };
            let mask = self
                .document
                .new_node("Clip", Content::shape(geometry, style));
            open.children.push(Arc::new(mask));
        }
        let mut node = self.document.new_node(
            &open.name,
            Content::Group {
                children: open.children,
                layer: false,
            },
        );
        node.clip = clips;
        if let Some(parent) = self.groups.last_mut() {
            parent.children.push(Arc::new(node));
        }
    }

    /// A gradient paint for an outline whose box in its own coordinates is `area`.
    fn paint(&self, ink: &Ink, alpha: f64, to_local: Affine, area: Rect) -> Paint {
        let faded = |c: Color| {
            let [r, g, b, a] = c.0;
            Color([
                r,
                g,
                b,
                (f64::from(a) * alpha.clamp(0.0, 1.0)).round() as u8,
            ])
        };
        match ink {
            Ink::Color(c) => Paint::solid(faded(*c)),
            Ink::Gradient(g) => {
                let into = to_local * g.place;
                let fraction = |p: Point| {
                    let p = into * p;
                    Point::new(
                        (p.x - area.x0) / area.width().max(1e-6),
                        (p.y - area.y0) / area.height().max(1e-6),
                    )
                };
                let (from, to) = (fraction(g.from), fraction(g.to));
                let stops = g
                    .stops
                    .iter()
                    .map(|s| GradientStop {
                        offset: s.offset,
                        color: faded(s.color),
                    })
                    .collect();
                if g.radial {
                    Paint::Radial { from, to, stops }
                } else {
                    Paint::Linear { from, to, stops }
                }
            }
        }
    }

    fn paint_path(&mut self, state: &State, path: &BezPath, fill: bool, stroke: bool) {
        self.flush_text();
        if path.elements().is_empty() || !path.is_finite() {
            return;
        }
        let place = self.flip * state.ctm;
        if !usable(place) {
            return;
        }
        // An upright rectangle stays a rectangle.
        let bounds = path.bounding_box();
        let rectangle = path.elements().len() == 5
            && path.segments().count() == 4
            && path.segments().all(|s| {
                matches!(s, flare_model::kurbo::PathSeg::Line(l)
                    if l.p0.x == l.p1.x || l.p0.y == l.p1.y)
            })
            && bounds.width() > 0.0
            && bounds.height() > 0.0;
        let (name, geometry, node_place, area) = if rectangle {
            // Keep it the right way up where the flip allows.
            let [a, b, c, d, ..] = place.as_coeffs();
            let upright = b == 0.0 && c == 0.0;
            let geometry = Geometry::Rect {
                width: bounds.width(),
                height: bounds.height(),
                radius: 0.0,
            };
            let node_place = if upright {
                let placed = place.transform_rect_bbox(bounds);
                (
                    Geometry::Rect {
                        width: placed.width(),
                        height: placed.height(),
                        radius: 0.0,
                    },
                    Affine::translate(placed.origin().to_vec2()),
                    Rect::new(0.0, 0.0, placed.width(), placed.height()),
                    a.abs().max(d.abs()),
                )
            } else {
                (
                    geometry,
                    place * Affine::translate(bounds.origin().to_vec2()),
                    Rect::new(0.0, 0.0, bounds.width(), bounds.height()),
                    1.0,
                )
            };
            ("Rectangle", node_place.0, node_place.1, node_place.2)
        } else {
            let geometry = Geometry::Path {
                path: Path::from_bez(path),
            };
            ("Path", geometry, place, bounds)
        };
        // From page coordinates into the node's own.
        let to_local = node_place.inverse() * self.flip;
        // A rectangle drawn upright has its size in canvas units already.
        let line_scale = if rectangle && node_place.as_coeffs()[0] == 1.0 {
            place.determinant().abs().sqrt()
        } else {
            1.0
        };
        let fill_paint = fill.then(|| self.paint(&state.fill, state.fill_alpha, to_local, area));
        let stroke_paint = stroke.then(|| {
            let paint = self.paint(&state.stroke, state.stroke_alpha, to_local, area);
            let mut line = Stroke::new(paint, (state.width * line_scale).max(0.25));
            line.cap = state.cap;
            line.join = state.join;
            line.dash = state.dash.map(|[a, b]| [a * line_scale, b * line_scale]);
            line
        });
        let style = Style {
            fill: fill_paint,
            stroke: stroke_paint,
        };
        let mut node = self
            .document
            .new_node(name, Content::shape(geometry, style));
        node.transform = node_place;
        node.blend = state.blend;
        self.add(node);
    }

    fn flush_text(&mut self) {
        let Some(line) = self.pending.take() else {
            return;
        };
        if line.words.trim().is_empty() {
            return;
        }
        let (font, weight, italic) = line.font;
        let spec = TextSpec {
            text: line.words.trim_end().to_string(),
            font,
            weight,
            italic,
            size: line.size,
            line_height: if line.leading > 0.0 {
                (line.leading / line.size).clamp(0.5, 5.0)
            } else {
                1.2
            },
            spacing: 0.0,
            align: TextAlign::Left,
            underline: false,
            width: None,
            along: None,
            runs: Vec::new(),
            measured: (0.0, 0.0),
            options: Default::default(),
        };
        let name: String = spec
            .text
            .lines()
            .next()
            .unwrap_or("Text")
            .chars()
            .take(30)
            .collect();
        let style = Style {
            fill: Some(Paint::solid(line.color)),
            stroke: None,
        };
        let mut node = self
            .document
            .new_node(&name, Content::Text { text: spec, style });
        // A box of text starts a little under one size above the first baseline.
        node.transform = line.place * Affine::translate((0.0, -line.size * 0.95));
        self.add(node);
    }

    /// Shows one string and moves the text matrix past it.
    fn show(&mut self, state: &State, matrix: &mut Affine, bytes: &[u8]) {
        let Some(font) = self.fonts.get(&state.font) else {
            return;
        };
        let step = if font.two_bytes { 2 } else { 1 };
        let mut words = String::new();
        let mut advance = 0.0;
        for code in bytes.chunks(step).take(100_000) {
            let value = code.iter().fold(0u32, |v, &b| (v << 8) | u32::from(b));
            match font.to_unicode.get(&value) {
                Some(t) => words.push_str(t),
                None if !font.two_bytes => words.push(char::from(value as u8)),
                None => words.push('\u{fffd}'),
            }
            let width = font
                .widths
                .get(&value)
                .copied()
                .unwrap_or(font.default_width);
            let mut x = width / 1000.0 * state.size + state.char_space;
            if value == 32 && !font.two_bytes {
                x += state.word_space;
            }
            advance += x * state.stretch;
        }
        let (family, weight, italic) = (font.family.clone(), font.weight, font.italic);
        let at =
            self.flip * state.ctm * *matrix * Affine::translate((0.0, state.rise)) * Affine::FLIP_Y;
        *matrix *= Affine::translate((advance, 0.0));
        if state.invisible || !usable(at) {
            return;
        }
        let scale = at.determinant().abs().sqrt();
        let size = (state.size.abs() * scale).clamp(0.1, 2000.0);
        let place = at * Affine::scale(1.0 / scale);
        let color = match &state.fill {
            Ink::Color(c) => *c,
            Ink::Gradient(g) => g.stops.first().map_or(Color::BLACK, |s| s.color),
        };
        let color = Color([
            color.0[0],
            color.0[1],
            color.0[2],
            (f64::from(color.0[3]) * state.fill_alpha.clamp(0.0, 1.0)).round() as u8,
        ]);
        let font = (family, weight, italic);
        if let Some(line) = &mut self.pending {
            let same = line.font == font && line.color == color && (line.size - size).abs() < 0.01;
            // Where this starts, measured in the pending text's own axes.
            let here = line.place.inverse() * (place * Point::ORIGIN);
            let turned = (line.place.inverse() * place).as_coeffs();
            let aligned = (turned[0] - 1.0).abs() < 1e-3 && turned[1].abs() < 1e-3;
            if same && aligned && line.words.len() < 20_000 {
                let below = here.y - line.lines;
                if below.abs() < size * 0.2 && (here.x - line.end).abs() < size * 1.0 {
                    if here.x - line.end > size * 0.17 && !line.words.ends_with(' ') {
                        line.words.push(' ');
                    }
                    line.words.push_str(&words);
                    line.end = here.x + advance * scale;
                    return;
                }
                let steady = line.leading == 0.0 || (below - line.leading).abs() < size * 0.15;
                if here.x.abs() < size * 0.3 && below > size * 0.8 && below < size * 2.0 && steady {
                    line.words.push('\n');
                    line.words.push_str(&words);
                    line.leading = below;
                    line.lines = here.y;
                    line.end = here.x + advance * scale;
                    return;
                }
            }
        }
        self.flush_text();
        self.pending = Some(Line {
            words,
            place,
            size,
            font,
            color,
            end: advance * scale,
            lines: 0.0,
            leading: 0.0,
        });
    }

    fn shading(&mut self, dict: &Dict, place: Affine) -> Option<Gradient> {
        let file = self.file;
        let kind = file.number(dict.get("ShadingType"))? as i32;
        let c = file.numbers(dict.get("Coords"));
        let (radial, from, to) = match (kind, c.as_slice()) {
            (2, [x0, y0, x1, y1]) => (false, Point::new(*x0, *y0), Point::new(*x1, *y1)),
            (3, [_, _, _, x1, y1, r1]) => (true, Point::new(*x1, *y1), Point::new(x1 + r1, *y1)),
            _ => {
                self.warn("some kinds of shading");
                return None;
            }
        };
        let function = dict.get("Function")?;
        let domain = file.numbers(dict.get("Domain"));
        let (low, high) = (
            domain.first().copied().unwrap_or(0.0),
            domain.get(1).copied().unwrap_or(1.0),
        );
        // The joins of a stitched function are kept; between them a few samples do.
        let mut offsets = vec![0.0, 0.25, 0.5, 0.75, 1.0];
        if let Some(d) = file.dict(Some(function)) {
            let joins = file.numbers(d.get("Bounds"));
            if !joins.is_empty() {
                offsets = vec![0.0, 1.0];
                offsets.extend(
                    joins
                        .iter()
                        .take(32)
                        .map(|b| ((b - low) / (high - low).max(1e-9)).clamp(0.0, 1.0)),
                );
                offsets.sort_by(f64::total_cmp);
                offsets.dedup();
            }
        }
        let stops: Vec<GradientStop> = offsets
            .into_iter()
            .filter_map(|offset| {
                let t = low + (high - low) * offset;
                let color = color_of(&evaluate(file, function, t, 0))?;
                Some(GradientStop { offset, color })
            })
            .collect();
        (stops.len() > 1).then_some(Gradient {
            radial,
            from,
            to,
            stops,
            place,
        })
    }

    fn image(&mut self, state: &State, dict: &Dict, body: &[u8]) {
        self.flush_text();
        let file = self.file;
        let number = |k: &str| file.number(dict.get(k)).unwrap_or(0.0);
        let (width, height) = (number("Width") as u32, number("Height") as u32);
        if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 1 << 25 {
            self.warn("pictures that are empty or too large");
            return;
        }
        // Pictures are drawn into the unit square, first row at the top.
        let place = self.flip
            * state.ctm
            * Affine::translate((0.0, 1.0))
            * Affine::scale_non_uniform(1.0 / f64::from(width), -1.0 / f64::from(height));
        if !usable(place) {
            return;
        }
        let alpha = dict.get("SMask").and_then(|m| match file.resolve(m) {
            Obj::Stream(d, body) => {
                let w = file.number(d.get("Width"))? as u32;
                let h = file.number(d.get("Height"))? as u32;
                let data = file.decode(d, body)?;
                ((w, h) == (width, height) && data.len() >= (w as usize * h as usize))
                    .then_some(data)
            }
            _ => None,
        });
        let filters = match file.resolve(dict.get("Filter").unwrap_or(&Obj::Null)) {
            Obj::Name(n) => vec![n.clone()],
            Obj::Array(a) => a
                .iter()
                .filter_map(|f| file.name(Some(f)).map(String::from))
                .collect(),
            _ => Vec::new(),
        };
        let Some(data) = file.decode(dict, body) else {
            self.warn("pictures in formats Flare does not read");
            return;
        };
        let count = width as usize * height as usize;
        if filters.iter().any(|f| f == "DCTDecode" || f == "DCT") && alpha.is_none() {
            let Ok(asset) = decode(data) else {
                self.warn("pictures in formats Flare does not read");
                return;
            };
            let (w, h) = (f64::from(asset.width), f64::from(asset.height));
            let spec = ImageSpec {
                image: self.document.add_image(asset),
                width: w,
                height: h,
                crop: Rect::new(0.0, 0.0, w, h),
                nine: None,
            };
            let mut node = self
                .document
                .new_node("Picture", Content::Image { image: spec });
            node.transform =
                place * Affine::scale_non_uniform(f64::from(width) / w, f64::from(height) / h);
            node.blend = state.blend;
            node.opacity = state.fill_alpha.clamp(0.0, 1.0);
            self.add(node);
            return;
        }
        let jpeg = filters.iter().any(|f| f == "DCTDecode" || f == "DCT");
        let data = if jpeg {
            match decode(data) {
                Ok(a) => a.rgba.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect(),
                Err(_) => return,
            }
        } else {
            data
        };
        let stencil = dict.get("ImageMask") == Some(&Obj::Bool(true));
        let bits = if stencil {
            1
        } else {
            number("BitsPerComponent") as usize
        };
        let channels = if stencil {
            1
        } else {
            data.len() * 8 / (count * bits.max(1))
        };
        let ink = match &state.fill {
            Ink::Color(c) => c.0,
            Ink::Gradient(_) => [0, 0, 0, 255],
        };
        let mut rgba = Vec::with_capacity(count * 4);
        match (bits, channels) {
            (1, _) => {
                let row = (width as usize).div_ceil(8);
                for y in 0..height as usize {
                    for x in 0..width as usize {
                        let byte = data.get(y * row + x / 8).copied().unwrap_or(0);
                        let on = byte & (0x80 >> (x % 8)) != 0;
                        if stencil {
                            // Zero bits are painted.
                            rgba.extend([ink[0], ink[1], ink[2], if on { 0 } else { 255 }]);
                        } else {
                            let v = if on { 255 } else { 0 };
                            rgba.extend([v, v, v, 255]);
                        }
                    }
                }
            }
            (8, 1 | 3 | 4) => {
                for i in 0..count {
                    let p: Vec<f64> = (0..channels)
                        .map(|c| {
                            f64::from(data.get(i * channels + c).copied().unwrap_or(0)) / 255.0
                        })
                        .collect();
                    let c = color_of(&p).unwrap_or(Color::BLACK).0;
                    let a = alpha
                        .as_ref()
                        .and_then(|a| a.get(i))
                        .copied()
                        .unwrap_or(255);
                    rgba.extend([c[0], c[1], c[2], a]);
                }
            }
            _ => {
                self.warn("pictures in formats Flare does not read");
                return;
            }
        }
        let content = Content::Bitmap {
            width,
            height,
            pixels: Raster::from_rgba(width, height, &rgba),
        };
        let mut node = self.document.new_node("Picture", content);
        node.transform = place;
        node.blend = state.blend;
        node.opacity = state.fill_alpha.clamp(0.0, 1.0);
        self.add(node);
    }

    fn resource<'r>(&self, resources: &'r Dict, kind: &str, name: &str) -> Option<&'r Obj>
    where
        'a: 'r,
    {
        self.file.dict(resources.get(kind))?.get(name)
    }

    /// Runs one content stream.
    fn run(&mut self, data: &[u8], resources: &Dict, initial: State, depth: usize) {
        let file = self.file;
        let mut lexer = Lexer::new(data);
        let mut state = initial;
        let mut saved: Vec<State> = Vec::new();
        let mut args: Vec<Obj> = Vec::new();
        let mut path = BezPath::new();
        let (mut current, mut start) = (Point::ORIGIN, Point::ORIGIN);
        let mut clip_next = false;
        let (mut text_matrix, mut line_matrix) = (Affine::IDENTITY, Affine::IDENTITY);
        // What each marked section opened.
        let mut marked: Vec<bool> = Vec::new();
        let clips_before = state.clips;
        while let Some(obj) = lexer.next() {
            let Obj::Word(op) = obj else {
                if args.len() < 64 {
                    args.push(obj);
                }
                continue;
            };
            *self.operators += 1;
            if *self.operators > MOST_OPERATORS {
                self.warn("the end of a very long page");
                break;
            }
            let n: Vec<f64> = args
                .iter()
                .filter_map(|a| match a {
                    Obj::Num(v) => Some(*v),
                    _ => None,
                })
                .collect();
            let named = args.iter().find_map(|a| match a {
                Obj::Name(n) => Some(n.as_str()),
                _ => None,
            });
            let last_text = args.iter().rev().find_map(|a| match a {
                Obj::Text(t) => Some(t.as_slice()),
                _ => None,
            });
            match op.as_slice() {
                b"q" => {
                    if saved.len() < 256 {
                        saved.push(state.clone());
                    }
                }
                b"Q" => {
                    if let Some(old) = saved.pop() {
                        while state.clips > old.clips {
                            self.close_group();
                            state.clips -= 1;
                        }
                        state = old;
                    }
                }
                b"cm" => state.ctm *= matrix(&n),
                b"w" => state.width = n.first().copied().unwrap_or(1.0).abs(),
                b"J" => {
                    state.cap = match n.first().copied().unwrap_or(0.0) as i32 {
                        1 => Cap::Round,
                        2 => Cap::Square,
                        _ => Cap::Butt,
                    };
                }
                b"j" => {
                    state.join = match n.first().copied().unwrap_or(0.0) as i32 {
                        1 => Join::Round,
                        2 => Join::Bevel,
                        _ => Join::Miter,
                    };
                }
                b"d" => {
                    let dash = args
                        .first()
                        .map(|a| file.numbers(Some(a)))
                        .unwrap_or_default();
                    state.dash = match dash.as_slice() {
                        [a] if *a > 0.0 => Some([*a, *a]),
                        [a, b, ..] if *b > 0.0 => Some([*a, *b]),
                        _ => None,
                    };
                }
                b"gs" => {
                    let settings = named
                        .and_then(|name| self.resource(resources, "ExtGState", name))
                        .and_then(|o| file.dict(Some(o)));
                    if let Some(d) = settings {
                        state.fill_alpha = file.number(d.get("ca")).unwrap_or(state.fill_alpha);
                        state.stroke_alpha = file.number(d.get("CA")).unwrap_or(state.stroke_alpha);
                        if let Some(mode) = file.name(d.get("BM")) {
                            state.blend = blend_of(mode);
                        }
                        if file.dict(d.get("SMask")).is_some() {
                            self.warn("soft masks");
                        }
                    }
                }
                b"m" => {
                    if let [x, y] = n[..] {
                        (current, start) = (Point::new(x, y), Point::new(x, y));
                        path.move_to(current);
                    }
                }
                b"l" => {
                    if let [x, y] = n[..]
                        && !path.elements().is_empty()
                    {
                        current = Point::new(x, y);
                        path.line_to(current);
                    }
                }
                b"c" | b"v" | b"y" => {
                    let points: Vec<Point> = n
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|p| Point::new(p[0], p[1]))
                        .collect();
                    let curve = match (op.as_slice(), points.as_slice()) {
                        (b"c", [a, b, c]) => Some((*a, *b, *c)),
                        (b"v", [b, c]) => Some((current, *b, *c)),
                        (b"y", [a, c]) => Some((*a, *c, *c)),
                        _ => None,
                    };
                    if let Some((a, b, c)) = curve
                        && !path.elements().is_empty()
                    {
                        path.curve_to(a, b, c);
                        current = c;
                    }
                }
                b"h" => {
                    if !path.elements().is_empty() {
                        path.close_path();
                        current = start;
                    }
                }
                b"re" => {
                    if let [x, y, w, h] = n[..] {
                        path.move_to((x, y));
                        path.line_to((x + w, y));
                        path.line_to((x + w, y + h));
                        path.line_to((x, y + h));
                        path.close_path();
                        (current, start) = (Point::new(x, y), Point::new(x, y));
                    }
                }
                b"S" | b"s" | b"f" | b"F" | b"f*" | b"B" | b"B*" | b"b" | b"b*" | b"n" => {
                    if matches!(op.as_slice(), b"s" | b"b" | b"b*") && !path.elements().is_empty() {
                        path.close_path();
                    }
                    let fill = matches!(
                        op.as_slice(),
                        b"f" | b"F" | b"f*" | b"B" | b"B*" | b"b" | b"b*"
                    );
                    let stroke = matches!(op.as_slice(), b"S" | b"s" | b"B" | b"B*" | b"b" | b"b*");
                    let page = state.ctm;
                    // A clip that covers the whole page clips nothing.
                    let clip = clip_next.then(|| (self.flip * page) * path.clone());
                    if fill || stroke {
                        self.paint_path(&state, &path, fill, stroke);
                    }
                    if let Some(clip) = clip {
                        let canvas = self.document.canvas();
                        let whole = clip.elements().len() <= 6
                            && clip
                                .bounding_box()
                                .inflate(0.5, 0.5)
                                .contains(canvas.origin())
                            && clip
                                .bounding_box()
                                .inflate(0.5, 0.5)
                                .contains(Point::new(canvas.x1, canvas.y1));
                        if !whole
                            && clip.is_finite()
                            && self.open_group("Clipped".into(), Some(clip))
                        {
                            state.clips += 1;
                        }
                    }
                    clip_next = false;
                    path = BezPath::new();
                }
                b"W" | b"W*" => clip_next = true,
                b"g" | b"rg" | b"k" => {
                    if let Some(c) = color_of(&n) {
                        state.fill = Ink::Color(c);
                    }
                }
                b"G" | b"RG" | b"K" => {
                    if let Some(c) = color_of(&n) {
                        state.stroke = Ink::Color(c);
                    }
                }
                b"sc" | b"scn" | b"SC" | b"SCN" => {
                    let fill = op[0] == b's';
                    let pattern = named
                        .and_then(|name| self.resource(resources, "Pattern", name))
                        .and_then(|o| file.dict(Some(o)));
                    let ink = if let Some(p) = pattern {
                        let place = matrix(&file.numbers(p.get("Matrix")));
                        match file.dict(p.get("Shading")) {
                            Some(s) => self.shading(s, place).map(Ink::Gradient),
                            None => {
                                self.warn("tiled patterns (shown gray)");
                                Some(Ink::Color(Color([128, 128, 128, 255])))
                            }
                        }
                    } else if named.is_some() {
                        None
                    } else {
                        color_of(&n).map(Ink::Color).or_else(|| {
                            // A spot color's tint: darker the more of it.
                            n.first()
                                .map(|t| Ink::Color(color_of(&[1.0 - t]).unwrap_or(Color::BLACK)))
                        })
                    };
                    if let Some(ink) = ink {
                        if fill {
                            state.fill = ink;
                        } else {
                            state.stroke = ink;
                        }
                    }
                }
                b"cs" => state.fill = Ink::Color(Color::BLACK),
                b"CS" => state.stroke = Ink::Color(Color::BLACK),
                b"sh" => {
                    let found = named
                        .and_then(|name| self.resource(resources, "Shading", name))
                        .and_then(|o| file.dict(Some(o)));
                    // It fills whatever is clipped, so it takes the clip's shape.
                    let area = self
                        .groups
                        .last()
                        .and_then(|g| g.clip.clone())
                        .unwrap_or_else(|| self.document.canvas().to_path(0.1));
                    let ctm = state.ctm;
                    if let Some(gradient) = found.and_then(|d| self.shading(d, ctm)) {
                        let mut filled = state.clone();
                        filled.fill = Ink::Gradient(gradient);
                        // The area is in canvas coordinates already.
                        filled.ctm = self.flip.inverse();
                        self.paint_path(&filled, &area, true, false);
                    }
                }
                b"BT" => (text_matrix, line_matrix) = (Affine::IDENTITY, Affine::IDENTITY),
                b"Tf" => {
                    if let Some(name) = named {
                        state.size = n.first().copied().unwrap_or(12.0);
                        // Names are only unique within one set of resources.
                        let key = format!("{depth}/{name}");
                        let found = self
                            .resource(resources, "Font", name)
                            .and_then(|o| file.dict(Some(o)));
                        if let Some(d) = found {
                            self.fonts.insert(key.clone(), font(file, d));
                        }
                        state.font = key;
                    }
                }
                b"Tc" => state.char_space = n.first().copied().unwrap_or(0.0),
                b"Tw" => state.word_space = n.first().copied().unwrap_or(0.0),
                b"Tz" => state.stretch = n.first().copied().unwrap_or(100.0) / 100.0,
                b"TL" => state.leading = n.first().copied().unwrap_or(0.0),
                b"Ts" => state.rise = n.first().copied().unwrap_or(0.0),
                b"Tr" => state.invisible = n.first().copied() == Some(3.0),
                b"Td" | b"TD" => {
                    if let [x, y] = n[..] {
                        if op.as_slice() == b"TD" {
                            state.leading = -y;
                        }
                        line_matrix *= Affine::translate((x, y));
                        text_matrix = line_matrix;
                    }
                }
                b"Tm" => {
                    line_matrix = matrix(&n);
                    text_matrix = line_matrix;
                }
                b"T*" => {
                    line_matrix *= Affine::translate((0.0, -state.leading));
                    text_matrix = line_matrix;
                }
                b"Tj" | b"'" | b"\"" => {
                    if op.as_slice() != b"Tj" {
                        line_matrix *= Affine::translate((0.0, -state.leading));
                        text_matrix = line_matrix;
                    }
                    if let Some(t) = last_text {
                        self.show(&state, &mut text_matrix, t);
                    }
                }
                b"TJ" => {
                    if let Some(Obj::Array(parts)) = args.first() {
                        for part in parts.iter().take(10_000) {
                            match part {
                                Obj::Text(t) => self.show(&state, &mut text_matrix, t),
                                Obj::Num(v) => {
                                    let x = -v / 1000.0 * state.size * state.stretch;
                                    text_matrix *= Affine::translate((x, 0.0));
                                }
                                _ => {}
                            }
                        }
                    }
                }
                b"Do" => {
                    let found = named
                        .and_then(|name| self.resource(resources, "XObject", name))
                        .map(|o| file.resolve(o));
                    if let Some(Obj::Stream(d, body)) = found {
                        match file.name(d.get("Subtype")) {
                            Some("Image") => self.image(&state, d, body),
                            Some("Form") if depth < DEEPEST_FORM => {
                                if let Some(inner) = file.decode(d, body) {
                                    let mut child = state.clone();
                                    child.ctm *= matrix(&file.numbers(d.get("Matrix")));
                                    let own = file.dict(d.get("Resources")).unwrap_or(resources);
                                    self.run(&inner, own, child, depth + 1);
                                }
                            }
                            _ => self.warn("some embedded content"),
                        }
                    }
                }
                b"BDC" => {
                    // Layers are optional content, named by a property of the page.
                    let layer = args
                        .first()
                        .is_some_and(|a| matches!(a, Obj::Name(n) if n == "OC"))
                        .then(|| args.get(1))
                        .flatten()
                        .and_then(|a| match a {
                            Obj::Name(n) => self.resource(resources, "Properties", n),
                            other => Some(other),
                        })
                        .and_then(|o| file.dict(Some(o)))
                        .and_then(|d| d.get("Name"))
                        .and_then(|o| match file.resolve(o) {
                            Obj::Text(t) => Some(text_string(t)),
                            _ => None,
                        });
                    let opened = layer.is_some_and(|name| self.open_group(name, None));
                    marked.push(opened);
                }
                b"BMC" => marked.push(false),
                b"EMC" => {
                    if marked.pop() == Some(true) {
                        self.close_group();
                    }
                }
                b"BI" => {
                    self.warn("small inline pictures");
                    // Skip to the end of the picture's bytes.
                    let rest = &data[lexer.at..];
                    let end = rest.windows(2).position(|w| w == b"EI");
                    lexer.at = end.map_or(data.len(), |e| lexer.at + e + 2);
                }
                _ => {}
            }
            args.clear();
        }
        self.flush_text();
        while state.clips > clips_before {
            self.close_group();
            state.clips -= 1;
        }
        for opened in marked {
            if opened {
                self.close_group();
            }
        }
    }
}

/// A text string of a PDF: UTF-16 with a mark, or nearly Latin-1.
fn text_string(bytes: &[u8]) -> String {
    match bytes.strip_prefix(&[0xfe, 0xff]) {
        Some(rest) => char::decode_utf16(
            rest.as_chunks::<2>()
                .0
                .iter()
                .map(|p| u16::from_be_bytes(*p)),
        )
        .map(|c| c.unwrap_or('\u{fffd}'))
        .collect(),
        None => bytes.iter().map(|&b| char::from(b)).collect(),
    }
}

fn blend_of(name: &str) -> Blend {
    match name {
        "Multiply" => Blend::Multiply,
        "Screen" => Blend::Screen,
        "Overlay" => Blend::Overlay,
        "Darken" => Blend::Darken,
        "Lighten" => Blend::Lighten,
        "ColorDodge" => Blend::ColorDodge,
        "ColorBurn" => Blend::ColorBurn,
        "HardLight" => Blend::HardLight,
        "SoftLight" => Blend::SoftLight,
        "Difference" => Blend::Difference,
        "Exclusion" => Blend::Exclusion,
        "Hue" => Blend::Hue,
        "Saturation" => Blend::Saturation,
        "Color" => Blend::Color,
        "Luminosity" => Blend::Luminosity,
        _ => Blend::Normal,
    }
}

/// The page dictionaries in order, each with the resources and box it inherits.
fn pages(file: &File) -> Vec<(&Dict, Option<&Obj>, Vec<f64>)> {
    let mut out = Vec::new();
    let catalog = file.objects.values().rev().find_map(|o| match o {
        Obj::Dict(d) if d.get("Type") == Some(&Obj::Name("Catalog".into())) => Some(d),
        _ => None,
    });
    let Some(root) = catalog.and_then(|c| file.dict(c.get("Pages"))) else {
        return out;
    };
    let mut todo = vec![(root, None, Vec::new(), 0)];
    let mut visited = 0;
    while let Some((node, resources, media, depth)) = todo.pop() {
        visited += 1;
        if visited > 5000 || out.len() >= MOST_PAGES {
            break;
        }
        let resources = node.get("Resources").or(resources);
        let own = file.numbers(node.get("CropBox").or_else(|| node.get("MediaBox")));
        let media = if own.len() == 4 { own } else { media };
        match file.array(node.get("Kids")) {
            Some(kids) if depth < 24 => {
                for kid in kids.iter().take(1000).rev() {
                    if let Some(d) = file.dict(Some(kid)) {
                        todo.push((d, resources, media.clone(), depth + 1));
                    }
                }
            }
            Some(_) => {}
            None => out.push((node, resources, media)),
        }
    }
    out
}

/// The color of an object that is just a filled rectangle over the whole page.
fn covers(node: &Node, document: &Document) -> Option<Color> {
    let Content::Shape {
        geometry: Geometry::Rect { .. },
        style:
            Style {
                fill: Some(Paint::Solid { color }),
                stroke: None,
            },
    } = &node.content
    else {
        return None;
    };
    let area = node.bounds(Affine::IDENTITY)?;
    let whole = document.canvas();
    let same = (area.x0 - whole.x0).abs() < 1.0
        && (area.y0 - whole.y0).abs() < 1.0
        && (area.x1 - whole.x1).abs() < 1.0
        && (area.y1 - whole.y1).abs() < 1.0;
    (same && color.0[3] == 255 && node.blend == Blend::Normal).then_some(*color)
}

/// The document a PDF describes, and what could not be carried over. One unit of the page,
/// a point, becomes one pixel.
pub fn import_pdf(bytes: &[u8]) -> Result<(Document, Vec<String>), Error> {
    let file = File::read(bytes);
    if file.encrypted {
        return Err(Error(
            "This PDF is encrypted, which Flare does not open.".into(),
        ));
    }
    let list = pages(&file);
    if list.is_empty() {
        return Err(Error(
            "No pages were found. An Illustrator file opens only if saved with PDF compatibility."
                .into(),
        ));
    }
    let mut document = Document::new(1.0, 1.0);
    document.ppi = 72.0;
    let mut warnings = BTreeSet::new();
    let (mut objects, mut operators) = (0, 0);
    for (index, (page, resources, media)) in list.into_iter().enumerate() {
        if index > 0 {
            document.add_page();
        }
        let [x0, y0, x1, y1] = media[..] else {
            warnings.insert("a page without a size");
            continue;
        };
        let area = Rect::new(x0, y0, x1, y1).abs();
        document.width = flare_model::usable_size(area.width().round());
        document.height = flare_model::usable_size(area.height().round());
        document.background = Color::CLEAR;
        let flip = Affine::translate(Vec2::new(-area.x0, area.y1)) * Affine::FLIP_Y;
        let empty = Dict::new();
        let resources = file.dict(resources).unwrap_or(&empty);
        let mut content = Vec::new();
        let streams: Vec<&Obj> = match page.get("Contents").map(|c| file.resolve(c)) {
            Some(Obj::Array(a)) => a.iter().map(|o| file.resolve(o)).collect(),
            Some(other) => vec![other],
            None => Vec::new(),
        };
        for stream in streams.into_iter().take(1000) {
            if let Obj::Stream(d, body) = stream
                && let Some(data) = file.decode(d, body)
                && content.len() < 64 << 20
            {
                content.extend(data);
                content.push(b'\n');
            }
        }
        let mut walk = Page {
            file: &file,
            document: &mut document,
            warnings: &mut warnings,
            groups: vec![Open {
                name: "Layer 1".into(),
                children: Vec::new(),
                clip: None,
            }],
            objects: &mut objects,
            operators: &mut operators,
            fonts: HashMap::new(),
            pending: None,
            flip,
        };
        let state = State {
            ctm: Affine::IDENTITY,
            fill: Ink::Color(Color::BLACK),
            stroke: Ink::Color(Color::BLACK),
            fill_alpha: 1.0,
            stroke_alpha: 1.0,
            blend: Blend::Normal,
            width: 1.0,
            cap: Cap::Butt,
            join: Join::Miter,
            dash: None,
            font: String::new(),
            size: 12.0,
            leading: 0.0,
            char_space: 0.0,
            word_space: 0.0,
            stretch: 1.0,
            rise: 0.0,
            invisible: false,
            clips: 0,
        };
        walk.run(&content, resources, state, 0);
        while walk.groups.len() > 1 {
            walk.close_group();
        }
        let mut children = walk.groups.pop().map(|g| g.children).unwrap_or_default();
        // A first rectangle over the whole page is the page's color.
        if let Some(color) = children.first().and_then(|n| covers(n, &document)) {
            document.background = color;
            children.remove(0);
        }
        // Optional content became groups: those are the drawing's layers, and what lies
        // between them gets layers of its own.
        let named = |n: &Arc<Node>| {
            matches!(n.content, Content::Group { .. }) && !n.clip && n.name != "Group"
        };
        let mut layers: Vec<Arc<Node>> = Vec::new();
        let mut loose: Vec<Arc<Node>> = Vec::new();
        let any = children.iter().any(named);
        for child in children {
            if any && named(&child) {
                if !loose.is_empty() {
                    let content = Content::layer(std::mem::take(&mut loose));
                    layers.push(Arc::new(document.new_node("Loose objects", content)));
                }
                let mut child = Arc::unwrap_or_clone(child);
                if let Content::Group { layer, .. } = &mut child.content {
                    *layer = true;
                }
                layers.push(Arc::new(child));
            } else {
                loose.push(child);
            }
        }
        if !loose.is_empty() || layers.is_empty() {
            let name = if any { "Loose objects" } else { "Layer 1" };
            layers.push(Arc::new(document.new_node(name, Content::layer(loose))));
        }
        document.layers = layers;
    }
    document.go_to_page(0);
    document.repair();
    Ok((document, warnings.into_iter().map(String::from).collect()))
}
