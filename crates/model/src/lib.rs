//! The document: objects that stay editable. It knows nothing about drawing or the interface.
//!
//! A document is a list of layers. Layers and groups hold nodes. Nodes are shared between
//! versions of a document (`Arc`), so keeping every past version for undo is cheap.

#![cfg_attr(test, allow(clippy::unwrap_used))]

mod autoshape;
mod boolean;
mod brush;
mod find;
mod geometry;
mod gradient;
mod holder;
mod library;
mod mask;
mod node;
mod optimize;
mod pages;
mod raster;
mod recolor;
mod runs;
pub mod sample;
mod scale;
mod states;
mod style;

pub use autoshape::{AUTO_SHAPES, AutoShape};
pub use boolean::{BoolOp, Cache, combine_paths};
pub use brush::{Brush, PRESETS, Stamp, Tip, apply_preset};
pub use find::{Search, SearchKind};
pub use geometry::{Anchor, Geometry, Path, SubPath};
pub use gradient::GradientShape;
pub use holder::{Fit, Holder, SheetLayout, SlotShape};
pub use kurbo;
pub use library::{SavedStyle, Shown};
pub use mask::{Mask, PaintLayer};
pub use node::{
    Content, ImageSpec, Link, Node, Original, Smoothing, TextAlign, TextOptions, TextSpec, Vertical,
};
pub use optimize::{Optimize, Transparency};
pub use pages::Page;
pub use raster::{Raster, TILE};
pub use recolor::{Hsl, MOST_FAMILIES, families, hsl, same_family, shade};
pub use runs::{RunStyle, TextRun};
pub use states::{Frame, MAX_STATES};
pub use style::{
    Blend, Cap, Color, Effect, GradientStop, Join, Paint, Stroke, StrokeAlign, Style, Tones,
};
pub use style::{Inner, arrow_size, bevel_sides, surround};
pub use style::{TEXTURE_SIDE, Texture, TextureKind};

use kurbo::{Affine, Point, Rect};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Identifies a node within one document.
pub type NodeId = u64;

/// Largest canvas side in pixels.
pub const MAX_SIZE: f64 = 100_000.0;

/// A ruler guide.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Guide {
    /// A vertical line at x, or else a horizontal line at y.
    pub vertical: bool,
    /// Position in document pixels.
    pub position: f64,
}

/// A named part of the canvas that is exported as its own picture, or, as a hotspot, only
/// clicked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Slice {
    /// Its file name, without the ending.
    pub name: String,
    /// The part of the canvas.
    pub area: Rect,
    /// Where clicking it leads in an HTML prototype: a page name or an address.
    #[serde(default)]
    pub link: String,
    /// Its own export settings; the ones chosen at export time if absent.
    #[serde(default)]
    pub optimize: Option<Optimize>,
    /// An area to click that does not cut the picture.
    #[serde(default)]
    pub hotspot: bool,
    /// Words for people who cannot see the picture.
    #[serde(default)]
    pub alt: String,
    /// Where the link opens, such as "_blank".
    #[serde(default)]
    pub target: String,
    /// The state whose picture shows while the pointer is over it (a rollover), from 0.
    #[serde(default)]
    pub over: Option<u32>,
}

/// The bytes of a placed picture, exactly as they were imported.
#[derive(Debug)]
pub struct ImageAsset {
    /// The original file.
    pub bytes: Vec<u8>,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// Decoded straight RGBA, `width * height * 4` bytes.
    pub rgba: Vec<u8>,
}

/// A canvas and everything on it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Document {
    /// Canvas width in pixels.
    pub width: f64,
    /// Canvas height in pixels.
    pub height: f64,
    /// Canvas color; may be transparent.
    pub background: Color,
    /// Layers, back to front. Each is a group.
    pub layers: Vec<Arc<Node>>,
    /// Ruler guides.
    #[serde(default)]
    pub guides: Vec<Guide>,
    /// Pixels to an inch, for showing sizes in physical units.
    #[serde(default = "default_ppi")]
    pub ppi: f64,
    next_id: NodeId,
    /// Name of the current page.
    #[serde(default = "first_name")]
    pub page_name: String,
    /// The current page is the master.
    #[serde(default)]
    pub master: bool,
    /// The pages not being worked on, in order.
    #[serde(default)]
    others: Vec<Page>,
    /// The states of the current page not being worked on, in order.
    #[serde(default)]
    states: Vec<Frame>,
    /// Where the current state belongs among them.
    #[serde(default)]
    state: usize,
    /// How long the current state shows, in milliseconds.
    #[serde(default = "states::default_delay")]
    pub delay: u32,
    /// Where the current page belongs among them.
    #[serde(default)]
    page: usize,
    /// Set when the current page is the inside of a symbol.
    #[serde(default)]
    pub symbol: Option<u32>,
    /// Looks saved under names.
    #[serde(default)]
    pub styles: Vec<SavedStyle>,
    /// Export slices of the current page.
    #[serde(default)]
    pub slices: Vec<Slice>,
    /// Placed pictures by number. Saved beside the description, not inside it.
    #[serde(skip)]
    pub images: BTreeMap<u32, Arc<ImageAsset>>,
}

/// The resolution of screen drawings.
pub fn default_ppi() -> f64 {
    96.0
}

/// Keeps a resolution in a range that can be divided by.
pub fn usable_ppi(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(1.0, 10_000.0)
    } else {
        default_ppi()
    }
}

fn first_name() -> String {
    "Page 1".into()
}

/// Keeps a canvas side between 1 and `MAX_SIZE`.
pub fn usable_size(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(1.0, MAX_SIZE)
    } else {
        1.0
    }
}

impl Document {
    /// A white canvas with one empty layer.
    pub fn new(width: f64, height: f64) -> Self {
        let mut document = Document {
            width: usable_size(width),
            height: usable_size(height),
            background: Color::WHITE,
            layers: Vec::new(),
            guides: Vec::new(),
            ppi: default_ppi(),
            next_id: 1,
            page_name: first_name(),
            master: false,
            others: Vec::new(),
            states: Vec::new(),
            state: 0,
            delay: states::default_delay(),
            page: 0,
            symbol: None,
            styles: Vec::new(),
            slices: Vec::new(),
            images: BTreeMap::new(),
        };
        let layer = document.new_node("Layer 1", Content::layer(Vec::new()));
        document.layers.push(Arc::new(layer));
        document
    }

    /// The canvas rectangle, with its top left at the origin.
    pub fn canvas(&self) -> Rect {
        Rect::new(0.0, 0.0, self.width, self.height)
    }

    /// Reserves a new node number.
    pub fn take_id(&mut self) -> NodeId {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    /// A node with a fresh number; it is not yet part of the document.
    pub fn new_node(&mut self, name: &str, content: Content) -> Node {
        Node::new(self.take_id(), name, content)
    }

    /// Stores a picture and returns its number.
    pub fn add_image(&mut self, asset: ImageAsset) -> u32 {
        let id = self.images.keys().next_back().map_or(1, |k| k + 1);
        self.images.insert(id, Arc::new(asset));
        id
    }

    /// Finds a node anywhere in the document.
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        fn find(nodes: &[Arc<Node>], id: NodeId) -> Option<&Node> {
            nodes.iter().find_map(|n| {
                if n.id == id {
                    Some(n.as_ref())
                } else {
                    find(n.children(), id)
                }
            })
        }
        find(&self.layers, id)
    }

    /// The numbers from a layer down to the node, ending with the node itself.
    pub fn path_to(&self, id: NodeId) -> Option<Vec<NodeId>> {
        // The trail is written on the way back, so that the search itself allocates nothing.
        fn find(nodes: &[Arc<Node>], id: NodeId, trail: &mut Vec<NodeId>) -> bool {
            nodes.iter().any(|node| {
                let found = node.id == id || find(node.children(), id, trail);
                if found {
                    trail.push(node.id);
                }
                found
            })
        }
        let mut trail = Vec::new();
        find(&self.layers, id, &mut trail).then(|| {
            trail.reverse();
            trail
        })
    }

    /// The group holding a node; `None` for a layer at the top or an unknown node.
    pub fn parent_of(&self, id: NodeId) -> Option<NodeId> {
        let path = self.path_to(id)?;
        path.len().checked_sub(2).map(|i| path[i])
    }

    /// The transform from a node's parent into the document.
    pub fn parent_transform(&self, id: NodeId) -> Affine {
        // One search, multiplying from the top down once the node is found.
        fn find<'a>(nodes: &'a [Arc<Node>], id: NodeId, above: &mut Vec<&'a Node>) -> bool {
            nodes.iter().any(|node| {
                if node.id == id {
                    return true;
                }
                let found = find(node.children(), id, above);
                if found {
                    above.push(node);
                }
                found
            })
        }
        let mut above = Vec::new();
        find(&self.layers, id, &mut above);
        above
            .iter()
            .rev()
            .fold(Affine::IDENTITY, |t, n| t * n.transform)
    }

    /// The transform from a node's own coordinates into the document.
    pub fn world_transform(&self, id: NodeId) -> Affine {
        self.parent_transform(id) * self.node(id).map_or(Affine::IDENTITY, |n| n.transform)
    }

    /// Box around a node in document coordinates, without stroke.
    pub fn world_bounds(&self, id: NodeId) -> Option<Rect> {
        self.node(id)?.bounds(self.parent_transform(id))
    }

    /// Changes one node in place. Returns false if there is no such node.
    pub fn update(&mut self, id: NodeId, change: impl FnOnce(&mut Node)) -> bool {
        let Some(path) = self.path_to(id) else {
            return false;
        };
        let mut nodes = &mut self.layers;
        for (depth, step) in path.iter().enumerate() {
            let Some(at) = nodes.iter().position(|n| n.id == *step) else {
                return false;
            };
            let node = Arc::make_mut(&mut nodes[at]);
            node.invalidate();
            if depth + 1 == path.len() {
                change(node);
                node.invalidate();
                return true;
            }
            let Some(children) = node.children_mut() else {
                return false;
            };
            nodes = children;
        }
        false
    }

    /// The list of children of a group, or the layers for `None`.
    pub fn children_mut(&mut self, parent: Option<NodeId>) -> Option<&mut Vec<Arc<Node>>> {
        let Some(parent) = parent else {
            return Some(&mut self.layers);
        };
        let path = self.path_to(parent)?;
        let mut nodes = &mut self.layers;
        for step in path {
            let at = nodes.iter().position(|n| n.id == step)?;
            let node = Arc::make_mut(&mut nodes[at]);
            node.invalidate();
            nodes = node.children_mut()?;
        }
        Some(nodes)
    }

    /// The children of a group, or the layers for `None`.
    pub fn children(&self, parent: Option<NodeId>) -> &[Arc<Node>] {
        match parent {
            None => &self.layers,
            Some(id) => self.node(id).map_or(&[], Node::children),
        }
    }

    /// Takes a node out of the document.
    pub fn remove(&mut self, id: NodeId) -> Option<Arc<Node>> {
        let parent = self.parent_of(id);
        let list = self.children_mut(parent)?;
        let at = list.iter().position(|n| n.id == id)?;
        Some(list.remove(at))
    }

    /// Puts a node into a group (or the layer list) at `index`, or at the front.
    pub fn insert(
        &mut self,
        parent: Option<NodeId>,
        index: Option<usize>,
        node: Arc<Node>,
    ) -> bool {
        let Some(list) = self.children_mut(parent) else {
            return false;
        };
        let at = index.unwrap_or(list.len()).min(list.len());
        list.insert(at, node);
        true
    }

    /// A copy of a node with fresh numbers throughout.
    pub fn duplicate(&mut self, node: &Node) -> Node {
        let mut copy = node.clone();
        copy.id = self.take_id();
        if let Some(children) = copy.children_mut() {
            for child in children {
                let fresh = self.duplicate(child);
                *child = Arc::new(fresh);
            }
        }
        copy
    }

    /// True if the node and everything above it is visible and unlocked.
    pub fn is_editable(&self, id: NodeId) -> bool {
        self.path_to(id).is_some_and(|path| {
            path.iter()
                .filter_map(|&p| self.node(p))
                .all(|n| n.visible && !n.locked)
        })
    }

    /// The front-most editable node directly inside `scope` (or inside any layer) that is under
    /// the point. A group is returned as a whole.
    pub fn hit(&self, point: Point, tolerance: f64, scope: Option<NodeId>) -> Option<NodeId> {
        let front = |nodes: &[Arc<Node>], to_world: Affine| {
            nodes
                .iter()
                .rev()
                .filter(|n| n.visible && !n.locked)
                .find(|n| n.hit(point, tolerance, to_world))
                .map(|n| n.id)
        };
        match scope {
            Some(group) => front(self.children(Some(group)), self.world_transform(group)),
            None => self
                .layers
                .iter()
                .rev()
                .filter(|l| l.visible && !l.locked)
                .find_map(|l| front(l.children(), l.transform)),
        }
    }

    /// Checks numbering after loading, so that new nodes never reuse a number.
    pub fn repair(&mut self) {
        fn highest(nodes: &[Arc<Node>]) -> NodeId {
            nodes
                .iter()
                .map(|n| n.id.max(highest(n.children())))
                .max()
                .unwrap_or(0)
        }
        let top = self
            .every_layers_mut()
            .map(|layers| highest(layers))
            .max()
            .unwrap_or(0);
        self.next_id = self.next_id.max(top + 1);
        self.every_layers_mut().for_each(|layers| {
            repair_masks(layers);
            layers.retain(|l| matches!(l.content, Content::Group { .. }));
        });
        self.state = self.state.min(self.states.len());
        for page in &mut self.others {
            page.state = page.state.min(page.states.len());
        }
        for page in &mut self.others {
            page.width = usable_size(page.width);
            page.height = usable_size(page.height);
        }
        self.page = self.page.min(self.others.len());
        self.relink();
        self.width = usable_size(self.width);
        self.height = usable_size(self.height);
        // Only groups can be layers.
        self.layers
            .retain(|l| matches!(l.content, Content::Group { .. }));
        if self.layers.is_empty() {
            let layer = self.new_node("Layer 1", Content::layer(Vec::new()));
            self.layers.push(Arc::new(layer));
        }
    }
}

fn repair_masks(nodes: &mut [Arc<Node>]) {
    for node in nodes {
        let node = Arc::make_mut(node);
        if let Some(mask) = &mut node.mask {
            mask.repair();
        }
        if let Some(paint) = &mut node.paint {
            paint.repair();
        }
        if let Some(children) = node.children_mut() {
            repair_masks(children);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Vec2;

    fn square(document: &mut Document, x: f64) -> NodeId {
        let geometry = Geometry::Rect {
            width: 10.0,
            height: 10.0,
            radius: 0.0,
        };
        let style = Style {
            fill: Some(Paint::solid(Color::BLACK)),
            stroke: None,
        };
        let mut node = document.new_node("Square", Content::shape(geometry, style));
        node.transform = Affine::translate((x, 0.0));
        let id = node.id;
        let layer = document.layers[0].id;
        document.insert(Some(layer), None, Arc::new(node));
        id
    }

    #[test]
    fn finds_changes_and_removes_nodes() {
        let mut d = Document::new(100.0, 100.0);
        let id = square(&mut d, 5.0);
        let before = d.clone();
        assert!(d.update(id, |n| n.transform =
            n.transform.then_translate(Vec2::new(1.0, 0.0))));
        assert_eq!(d.world_bounds(id), Some(Rect::new(6.0, 0.0, 16.0, 10.0)));
        assert_eq!(
            before.world_bounds(id),
            Some(Rect::new(5.0, 0.0, 15.0, 10.0)),
            "old version untouched"
        );
        assert!(d.remove(id).is_some());
        assert!(d.node(id).is_none());
    }

    #[test]
    fn hit_prefers_the_front_and_respects_locks() {
        let mut d = Document::new(100.0, 100.0);
        let back = square(&mut d, 0.0);
        let front = square(&mut d, 5.0);
        assert_eq!(d.hit(Point::new(7.0, 5.0), 1.0, None), Some(front));
        assert_eq!(d.hit(Point::new(2.0, 5.0), 1.0, None), Some(back));
        d.update(front, |n| n.locked = true);
        assert_eq!(d.hit(Point::new(7.0, 5.0), 1.0, None), Some(back));
        assert_eq!(d.hit(Point::new(50.0, 50.0), 1.0, None), None);
    }

    #[test]
    fn saved_description_loads_the_same() {
        let d = sample::scene(400.0, 300.0, 12);
        let text = serde_json::to_string(&d).unwrap();
        let back: Document = serde_json::from_str(&text).unwrap();
        assert_eq!(serde_json::to_string(&back).unwrap(), text);
    }

    #[test]
    fn duplicates_get_fresh_numbers() {
        let mut d = Document::new(10.0, 10.0);
        let layer = d.layers[0].clone();
        let copy = d.duplicate(&layer);
        assert_ne!(copy.id, layer.id);
    }
}
