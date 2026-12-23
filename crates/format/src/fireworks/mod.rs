//! Turns the objects of a Fireworks file into Flare objects. The meanings of the tags were
//! worked out from drawings made one change at a time in Fireworks CS6 (`tests/fireworks`).
//! Whatever is not understood is named in the warnings, never silently dropped.

mod tree;

use flare_model::kurbo::{Affine, Point, Rect, Shape as _, Vec2};
use flare_model::{
    Anchor, Blend, Color, Content, Document, Effect, Geometry, GradientShape, GradientStop, Mask,
    Node, Paint, Path, Raster, RunStyle, Shown, Slice, Stroke, StrokeAlign, Style, SubPath,
    TextAlign, TextRun, TextSpec, Tones,
};
use std::collections::{BTreeSet, HashMap};
use std::io::Read as _;
use std::sync::Arc;
use tree::List;

/// Bitmap tiles are squares of this many pixels.
const TILE: u32 = 128;
/// Where a tile chunk's compressed pixels start.
const TILE_DATA: usize = 76;
/// The most pixels all bitmaps of a file may hold together (1 GB).
const MOST_PIXELS: u64 = 1 << 28;
const MOST_PAGES: usize = 500;
const MOST_SLICES: usize = 1000;
/// Symbols inside symbols are followed this far.
const DEEPEST_SYMBOL: usize = 8;

/// The chunks of a PNG: name and contents.
pub(crate) type Chunk<'a> = ([u8; 4], &'a [u8]);

struct Import<'a> {
    document: Document,
    /// Tile chunks by number.
    tiles: HashMap<u32, &'a [u8]>,
    pixels_left: u64,
    warnings: BTreeSet<String>,
    /// Symbol definitions by the file's own number for them.
    masters: HashMap<&'a str, List<'a>>,
    /// Symbols built so far, in the order they will be numbered: name, size and objects.
    symbols: Vec<(String, f64, f64, Vec<Arc<Node>>)>,
    /// For each definition met: its number and where its own origin went, or `None` while it
    /// is being built.
    placed: HashMap<&'a str, Option<(u32, Point)>>,
    depth: usize,
}

/// The editable document of a Fireworks file, or `None` if it has no object tree that can be
/// read.
pub(crate) fn import<'a>(
    chunks: impl Iterator<Item = Chunk<'a>>,
) -> Option<(Document, Vec<String>)> {
    let mut trees = Vec::new();
    let mut tiles = HashMap::new();
    for (name, data) in chunks {
        match &name {
            b"mkTS" => trees.extend(tree::read(data)?),
            b"mkBT" => {
                if let Some(id) = data.get(4..8).and_then(|b| b.try_into().ok()) {
                    tiles.insert(u32::from_be_bytes(id), data);
                }
            }
            _ => {}
        }
    }
    let top = List(&trees);
    let master = top.list("MKB")?;
    // Each page is described on its own; the first block repeats the one last worked on.
    let mut pages: Vec<List> = top.lists("PDC").take(MOST_PAGES).collect();
    if pages.is_empty() {
        pages.push(master);
    }

    let size = |page: List, tag| page.number(tag).or_else(|| master.number(tag));
    let mut import = Import {
        document: Document::new(size(master, "WID")?, size(master, "HIT")?),
        tiles,
        pixels_left: MOST_PIXELS,
        warnings: BTreeSet::new(),
        masters: master
            .list("MSL")
            .map(|l| {
                l.lists("MST")
                    .filter_map(|m| Some((m.text("MSN")?, m)))
                    .collect()
            })
            .unwrap_or_default(),
        symbols: Vec::new(),
        placed: HashMap::new(),
        depth: 0,
    };
    for (index, page) in pages.iter().enumerate() {
        if index > 0 {
            import.document.add_page();
        }
        let document = &mut import.document;
        document.width = flare_model::usable_size(size(*page, "WID")?);
        document.height = flare_model::usable_size(size(*page, "HIT")?);
        document.background = page.text("BGC").and_then(argb).unwrap_or(Color::WHITE);
        if let Some(name) = page.text("PGN") {
            document.rename_page(name.into());
        }
        import.page(*page);
    }
    for (name, width, height, nodes) in import.symbols {
        import.document.add_symbol(&name, width, height, nodes);
    }
    import.document.go_to_page(0);
    import.document.repair();
    Some((import.document, import.warnings.into_iter().collect()))
}

/// A color written as alpha, red, green, blue in hexadecimal.
fn argb(text: &str) -> Option<Color> {
    let value = u32::from_str_radix(text, 16).ok()?;
    let [a, r, g, b] = value.to_be_bytes();
    Some(Color([r, g, b, a]))
}

/// A color written `#rrggbb` or `#rrggbbaa`.
fn hex_color(text: &str) -> Option<Color> {
    let digits = text.strip_prefix('#')?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        6 => {
            let [_, r, g, b] = value.to_be_bytes();
            Some(Color([r, g, b, 255]))
        }
        8 => Some(Color(value.to_be_bytes())),
        _ => None,
    }
}

fn matrix(list: Option<List>) -> Affine {
    let Some(m) = list else {
        return Affine::IDENTITY;
    };
    let get = |tag, or| m.number(tag).unwrap_or(or);
    Affine::new([
        get("M00", 1.0),
        get("M01", 0.0),
        get("M10", 0.0),
        get("M11", 1.0),
        get("M20", 0.0),
        get("M21", 0.0),
    ])
}

/// The family in a PostScript font name such as `MyriadPro-Regular`.
fn family(postscript: &str) -> String {
    let stem = postscript.split(['-', ',']).next().unwrap_or(postscript);
    let stem = stem.trim_end_matches("MT").trim_end_matches("PS");
    let mut out = String::new();
    let mut lower = false;
    for c in stem.chars() {
        if lower && c.is_uppercase() {
            out.push(' ');
        }
        lower = c.is_lowercase();
        out.push(c);
    }
    out
}

/// The weight a PostScript font name states, as in `PlaypenSans-ExtraBold`. A name that
/// states none, or `Regular`, leaves it to the bold button.
fn face_weight(postscript: &str) -> Option<u16> {
    let (_, face) = postscript.split_once(['-', ','])?;
    let face = face.to_ascii_lowercase();
    // The longer names come first: "extrabold" also contains "bold".
    [
        ("thin", 100),
        ("extralight", 200),
        ("ultralight", 200),
        ("light", 300),
        ("medium", 500),
        ("semibold", 600),
        ("demibold", 600),
        ("extrabold", 800),
        ("ultrabold", 800),
        ("bold", 700),
        ("black", 900),
        ("heavy", 900),
    ]
    .into_iter()
    .find(|(name, _)| face.contains(name))
    .map(|(_, weight)| weight)
}

/// The anchors of every contour of a path.
fn contours(path: List) -> Vec<SubPath> {
    let Some(list) = path.list("PBL") else {
        return Vec::new();
    };
    list.lists("PBP")
        .map(|contour| {
            let anchors = contour
                .lists("PBT")
                .filter_map(|a| {
                    let point = Point::new(a.number("XLC")?, a.number("YLC")?);
                    let handle = |x, y| {
                        Point::new(
                            a.number(x).unwrap_or(point.x),
                            a.number(y).unwrap_or(point.y),
                        )
                    };
                    let (handle_in, handle_out) = (handle("XPC", "YPC"), handle("XSC", "YSC"));
                    let (i, o) = (handle_in - point, handle_out - point);
                    Some(Anchor {
                        point,
                        handle_in,
                        handle_out,
                        smooth: i.hypot() > 1e-6
                            && o.hypot() > 1e-6
                            && i.cross(o).abs() < 1e-3 * i.hypot() * o.hypot()
                            && i.dot(o) < 0.0,
                    })
                })
                .collect();
            SubPath {
                anchors,
                closed: contour.flag("ISC").unwrap_or(false),
            }
        })
        .filter(|s| !s.anchors.is_empty())
        .collect()
}

/// The box of a path that is exactly an upright rectangle.
fn as_rectangle(subpaths: &[SubPath]) -> Option<Rect> {
    let [sub] = subpaths else { return None };
    let [a, b, c, d] = sub.anchors.as_slice() else {
        return None;
    };
    let straight = |p: &Anchor| p.handle_in == p.point && p.handle_out == p.point;
    if !sub.closed || !sub.anchors.iter().all(straight) {
        return None;
    }
    let (a, b, c, d) = (a.point, b.point, c.point, d.point);
    let upright = a.y == b.y && b.x == c.x && c.y == d.y && d.x == a.x;
    (upright && b.x > a.x && c.y > b.y).then(|| Rect::from_points(a, c))
}

/// How far past its box a node's lines and effects can reach.
fn spill(node: &Node) -> f64 {
    let line = node
        .style()
        .and_then(|s| s.stroke.as_ref())
        .map_or(0.0, Stroke::reach);
    let effects: f64 = node.effects.iter().map(Effect::reach).sum();
    let inside = node.children().iter().map(|c| spill(c)).fold(0.0, f64::max);
    line + effects + inside
}

impl<'a> Import<'a> {
    fn warn(&mut self, what: impl Into<String>) {
        self.warnings.insert(what.into());
    }

    /// Fills the current page with a page's layers and states.
    fn page(&mut self, page: List<'a>) {
        let layers: Vec<List> = page
            .list("LYL")
            .map(|l| l.lists("LAY").collect())
            .unwrap_or_default();
        let states = layers
            .iter()
            .filter_map(|l| l.list("CLL"))
            .map(|c| c.lists("CEL").count())
            .max()
            .unwrap_or(1)
            .clamp(1, flare_model::MAX_STATES);
        self.slices(&layers);
        for state in 0..states {
            if state > 0 {
                self.document.add_state();
            }
            let built: Vec<Arc<Node>> = layers
                .iter()
                .filter_map(|l| self.layer(*l, state))
                .collect();
            if !built.is_empty() {
                self.document.layers = built;
            }
        }
        self.document.go_to_state(0);
    }

    /// Hotspots and slices both become slices, which export and lead somewhere when clicked.
    fn slices(&mut self, layers: &[List]) {
        let (mut slices, mut hotspots) = (0, 0);
        for layer in layers.iter().filter(|l| l.flag("URL").unwrap_or(false)) {
            let elements = layer
                .list("CLL")
                .and_then(|c| c.list("CEL"))
                .and_then(|c| c.list("ELM"));
            for (_, element) in elements.into_iter().flat_map(List::children) {
                let side = |tag| element.number(tag);
                let (Some(left), Some(top), Some(right), Some(bottom)) =
                    (side("LFT"), side("TOP"), side("RIT"), side("BOT"))
                else {
                    self.warn("some hotspots or slices");
                    continue;
                };
                if self.document.slices.len() >= MOST_SLICES {
                    self.warn("some hotspots or slices");
                    break;
                }
                // Only a slice has a number of its own.
                let hotspot = element.text("MSN").is_none();
                let name = if hotspot {
                    hotspots += 1;
                    format!("Hotspot {hotspots}")
                } else {
                    slices += 1;
                    format!("Slice {slices}")
                };
                self.document.slices.push(Slice {
                    name,
                    area: Rect::new(left, top, right, bottom).abs(),
                    link: String::new(),
                    optimize: None,
                    hotspot,
                    alt: String::new(),
                    target: String::new(),
                    over: None,
                });
                self.warn("links of hotspots and slices (set them again)");
            }
        }
    }

    /// The symbol a definition becomes, building it the first time.
    fn symbol(&mut self, id: &'a str) -> Option<(u32, Point)> {
        if let Some(known) = self.placed.get(id) {
            return *known;
        }
        let master = *self.masters.get(id)?;
        if self.depth >= DEEPEST_SYMBOL {
            return None;
        }
        self.placed.insert(id, None);
        self.depth += 1;
        let layers: Vec<Arc<Node>> = master
            .list("LYL")
            .into_iter()
            .flat_map(|l| l.lists("LAY"))
            .filter_map(|l| self.layer(l, 0))
            .collect();
        self.depth -= 1;
        // One layer is not worth keeping as a layer.
        let mut nodes = match layers.as_slice() {
            [only] => only.children().to_vec(),
            _ => layers,
        };
        // The file places the objects around an origin; a symbol starts at zero.
        let area = nodes
            .iter()
            .filter_map(|n| n.bounds(Affine::IDENTITY))
            .reduce(|a, b| a.union(b))
            .unwrap_or(Rect::ZERO);
        for node in &mut nodes {
            let node = Arc::make_mut(node);
            node.transform = Affine::translate(-area.origin().to_vec2()) * node.transform;
        }
        let name = master.text("UNM").unwrap_or("Symbol").to_owned();
        self.symbols
            .push((name, area.width(), area.height(), nodes));
        let made = Some((u32::try_from(self.symbols.len()).ok()?, area.origin()));
        self.placed.insert(id, made);
        made
    }

    fn instance(&mut self, element: List<'a>) -> Option<Node> {
        let Some((symbol, origin)) = element.text("MSN").and_then(|id| self.symbol(id)) else {
            self.warn("some symbol instances");
            return None;
        };
        let name = self
            .symbols
            .get(symbol as usize - 1)
            .map_or_else(|| "Symbol".into(), |s| s.0.clone());
        let shown = Shown::default();
        let mut node = self
            .document
            .new_node(&name, Content::Instance { symbol, shown });
        node.transform = matrix(element.list("MTX")) * Affine::translate(origin.to_vec2());
        Some(node)
    }

    /// Hides what an image mask hides: dark parts of the picture, and everything outside it.
    fn image_mask(&mut self, group: &Node, mask: &Node) -> Option<Mask> {
        let Content::Bitmap {
            width,
            height,
            pixels,
        } = &mask.content
        else {
            return None;
        };
        let margin = spill(group).min(500.0) + 2.0;
        let mut made = Mask::new(group.own_box()?, margin)?;
        let (w, h) = (made.pixels.width(), made.pixels.height());
        let area = u64::from(w) * u64::from(h);
        self.pixels_left = self.pixels_left.checked_sub(area)?;
        let source = pixels.to_rgba();
        let into = mask.transform.inverse();
        let mut hidden = vec![0u8; usize::try_from(area * 4).ok()?];
        for (index, out) in hidden.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (index as u32 % w, index as u32 / w);
            let centre = Vec2::new(f64::from(x) + 0.5, f64::from(y) + 0.5);
            let at = into * (made.area.origin() + centre);
            let inside =
                at.x >= 0.0 && at.y >= 0.0 && at.x < f64::from(*width) && at.y < f64::from(*height);
            let shown = inside
                .then(|| (at.y as usize * *width as usize + at.x as usize) * 4)
                .and_then(|i| source.get(i..i + 4))
                .map_or(0, |p| {
                    // How bright the pixel is, thinned by how see-through it is.
                    let [r, g, b, a] = [p[0], p[1], p[2], p[3]].map(u32::from);
                    let bright = (r * 299 + g * 587 + b * 114 + 500) / 1000;
                    (bright * a + 127) / 255
                });
            out[3] = 255 - shown.min(255) as u8;
        }
        made.pixels = Raster::from_rgba(w, h, &hidden);
        Some(made)
    }

    fn layer(&mut self, layer: List<'a>, state: usize) -> Option<Arc<Node>> {
        let cel = layer.list("CLL").and_then(|c| {
            // A layer shared by all states has one cel.
            c.lists("CEL").nth(state).or_else(|| c.lists("CEL").next())
        });
        let elements = cel.and_then(|c| c.list("ELM"));
        // The web layer holds hotspots and slices, not pictures.
        if layer.flag("URL").unwrap_or(false) {
            return None;
        }
        let children = self.elements(elements);
        let name = layer.text("LNM").unwrap_or("Layer");
        let mut node = self.document.new_node(name, Content::layer(children));
        node.visible = layer.list("VIF").and_then(|v| v.flag("VIS")) != Some(false);
        node.locked = layer.flag("LLL").unwrap_or(false);
        Some(Arc::new(node))
    }

    /// The objects of a list, back to front. The file has the front one first.
    fn elements(&mut self, list: Option<List<'a>>) -> Vec<Arc<Node>> {
        let Some(list) = list else {
            return Vec::new();
        };
        list.children()
            .rev()
            .filter_map(|(tag, element)| self.element(tag, element))
            .map(Arc::new)
            .collect()
    }

    fn element(&mut self, tag: &[u8; 3], element: List<'a>) -> Option<Node> {
        let mut node = match tag {
            b"PTH" => self.shape(element)?,
            b"TXT" => self.text(element)?,
            b"IMG" => self.bitmap(element)?,
            b"ALS" => self.instance(element)?,
            b"GRP" => {
                let mut children = self.elements(element.list("ELM"));
                // A mask group keeps its mask in front: 1 hides by brightness, 2 by outline.
                let kind = element.whole("GRT").unwrap_or(0);
                let mut dropped = false;
                let mask = match kind {
                    1 => children.pop(),
                    2 if children.last().is_some_and(|m| m.outline().is_none()) => {
                        self.warn("masks made of text or groups");
                        children.pop();
                        dropped = true;
                        None
                    }
                    0 | 2 => None,
                    _ => {
                        self.warn("some mask settings (check masked groups)");
                        None
                    }
                };
                let mut node = self.document.new_node(
                    "Group",
                    Content::Group {
                        children,
                        layer: false,
                    },
                );
                node.clip = kind == 2
                    && !dropped
                    && node
                        .children()
                        .last()
                        .is_some_and(|m| m.outline().is_some());
                if let Some(mask) = mask {
                    node.mask = self.image_mask(&node, &mask);
                    if node.mask.is_none() {
                        self.warn("some image masks");
                    }
                }
                node
            }
            // A layer inside a layer.
            b"LAY" => {
                let layer = self.layer(element, 0)?;
                Arc::unwrap_or_clone(layer)
            }
            _ => {
                let kind = String::from_utf8_lossy(tag).into_owned();
                self.warn(format!("objects Flare does not know yet ({kind})"));
                return None;
            }
        };
        if let Some(name) = element.text("OBN").filter(|n| !n.is_empty()) {
            node.name = name.into();
        }
        node.locked = element.flag("LCK").unwrap_or(false);
        // Opacity is stored as ten times the percentage, plus one.
        if let Some(opacity) = element.whole("OPA") {
            node.opacity = (f64::from(opacity.saturating_sub(1)) / 1000.0).clamp(0.0, 1.0);
        }
        if let Some(mode) = element.whole("BLD") {
            node.blend = blend_of(mode).unwrap_or_else(|| {
                self.warn("some blend modes (shown as Normal)");
                Blend::Normal
            });
        }
        node.effects = self.effects(element);
        Some(node)
    }

    fn shape(&mut self, element: List) -> Option<Node> {
        // A rectangle tool shape keeps its box, rounding and placement.
        let primitive = element.list("PRI").and_then(|p| {
            let r = p.list("RCT")?;
            let area = Rect::new(
                r.number("LFT")?,
                r.number("TOP")?,
                r.number("RIT")?,
                r.number("BOT")?,
            );
            Some((area, r.number("RDS").unwrap_or(0.0), matrix(p.list("MTX"))))
        });
        let (name, geometry, transform) = if let Some((area, rounding, placed)) = primitive {
            let radius = rounding.clamp(0.0, 1.0) * area.width().min(area.height()) / 2.0;
            (
                "Rectangle",
                Geometry::Rect {
                    width: area.width(),
                    height: area.height(),
                    radius,
                },
                placed * Affine::translate((area.x0, area.y0)),
            )
        } else {
            let subpaths = contours(element);
            if subpaths.is_empty() {
                return None;
            }
            if let Some(area) = as_rectangle(&subpaths) {
                (
                    "Rectangle",
                    Geometry::Rect {
                        width: area.width(),
                        height: area.height(),
                        radius: 0.0,
                    },
                    Affine::translate((area.x0, area.y0)),
                )
            } else {
                (
                    "Path",
                    Geometry::Path {
                        path: Path { subpaths },
                    },
                    Affine::IDENTITY,
                )
            }
        };
        // The box in canvas coordinates before turning, for gradient handles.
        let area = (transform * geometry.outline()).bounding_box();
        let attributes = element.list("PAT")?;
        let fill = attributes
            .list("FPL")
            .map(|fill| self.fill(element, attributes, fill, area));
        let stroke = self.stroke(element, attributes);
        let mut node = self
            .document
            .new_node(name, Content::shape(geometry, Style { fill, stroke }));
        node.transform = transform;
        Some(node)
    }

    fn fill(&mut self, element: List, attributes: List, fill: List, area: Rect) -> Paint {
        let color = attributes
            .text("FCL")
            .and_then(argb)
            .unwrap_or(Color::BLACK);
        let category = fill.text("CAT").unwrap_or("fc_Solid");
        if category == "fc_Solid" {
            return Paint::solid(color);
        }
        if category == "fc_Pattern" {
            self.warn("pattern fills (shown as one color)");
            return Paint::solid(color);
        }
        let Some(stops) = fill.list("FGL").map(stops).filter(|s| !s.is_empty()) else {
            return Paint::solid(color);
        };
        // Handle positions, as fractions of the object's box.
        let fraction = |x: &str, y: &str| {
            let (w, h) = (area.width().max(1e-6), area.height().max(1e-6));
            Some(Point::new(
                (element.number(x)? - area.x0) / w,
                (element.number(y)? - area.y0) / h,
            ))
        };
        let handles = fraction("PSX", "PSY")
            .zip(fraction("PEX", "PEY"))
            .filter(|(a, b)| a != b);
        let shape = match category {
            "fc_Elliptical" => Some(GradientShape::Ellipse),
            "fc_Rectangular" => Some(GradientShape::Rectangle),
            "fc_Conical" => Some(GradientShape::Cone),
            "fc_ContourGrad" => Some(GradientShape::Contour),
            "fc_Satin" => Some(GradientShape::Satin),
            "fc_Starburst" => Some(GradientShape::Starburst),
            "fc_Bars" => Some(GradientShape::Bars),
            "fc_Folds" => Some(GradientShape::Folds),
            "fc_Ripple" => Some(GradientShape::Ripples),
            "fc_Waves" => Some(GradientShape::Waves),
            "fc_Pinch" => Some(GradientShape::Pinch),
            _ => None,
        };
        if let Some(shape) = shape {
            let (from, to) = handles.unwrap_or((Point::new(0.5, 0.5), Point::new(1.0, 0.5)));
            // A third point, if saved, gives the other radius.
            let side = fraction("PFX", "PFY").filter(|p| *p != Point::ZERO);
            let cross = side.map_or(1.0, |p| {
                let length = |q: Point| {
                    ((q.x - from.x) * area.width()).hypot((q.y - from.y) * area.height())
                };
                (length(p) / length(to).max(1e-9)).clamp(0.05, 20.0)
            });
            Paint::Shaped {
                shape,
                from,
                to,
                cross,
                stops,
            }
        } else if category == "fc_Linear" {
            let (from, to) = handles.unwrap_or((Point::new(0.0, 0.5), Point::new(1.0, 0.5)));
            Paint::Linear { from, to, stops }
        } else {
            if category != "fc_Circular" {
                self.warn("some gradient shapes (shown as radial)");
            }
            let (from, to) = handles.unwrap_or((Point::new(0.5, 0.5), Point::new(1.0, 0.5)));
            Paint::Radial { from, to, stops }
        }
    }

    fn stroke(&mut self, element: List, attributes: List) -> Option<Stroke> {
        let brush = attributes.list("BPL")?;
        let width = f64::from(brush.whole("BDI").unwrap_or(1));
        let color = attributes
            .text("BCL")
            .and_then(argb)
            .unwrap_or(Color::BLACK);
        let mut stroke = Stroke::new(Paint::solid(color), width);
        if brush.whole("NDI").unwrap_or(0) > 0 {
            let on = f64::from(brush.whole("DO1").unwrap_or(0));
            let off = f64::from(brush.whole("DF1").unwrap_or(0));
            if on > 0.0 && off > 0.0 {
                stroke.dash = Some([on, off]);
            }
        }
        // The brush's category and name, where Flare has one like it.
        let named = |tag: &str, prefix: &str| {
            brush
                .text(tag)
                .map(|v| v.trim_start_matches(prefix).replace('_', " "))
        };
        if let (Some(category), Some(name)) = (named("CAT", "bc_"), named("INM", "bn_"))
            && !matches!(category.as_str(), "Pencil" | "Basic" | "Dashed")
        {
            flare_model::apply_preset(&mut stroke, &category, &name);
        }
        // Edge softness is in tenths of a percent. A thin line shows none.
        if width > 2.0 {
            stroke.soft = (f64::from(brush.whole("BSE").unwrap_or(0)) / 1000.0).clamp(0.0, 1.0);
        }
        // 1 is centred on the path; 0 and 2 are inside and outside it.
        stroke.align = match element.whole("BRP") {
            Some(0) => StrokeAlign::Inside,
            Some(2) => StrokeAlign::Outside,
            _ => StrokeAlign::Center,
        };
        Some(stroke)
    }

    fn effects(&mut self, element: List) -> Vec<Effect> {
        let inside = element.list("PAT");
        let lists: Vec<List> = element
            .lists("EFL")
            .chain(inside.into_iter().flat_map(|a| a.lists("EFL")))
            .collect();
        let mut effects = Vec::new();
        for list in lists {
            let Some(settings) = list.list("EPS") else {
                continue;
            };
            // One group of name and value pairs per effect.
            let values: HashMap<&str, &str> = settings
                .lists("DCE")
                .filter_map(|p| Some((p.text("DCK")?, p.text("DCV")?)))
                .collect();
            if values.get("EffectIsVisible") == Some(&"false") {
                continue;
            }
            let number = |key: &str| {
                values
                    .get(key)
                    .and_then(|v| v.parse::<f64>().ok())
                    .filter(|n| n.is_finite())
                    .unwrap_or(0.0)
            };
            let color = values
                .get("ShadowColor")
                .and_then(|c| hex_color(c))
                .unwrap_or(Color([0, 0, 0, 166]));
            let name = values
                .get("name")
                .or_else(|| values.get("mkbFile_WriteOnly_TemporaryEffectUiName"))
                .copied()
                .or_else(|| {
                    // A drop shadow is saved without its name.
                    values
                        .contains_key("ShadowDistance")
                        .then_some("Drop Shadow")
                });
            match name {
                Some(kind @ ("Drop Shadow" | "Inner Shadow")) => {
                    let (sin, cos) = number("ShadowAngle").to_radians().sin_cos();
                    let distance = number("ShadowDistance");
                    let (dx, dy) = (cos * distance, -sin * distance);
                    let blur = number("ShadowBlur") / 2.0;
                    effects.push(if kind == "Drop Shadow" {
                        Effect::Shadow {
                            dx,
                            dy,
                            blur,
                            color,
                            spread: 0.0,
                        }
                    } else {
                        // The same offset, cast inward by what surrounds the shape.
                        Effect::InnerShadow {
                            dx,
                            dy,
                            blur,
                            color,
                        }
                    });
                }
                Some("Inner Glow") => effects.push(Effect::InnerShadow {
                    dx: 0.0,
                    dy: 0.0,
                    blur: (number("GlowWidth") + number("ShadowBlur")) / 3.0,
                    color,
                }),
                Some("Glow") => effects.push(Effect::Glow {
                    blur: (number("GlowWidth") + number("ShadowBlur")) / 3.0,
                    color,
                    spread: 0.0,
                }),
                Some("Inner Bevel") => effects.push(Effect::Bevel {
                    width: number("BevelWidth"),
                    strength: number("BevelContrast") / 100.0,
                    angle: number("LightAngle"),
                }),
                Some("Outer Bevel") => effects.push(Effect::OuterBevel {
                    width: number("BevelWidth"),
                    strength: number("BevelContrast") / 100.0,
                    angle: number("LightAngle"),
                    color: values
                        .get("OuterBevelColor")
                        .and_then(|c| hex_color(c))
                        .unwrap_or(Color([223, 0, 0, 255])),
                }),
                Some(kind @ ("Raised Emboss" | "Inset Emboss")) => effects.push(Effect::Emboss {
                    width: number("BevelWidth"),
                    strength: number("BevelContrast") / 100.0,
                    angle: number("LightAngle"),
                    inset: kind == "Inset Emboss",
                }),
                Some("Solid Shadow..." | "Solid Shadow") => effects.push(Effect::SolidShadow {
                    // The angle is measured clockwise from the right.
                    angle: -number("angle"),
                    distance: number("distance"),
                    color: values
                        .get("color")
                        .and_then(|c| hex_color(c))
                        .filter(|c| c.0[3] > 0)
                        .unwrap_or(Color([128, 128, 128, 255])),
                }),
                Some(other) => match adjustment(other, &values, settings) {
                    Some(effect) => effects.push(effect),
                    None => {
                        let message = format!("the {other} effect");
                        self.warn(message);
                    }
                },
                None => {}
            }
        }
        effects
    }
    fn text(&mut self, element: List) -> Option<Node> {
        let base_family = element.text("FON").unwrap_or("Arial").to_owned();
        let base_postscript = element.text("CFT").unwrap_or("");
        // Settings come one run after another, each closed by its characters.
        let mut text = String::new();
        let mut runs: Vec<(usize, usize, RunStyle)> = Vec::new();
        let mut style = RunStyle::default();
        // The named face says more about the weight than the bold button does.
        let mut face = face_weight(base_postscript);
        for field in element.list("TFS").map(|l| l.0).unwrap_or_default() {
            let one = List(std::slice::from_ref(field));
            match &field.tag {
                b"FON" => {
                    face = one.text("FON").and_then(face_weight);
                    style.font = one.text("FON").map(|f| {
                        if f == base_postscript {
                            base_family.clone()
                        } else {
                            family(f)
                        }
                    });
                }
                b"PTS" => style.size = one.number("PTS"),
                b"BOL" => style.weight = one.flag("BOL").map(|b| if b { 700 } else { 400 }),
                b"ITL" => style.italic = one.flag("ITL"),
                b"UND" => style.underline = one.flag("UND"),
                b"FCL" => style.color = one.text("FCL").and_then(argb),
                b"TRN" => {
                    let part = one
                        .text("TRN")
                        .unwrap_or("")
                        .replace("\r\n", "\n")
                        .replace('\r', "\n");
                    let start = text.chars().count();
                    text.push_str(&part);
                    let mut run = style.clone();
                    run.weight = face.or(run.weight);
                    runs.push((start, text.chars().count(), run));
                }
                _ => {}
            }
        }
        let first = runs.first().map(|r| r.2.clone()).unwrap_or_default();
        let font = first.font.clone().unwrap_or(base_family);
        let size = first
            .size
            .or_else(|| element.number("PTS"))
            .filter(|s| *s > 0.0)
            .unwrap_or(12.0);
        let weight = first.weight.unwrap_or(400);
        let italic = first.italic.unwrap_or(false);
        let color = first.color.unwrap_or(Color::BLACK);
        let underline = first.underline.unwrap_or(false);
        // Keep only what differs from the first run.
        let runs = runs
            .into_iter()
            .filter_map(|(start, end, s)| {
                let style = RunStyle {
                    font: s.font.filter(|f| *f != font),
                    size: s.size.filter(|v| *v != size),
                    weight: s.weight.filter(|v| *v != weight),
                    italic: s.italic.filter(|v| *v != italic),
                    color: s.color.filter(|v| *v != color),
                    underline: s.underline.filter(|v| *v != underline),
                    kern: None,
                };
                (style != RunStyle::default()).then_some(TextRun { start, end, style })
            })
            .collect();
        let (left, top) = (element.number("LFT")?, element.number("TOP")?);
        let width = element.number("RIT").map(|r| r - left).filter(|w| *w > 0.0);
        let spec = TextSpec {
            text: text.clone(),
            font,
            weight,
            italic,
            underline,
            size,
            line_height: element.number("LED").filter(|l| *l > 0.0).unwrap_or(1.2),
            spacing: 0.0,
            align: match element.whole("JST") {
                Some(1) => TextAlign::Center,
                Some(2) => TextAlign::Right,
                Some(3) => TextAlign::Justify,
                _ => TextAlign::Left,
            },
            width,
            along: None,
            runs,
            measured: (0.0, 0.0),
            options: Default::default(),
        };
        let attributes = element.list("PAT");
        let stroke = attributes.and_then(|a| self.stroke(element, a));
        let style = Style {
            fill: Some(Paint::solid(color)),
            stroke,
        };
        let name: String = text
            .lines()
            .next()
            .unwrap_or("Text")
            .chars()
            .take(40)
            .collect();
        let mut node = self
            .document
            .new_node(&name, Content::Text { text: spec, style });
        node.transform = matrix(element.list("MTX")) * Affine::translate((left, top));
        Some(node)
    }

    fn bitmap(&mut self, element: List) -> Option<Node> {
        let (width, height) = (element.whole("WPX")?, element.whole("HPX")?);
        let area = u64::from(width) * u64::from(height);
        if area == 0 || area > self.pixels_left || element.whole("TSZ") != Some(TILE) {
            self.warn("a bitmap that is empty, too large or stored differently");
            return None;
        }
        self.pixels_left -= area;
        let mut rgba = vec![0u8; usize::try_from(area * 4).ok()?];
        // Tiles go left to right, then down. Each is stored, or is all one color.
        let across = width.div_ceil(TILE);
        let tiles = element.list("TIL")?;
        let mut missing = false;
        for (index, field) in (0u32..).zip(tiles.0.iter()) {
            let one = List(std::slice::from_ref(field));
            let pixels = match &field.tag {
                b"TID" => one.whole("TID").and_then(|id| self.tile(id)),
                b"TMC" => one
                    .text("TMC")
                    .and_then(|c| u32::from_str_radix(c, 16).ok())
                    .map(|c| c.to_be_bytes().repeat((TILE * TILE) as usize)),
                _ => None,
            };
            let Some(pixels) = pixels else {
                missing = true;
                continue;
            };
            let (x0, y0) = ((index % across) * TILE, (index / across) * TILE);
            for y in y0..height.min(y0.saturating_add(TILE)) {
                for x in x0..width.min(x0 + TILE) {
                    let from = (((y - y0) * TILE + (x - x0)) * 4) as usize;
                    let to = (u64::from(y) * u64::from(width) + u64::from(x)) as usize * 4;
                    if let (Some(&[a, r, g, b]), Some(out)) =
                        (pixels.get(from..from + 4), rgba.get_mut(to..to + 4))
                    {
                        out.copy_from_slice(&[r, g, b, a]);
                    }
                }
            }
        }
        if missing {
            self.warn("parts of a bitmap");
        }
        let pixels = Raster::from_rgba(width, height, &rgba);
        let mut node = self.document.new_node(
            "Bitmap",
            Content::Bitmap {
                width,
                height,
                pixels,
            },
        );
        node.transform = Affine::translate((
            element.number("XLC").unwrap_or(0.0),
            element.number("YLC").unwrap_or(0.0),
        ));
        Some(node)
    }

    /// The pixels of one tile: alpha, red, green, blue.
    fn tile(&self, id: u32) -> Option<Vec<u8>> {
        let data = self.tiles.get(&id)?.get(TILE_DATA..)?;
        let length = u64::from(TILE * TILE * 4);
        let mut pixels = Vec::new();
        flate2::read::ZlibDecoder::new(data)
            .take(length)
            .read_to_end(&mut pixels)
            .ok()?;
        (pixels.len() as u64 == length).then_some(pixels)
    }
}

/// The blend modes by the numbers Fireworks saves them as.
fn blend_of(mode: u32) -> Option<Blend> {
    Some(match mode {
        0 => Blend::Normal,
        0x2 => Blend::Multiply,
        0x3 => Blend::Difference,
        0x4 => Blend::Overlay,
        0x5 => Blend::Screen,
        0x9 => Blend::Darken,
        0xa => Blend::Lighten,
        0xb => Blend::Hue,
        0xc => Blend::Saturation,
        0xd => Blend::Color,
        0xe => Blend::Luminosity,
        0x11 => Blend::Invert,
        0x19 => Blend::Erase,
        0x1e => Blend::Average,
        0x1f => Blend::Negation,
        0x20 => Blend::Exclusion,
        0x2e => Blend::Additive,
        0x2f => Blend::Subtractive,
        _ => return None,
    })
}

/// The color and filter effects of Fireworks, by the names it saves.
fn adjustment(name: &str, values: &HashMap<&str, &str>, settings: List) -> Option<Effect> {
    let number = |key: &str, or: f64| {
        values
            .get(key)
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|n| n.is_finite())
            .unwrap_or(or)
    };
    let tones = |channel: &str| Tones {
        low: number(&format!("source_low_{channel}"), 0.0),
        high: number(&format!("source_high_{channel}"), 255.0),
        gamma: number(&format!("gamma_{channel}"), 1.0),
        out_low: number(&format!("dest_low_{channel}"), 0.0),
        out_high: number(&format!("dest_high_{channel}"), 255.0),
    };
    // A curve's points follow its name, in a list of their own.
    let curve = |key: &str| -> Vec<[u8; 2]> {
        settings
            .lists("DCE")
            .find(|p| p.text("DCK") == Some(key))
            .and_then(|p| p.list("GPL"))
            .map(|l| {
                l.lists("GPT")
                    .take(32)
                    .filter_map(|p| {
                        let at = |tag| Some(p.number(tag)?.clamp(0.0, 255.0).round() as u8);
                        Some([at("XLC")?, at("YLC")?])
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let sharpen = |amount, radius, threshold| Effect::Sharpen {
        amount,
        radius,
        threshold,
    };
    Some(match name {
        "Brightness/Contrast..." => Effect::Adjust {
            brightness: number("brightness_amount", 0.0) / 100.0,
            contrast: number("contrast_amount", 0.0) / 100.0,
            saturation: 0.0,
        },
        "Invert" => Effect::Invert,
        "Hue/Saturation..." => Effect::HueSaturation {
            hue: number("hue_amount", 0.0),
            saturation: number("saturation_amount", 0.0) / 100.0,
            lightness: number("lightness_amount", 0.0) / 100.0,
            colorize: values.get("hls_colorize") == Some(&"true"),
        },
        "Auto Levels" => Effect::AutoLevels,
        "Levels..." => Effect::Levels {
            rgb: tones("rgb"),
            red: tones("red"),
            green: tones("green"),
            blue: tones("blue"),
        },
        "Curves..." => Effect::Curves {
            rgb: curve("rgb_points"),
            red: curve("red_points"),
            green: curve("green_points"),
            blue: curve("blue_points"),
        },
        "Color Fill" => {
            let color = values.get("Color").and_then(|c| hex_color(c))?;
            let [r, g, b, _] = color.0;
            let opacity = number("Opacity", 100.0).clamp(0.0, 100.0);
            Effect::ColorFill {
                color: Color([r, g, b, (opacity * 2.55).round() as u8]),
                blend: values
                    .get("Blendmode")
                    .and_then(|v| v.parse().ok())
                    .and_then(blend_of)
                    .unwrap_or(Blend::Normal),
            }
        }
        "Convert to Alpha" => Effect::ConvertToAlpha,
        "Find Edges" => Effect::FindEdges,
        "Blur" => Effect::Blur { radius: 0.8 },
        "Blur More" => Effect::Blur { radius: 1.6 },
        "Gaussian Blur..." => Effect::Blur {
            radius: number("gaussian_blur_radius", 0.0) / 2.0,
        },
        "Radial Blur..." => Effect::RadialBlur {
            amount: number("radial_blur_amount", 0.0),
        },
        "Motion Blur..." => Effect::MotionBlur {
            distance: number("motion_blur_distance", 0.0),
            angle: number("motion_blur_angle", 0.0),
        },
        "Zoom Blur..." => Effect::ZoomBlur {
            amount: number("zoom_blur_amount", 0.0),
        },
        "Sharpen" => sharpen(0.5, 1.0, 0.0),
        "Sharpen More" => sharpen(1.2, 1.0, 0.0),
        "Unsharp Mask..." => sharpen(
            number("unsharp_mask_amount", 50.0) / 100.0,
            number("unsharp_mask_radius", 1.0),
            number("unsharp_mask_threshold", 0.0),
        ),
        "Add Noise..." => Effect::Noise {
            amount: number("add_noise_amount", 0.0) / 400.0,
            color: values.get("add_noise_use_color") == Some(&"true"),
        },
        _ => return None,
    })
}

/// Gradient colors with the see-through ramp worked into them.
fn stops(gradient: List) -> Vec<GradientStop> {
    let ramp = |list: Option<List>| -> Vec<(f64, Color)> {
        let mut nodes: Vec<(f64, Color)> = list
            .map(|l| {
                l.lists("FGI")
                    .filter_map(|n| Some((n.number("FGP")?, argb(n.text("FGC")?)?)))
                    .take(64)
                    .collect()
            })
            .unwrap_or_default();
        nodes.sort_by(|a, b| a.0.total_cmp(&b.0));
        nodes
    };
    let detail = gradient.list("FGY");
    let mut colors = ramp(detail.and_then(|d| d.list("FG0")));
    if colors.is_empty() {
        colors = ramp(gradient.list("FGV"));
    }
    let alphas = ramp(detail.and_then(|d| d.list("FG1")));
    // The value of a ramp at any position.
    let at = |ramp: &[(f64, Color)], position: f64| -> Option<Color> {
        let after = ramp.iter().position(|n| n.0 >= position);
        match after {
            None => ramp.last().map(|n| n.1),
            Some(0) => ramp.first().map(|n| n.1),
            Some(i) => {
                let (a, b) = (ramp.get(i - 1)?, ramp.get(i)?);
                let t = (position - a.0) / (b.0 - a.0).max(1e-9);
                Some(Color(std::array::from_fn(|k| {
                    let (x, y) = (f64::from(a.1.0[k]), f64::from(b.1.0[k]));
                    (x + (y - x) * t).round() as u8
                })))
            }
        }
    };
    let mut positions: Vec<f64> = colors.iter().chain(&alphas).map(|n| n.0).collect();
    positions.sort_by(f64::total_cmp);
    positions.dedup();
    positions
        .into_iter()
        .filter_map(|offset| {
            let mut color = at(&colors, offset)?;
            if let Some(alpha) = at(&alphas, offset) {
                color.0[3] = ((u32::from(color.0[3]) * u32::from(alpha.0[3])) / 255) as u8;
            }
            Some(GradientStop { offset, color })
        })
        .collect()
}

#[cfg(test)]
mod tests;
