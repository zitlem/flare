//! What the panels show.

use crate::{Session, Tool};
use flare_model::kurbo::Shape as _;
use flare_model::{Blend, Color, Content, Effect, Geometry, Node, NodeId, Paint, Stroke, TextSpec};
use serde::Serialize;
use std::collections::HashSet;
use std::sync::Arc;

/// The selected objects. Settings that differ between them show the first one's.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub struct SelectionInfo {
    pub count: usize,
    pub kind: String,
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub angle: f64,
    pub opacity: f64,
    pub radius: Option<f64>,
    pub sides: Option<u32>,
    pub points: Option<u32>,
    pub inner: Option<f64>,
    /// Set for a button.
    pub button: Option<flare_model::Link>,
    /// An Auto Shape's kind and settings.
    pub auto: Option<(flare_model::AutoShape, [f64; 4])>,
    pub painted: bool,
    pub fill: Option<Paint>,
    pub stroke: Option<Paint>,
    pub stroke_width: f64,
    pub line: Option<Stroke>,
    pub blend: Blend,
    pub effects: Vec<Effect>,
    pub text: Option<TextSpec>,
    pub style_id: Option<u32>,
    pub nine: Option<[f64; 4]>,
    pub has_mask: bool,
    pub painting_mask: bool,
    /// Set for a placeholder or a sticker sheet.
    pub holder: Option<flare_model::Holder>,
}

/// A slice or hotspot as the panel lists it.
#[derive(Debug, Clone, Serialize)]
pub struct SliceRow {
    /// Its name.
    pub name: String,
    /// Width in pixels.
    pub width: f64,
    /// Height in pixels.
    pub height: f64,
    /// Where it leads.
    pub link: String,
    /// Words for those who cannot see it.
    pub alt: String,
    /// Where the link opens.
    pub target: String,
    /// The state shown under the pointer.
    pub over: Option<u32>,
    /// Clicked only, not cut.
    pub hotspot: bool,
    /// Its own export settings.
    pub optimize: Option<flare_model::Optimize>,
}

/// A line of the layer list.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub struct LayerRow {
    pub id: NodeId,
    pub parent: Option<NodeId>,
    /// Position within the parent, counted from the back.
    pub index: usize,
    pub depth: usize,
    pub name: String,
    pub kind: String,
    pub visible: bool,
    pub locked: bool,
    pub selected: bool,
    pub active: bool,
    /// The outline of a shape as SVG path data, for its little picture.
    pub outline: Option<String>,
    /// The box of that outline: x, y, width, height.
    pub view_box: Option<[f64; 4]>,
    /// The color to draw it with.
    pub color: Option<Color>,
}

/// A text object to type into.
#[derive(Debug, Serialize)]
#[allow(missing_docs)]
pub struct EditText {
    pub id: NodeId,
    pub spec: TextSpec,
    /// From the text box into the document.
    pub transform: [f64; 6],
    pub color: Color,
}

/// A distance shown while dragging, in document coordinates.
#[derive(Debug, Serialize)]
#[allow(missing_docs)]
pub struct Measure {
    pub from: (f64, f64),
    pub to: (f64, f64),
    pub value: f64,
}

/// Everything the interface needs to draw its panels.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub struct State {
    pub tool: Tool,
    pub revision: u64,
    pub width: f64,
    pub height: f64,
    pub ppi: f64,
    pub background: Color,
    pub selection: Option<SelectionInfo>,
    pub fill: Option<Paint>,
    pub stroke: Option<Paint>,
    pub stroke_width: f64,
    pub pages: Vec<String>,
    pub page: usize,
    pub master: bool,
    /// Number of states on this page, the current one, and how long it shows.
    pub states: usize,
    pub state: usize,
    pub delay: u32,
    pub onion: bool,
    pub symbols: Vec<(u32, String)>,
    pub styles: Vec<(u32, String)>,
    /// Front first. Left out while dragging, when it cannot change.
    pub layers: Option<Vec<LayerRow>>,
    pub history: Option<Vec<String>>,
    pub history_at: usize,
    pub grid: f64,
    pub show_grid: bool,
    pub snap_grid: bool,
    pub snap: bool,
    pub font: String,
    pub text_size: f64,
    /// A text object to start typing into.
    pub edit_text: Option<EditText>,
    pub dragging: bool,
    pub brush_size: f64,
    /// Edge softness of the next brush stroke, 0 to 1.
    pub brush_soft: f64,
    /// The next Auto Shape.
    pub auto_shape: flare_model::AutoShape,
    /// Sides of the next polygon.
    pub next_sides: u32,
    /// Points of the next star.
    pub next_points: u32,
    pub hardness: f64,
    pub tolerance: u8,
    pub reshape_size: f64,
    pub retouch: crate::Retouch,
    pub strength: f64,
    pub heal: bool,
    pub pixel_selection: bool,
    /// Lines around the selected pixels, in document coordinates.
    pub ants: Vec<Vec<f64>>,
    /// Name, width and height of each slice.
    pub slices: Vec<SliceRow>,
    pub measures: Vec<Measure>,
}

fn kind(node: &Node) -> &'static str {
    match node.holder {
        Some(flare_model::Holder::Slot { .. }) => return "placeholder",
        Some(flare_model::Holder::Sheet { .. }) => return "sticker sheet",
        None => {}
    }
    match &node.content {
        Content::Shape { geometry, .. } => match geometry {
            Geometry::Rect { .. } => "rectangle",
            Geometry::Ellipse { .. } => "ellipse",
            Geometry::Polygon { .. } => "polygon",
            Geometry::Star { .. } => "star",
            Geometry::Auto { .. } => "auto shape",
            Geometry::Path { .. } => "path",
        },
        Content::Text { .. } => "text",
        Content::Boolean { .. } => "combined",
        Content::Instance { .. } => "symbol",
        Content::Image { .. } => "image",
        Content::Bitmap { .. } => "bitmap",
        Content::Group { layer: true, .. } => "layer",
        Content::Group { .. } => "group",
    }
}

impl Session {
    /// Page names, with the master and symbol pages marked.
    fn page_names(&self) -> Vec<String> {
        self.document
            .page_list()
            .into_iter()
            .map(|(name, master, symbol)| match (master, symbol) {
                (true, _) => format!("{name} ★"),
                (_, true) => format!("◇ {name}"),
                _ => name,
            })
            .collect()
    }

    fn info(&self) -> Option<SelectionInfo> {
        let first = *self.selection.first()?;
        let node = self.document.node(first)?;
        let bounds = self.selection_bounds()?;
        let single = self.selection.len() == 1;
        let (mut width, mut height, mut angle) = (bounds.width(), bounds.height(), 0.0);
        if single {
            let [a, b, c, d, ..] = self.document.world_transform(first).as_coeffs();
            angle = b.atan2(a).to_degrees();
            if let Some(local) = node.local_box() {
                width = local.width() * a.hypot(b);
                height = local.height() * c.hypot(d);
            }
        }
        let geometry = match &node.content {
            Content::Shape { geometry, .. } => Some(geometry),
            _ => None,
        };
        // A group shows the paint of its first painted object.
        fn painted(node: &Node) -> Option<&Node> {
            if node.style().is_some() {
                return Some(node);
            }
            node.children().iter().find_map(|c| painted(c))
        }
        let style = painted(node).and_then(Node::style);
        let stroke = style.and_then(|s| s.stroke.as_ref());
        Some(SelectionInfo {
            count: self.selection.len(),
            kind: kind(node).into(),
            name: node.name.clone(),
            x: bounds.x0,
            y: bounds.y0,
            width,
            height,
            angle,
            opacity: node.opacity,
            radius: match geometry {
                Some(Geometry::Rect { radius, .. }) => Some(*radius),
                _ => None,
            },
            sides: match geometry {
                Some(Geometry::Polygon { sides, .. }) => Some(*sides),
                _ => None,
            },
            points: match geometry {
                Some(Geometry::Star { points, .. }) => Some(*points),
                _ => None,
            },
            inner: match geometry {
                Some(Geometry::Star { inner, .. }) => Some(*inner),
                _ => None,
            },
            auto: match geometry {
                Some(Geometry::Auto { shape, p, .. }) => Some((*shape, shape.usable(*p))),
                _ => None,
            },
            button: node.button.clone(),
            painted: style.is_some(),
            fill: style.and_then(|s| s.fill.clone()),
            stroke: stroke.map(|s| s.paint.clone()),
            stroke_width: stroke.map_or(0.0, |s| s.width),
            line: stroke.cloned(),
            blend: node.blend,
            effects: node.effects.clone(),
            style_id: node.style_id,
            has_mask: node.mask.is_some(),
            painting_mask: self.painting_mask(node.id),
            holder: node.holder,
            nine: match &node.content {
                Content::Image { image } => Some(image.nine.unwrap_or_default()),
                _ => None,
            },
            text: match &node.content {
                Content::Text { text, .. } => Some(text.clone()),
                _ => None,
            },
        })
    }

    fn rows(&self) -> Vec<LayerRow> {
        // The children are handed down: looking them up by number would search the whole
        // document once for every row.
        fn walk(
            s: &Session,
            selected: &HashSet<NodeId>,
            nodes: &[Arc<Node>],
            parent: Option<NodeId>,
            depth: usize,
            rows: &mut Vec<LayerRow>,
        ) {
            for (index, node) in nodes.iter().enumerate().rev() {
                let shape = match &node.content {
                    Content::Shape { style, .. } | Content::Boolean { style, .. } => {
                        node.outline().map(|o| (o, style))
                    }
                    _ => None,
                };
                let color = shape.as_ref().and_then(|(_, style)| {
                    let paint = style
                        .fill
                        .as_ref()
                        .or(style.stroke.as_ref().map(|s| &s.paint))?;
                    Some(paint.first_color().unwrap_or(Color([128, 128, 128, 255])))
                });
                let view_box = shape.as_ref().map(|(o, _)| {
                    let b = o.bounding_box();
                    [b.x0, b.y0, b.width(), b.height()]
                });
                rows.push(LayerRow {
                    id: node.id,
                    parent,
                    index,
                    depth,
                    name: node.name.clone(),
                    kind: kind(node).into(),
                    visible: node.visible,
                    locked: node.locked,
                    selected: selected.contains(&node.id),
                    active: s.layer == node.id,
                    outline: shape.map(|(o, _)| o.to_svg()),
                    view_box,
                    color,
                });
                walk(s, selected, node.children(), Some(node.id), depth + 1, rows);
            }
        }
        let mut rows = Vec::new();
        let selected = self.selection.iter().copied().collect();
        walk(self, &selected, &self.document.layers, None, 0, &mut rows);
        rows
    }

    fn edit_request(&mut self) -> Option<EditText> {
        let id = self.edit_text.take()?;
        let node = self.document.node(id)?;
        let Content::Text { text, style } = &node.content else {
            return None;
        };
        let color = match &style.fill {
            Some(Paint::Solid { color }) => *color,
            _ => Color::BLACK,
        };
        Some(EditText {
            id,
            spec: text.clone(),
            transform: self.document.world_transform(id).as_coeffs(),
            color,
        })
    }

    /// What the panels should show. A text edit request is reported once.
    pub fn state(&mut self) -> State {
        let dragging = self.drag.is_some();
        let edit_text = if dragging { None } else { self.edit_request() };
        let set = &self.settings;
        let stroke = set.style.stroke.as_ref();
        let (fill, stroke_paint, stroke_width) = match self.tool {
            Tool::Brush => (
                set.style.fill.clone(),
                Some(set.brush.paint.clone()),
                set.brush.width,
            ),
            Tool::Line | Tool::Pen | Tool::Pencil => (
                set.style.fill.clone(),
                Some(set.line.paint.clone()),
                set.line.width,
            ),
            _ => (
                set.style.fill.clone(),
                stroke.map(|s| s.paint.clone()),
                stroke.map_or(1.0, |s| s.width),
            ),
        };
        let (names, history_at) = self.history.labels();
        State {
            tool: self.tool,
            revision: self.revision,
            width: self.document.width,
            height: self.document.height,
            background: self.document.background,
            ppi: self.document.ppi,
            pages: self.page_names(),
            page: self.document.page_index(),
            master: self.document.master,
            states: self.document.state_count(),
            state: self.document.state_index(),
            delay: self.document.delay,
            onion: set.onion,
            symbols: self.document.symbols(),
            styles: self
                .document
                .styles
                .iter()
                .map(|s| (s.id, s.name.clone()))
                .collect(),
            selection: self.info(),
            fill,
            stroke: stroke_paint,
            stroke_width,
            layers: (!dragging).then(|| self.rows()),
            history: (!dragging).then_some(names),
            history_at,
            grid: set.grid,
            show_grid: set.show_grid,
            snap_grid: set.snap_grid,
            snap: set.snap,
            font: set.font.clone(),
            text_size: set.text_size,
            edit_text,
            dragging,
            brush_size: set.brush_size,
            brush_soft: set.brush.soft,
            auto_shape: set.auto,
            next_sides: set.sides,
            next_points: set.points,
            hardness: set.hardness,
            tolerance: set.tolerance,
            reshape_size: set.reshape_size,
            retouch: set.retouch,
            strength: set.strength,
            heal: set.heal,
            pixel_selection: self.pixels.is_some(),
            ants: self.ants(),
            slices: self
                .document
                .slices
                .iter()
                .map(|s| SliceRow {
                    name: s.name.clone(),
                    width: s.area.width(),
                    height: s.area.height(),
                    link: s.link.clone(),
                    alt: s.alt.clone(),
                    target: s.target.clone(),
                    over: s.over,
                    hotspot: s.hotspot,
                    optimize: s.optimize.clone(),
                })
                .collect(),
            measures: self.measures(),
        }
    }
}
