//! Editing: selection, tools, commands and undo. Every change to a document goes through a
//! [`Session`], which records it so it can be undone.

#![cfg_attr(test, allow(clippy::unwrap_used))]

mod commands;
mod cut;
mod distort;
mod history;
mod paths;
mod pixels;
mod retouch;
mod snap;
mod state;
#[cfg(test)]
mod tests;
mod tools;
mod transform;
mod tween;

pub use commands::{Align, Arrange, Command, Direction, Motion};
pub use history::History;
pub use pixels::{MAX_PAINT, PixelSelection};
pub use retouch::Retouch;
pub use state::{EditText, LayerRow, Measure, SelectionInfo, State};
pub use tools::{Modifiers, Tool};

use flare_model::kurbo::{Affine, Point, Rect};
use flare_model::{Color, Document, Node, NodeId, Paint, Stroke, Style};
use std::collections::HashSet;
use std::sync::Arc;

/// Copied objects, placed in document coordinates, with the pictures they show.
#[derive(Debug, Clone, Default)]
pub struct Clipboard {
    /// The objects, back to front.
    pub nodes: Vec<flare_model::Node>,
    /// Pictures by the number the objects use.
    pub images: std::collections::BTreeMap<u32, std::sync::Arc<flare_model::ImageAsset>>,
}

/// Most levels of groups and sublayers. Saved files are read with a nesting limit.
pub const MAX_DEPTH: usize = 24;

/// Settings used for new objects and for snapping.
#[derive(Debug, Clone)]
pub struct Settings {
    /// Which Auto Shape the tool draws.
    pub auto: flare_model::AutoShape,
    /// Fill and stroke of the next shape.
    pub style: Style,
    /// Stroke of the next line, pen or pencil path.
    pub line: Stroke,
    /// Stroke of the next brush path.
    pub brush: Stroke,
    /// Corner radius of the next rectangle.
    pub radius: f64,
    /// Sides of the next polygon.
    pub sides: u32,
    /// Points of the next star.
    pub points: u32,
    /// Inner radius of the next star.
    pub inner: f64,
    /// Font of the next text.
    pub font: String,
    /// Size of the next text.
    pub text_size: f64,
    /// Width of the paint brush and eraser.
    pub brush_size: f64,
    /// Across the area the reshape tool moves, in document units.
    pub reshape_size: f64,
    /// What the retouch brush does.
    pub retouch: Retouch,
    /// How strongly it does it, 0 to 1.
    pub strength: f64,
    /// Whether cloning takes only detail, keeping the colors around the destination.
    pub heal: bool,
    /// Show the previous state faintly.
    pub onion: bool,
    /// Sharpness of the brush edge, 0 to 1.
    pub hardness: f64,
    /// How different a color the fill and magic wand accept, 0 to 255.
    pub tolerance: u8,
    /// Grid spacing in document pixels.
    pub grid: f64,
    /// Draw the grid.
    pub show_grid: bool,
    /// Snap to the grid.
    pub snap_grid: bool,
    /// Snap to guides, the canvas and other objects.
    pub snap: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let stroke = |width| Stroke::new(Paint::solid(Color::BLACK), width);
        Settings {
            auto: flare_model::AutoShape::default(),
            style: Style {
                fill: Some(Paint::solid(Color([74, 144, 226, 255]))),
                stroke: None,
            },
            line: stroke(2.0),
            brush: stroke(8.0),
            radius: 0.0,
            sides: 6,
            points: 5,
            inner: 0.45,
            font: "Helvetica Neue".into(),
            text_size: 32.0,
            brush_size: 20.0,
            reshape_size: 80.0,
            retouch: Retouch::default(),
            strength: 0.5,
            heal: false,
            onion: false,
            hardness: 0.8,
            tolerance: 32,
            grid: 10.0,
            show_grid: false,
            snap_grid: false,
            snap: true,
        }
    }
}

/// One open document with its selection, tool and history.
pub struct Session {
    pub(crate) document: Document,
    pub(crate) history: History,
    pub(crate) selection: Vec<NodeId>,
    /// The group being edited from inside.
    pub(crate) scope: Option<NodeId>,
    pub(crate) layer: NodeId,
    pub(crate) tool: Tool,
    pub(crate) settings: Settings,
    pub(crate) drag: Option<tools::Drag>,
    /// The path the pen is still adding to.
    pub(crate) pen: Option<NodeId>,
    /// The selected anchor of the selected path.
    pub(crate) anchor: Option<(usize, usize)>,
    /// Guides shown while snapping.
    pub(crate) snapped: Vec<(bool, f64)>,
    /// The node whose mask the paint tools work on.
    pub(crate) mask_edit: Option<NodeId>,
    /// Where cloning copies from: the point picked, and the distance to it once painting has
    /// started, both in document units.
    pub(crate) clone_from: Option<(flare_model::kurbo::Point, Option<flare_model::kurbo::Vec2>)>,
    pub(crate) distorting: Option<distort::Distortion>,
    /// Counts committed changes, to tell when there is something new to save.
    pub(crate) revision: u64,
    /// A text object the interface should start editing.
    pub(crate) edit_text: Option<NodeId>,
    /// The selected area of a bitmap.
    pub(crate) pixels: Option<pixels::PixelSelection>,
    /// The brush stroke being painted.
    pub(crate) stroke: Option<pixels::Stroke>,
    /// What was last copied.
    pub(crate) clipboard: Clipboard,
    /// Corners of the polygon lasso so far, in document coordinates.
    pub(crate) polygon: Vec<Point>,
    /// The eraser is painting a picture's mask for this stroke only.
    pub(crate) erasing: bool,
}

impl Session {
    /// Starts editing a document.
    pub fn new(document: Document) -> Self {
        let layer = document.layers.last().map_or(0, |l| l.id);
        Session {
            document,
            history: History::default(),
            selection: Vec::new(),
            scope: None,
            layer,
            tool: Tool::Select,
            settings: Settings::default(),
            drag: None,
            pen: None,
            anchor: None,
            snapped: Vec::new(),
            mask_edit: None,
            clone_from: None,
            distorting: None,
            revision: 0,
            edit_text: None,
            pixels: None,
            stroke: None,
            clipboard: Clipboard::default(),
            polygon: Vec::new(),
            erasing: false,
        }
    }

    /// The document as it now is.
    pub fn document(&self) -> &Document {
        &self.document
    }

    /// The document, for filling in things that are not edits, such as measured text sizes.
    pub fn document_mut(&mut self) -> &mut Document {
        &mut self.document
    }

    /// Selected nodes.
    pub fn selection(&self) -> &[NodeId] {
        &self.selection
    }

    /// The current tool.
    pub fn tool(&self) -> Tool {
        self.tool
    }

    /// Settings for new objects.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Increases with every change.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Box around the whole selection.
    pub fn selection_bounds(&self) -> Option<Rect> {
        // One walk for the whole selection, not a search for each thing in it.
        fn walk(
            nodes: &[Arc<Node>],
            above: Affine,
            selected: &HashSet<NodeId>,
            found: &mut Option<Rect>,
        ) {
            for node in nodes {
                if selected.contains(&node.id)
                    && let Some(b) = node.bounds(above)
                {
                    *found = Some(found.map_or(b, |a| a.union(b)));
                }
                walk(node.children(), above * node.transform, selected, found);
            }
        }
        if let &[only] = self.selection.as_slice() {
            return self.document.world_bounds(only);
        }
        let selected = self.selection.iter().copied().collect();
        let mut found = None;
        walk(
            &self.document.layers,
            Affine::IDENTITY,
            &selected,
            &mut found,
        );
        found
    }

    /// The front-most selectable node at a point.
    pub(crate) fn hit(&self, point: Point, tolerance: f64) -> Option<NodeId> {
        self.document
            .hit(point, tolerance, self.scope)
            .or_else(|| self.holder_hit(point))
    }

    /// The group or layer that new objects go into.
    pub(crate) fn target(&mut self) -> NodeId {
        if let Some(scope) = self.scope.filter(|&s| self.document.node(s).is_some()) {
            return scope;
        }
        if self.document.node(self.layer).is_none() {
            self.layer = self.document.layers.last().map_or(0, |l| l.id);
        }
        self.layer
    }

    /// Records the document as it was before a change.
    pub(crate) fn commit(&mut self, label: &str, before: Document, selection: Vec<NodeId>) {
        self.document.relink();
        self.history.push(label, before, selection);
        self.revision += 1;
    }

    /// Runs a change and records it if it did anything.
    pub(crate) fn edit(&mut self, label: &str, change: impl FnOnce(&mut Self) -> bool) {
        let before = self.document.clone();
        let selection = self.selection.clone();
        if change(self) {
            self.commit(label, before, selection);
        }
    }

    /// Drops selection entries that no longer exist.
    pub(crate) fn prune(&mut self) {
        let document = &self.document;
        self.selection.retain(|&id| document.node(id).is_some());
        self.scope = self.scope.filter(|&s| document.node(s).is_some());
        self.pen = self.pen.filter(|&s| document.node(s).is_some());
        self.anchor = None;
    }

    /// Where the history stands, for joining or undoing what follows.
    pub fn mark(&self) -> usize {
        self.history.len()
    }

    /// Makes all changes since `mark` one step to undo.
    pub fn join_steps(&mut self, label: &str, mark: usize) {
        self.history.join(label, mark);
    }

    /// Takes back all changes since `mark`, leaving nothing to redo.
    pub fn roll_back(&mut self, mark: usize) {
        while self.history.len() > mark {
            self.undo();
        }
        self.history.forget_undone();
    }

    /// Records the command that made the latest step, for saving steps as a script.
    pub fn record(&mut self, mark: usize, command: &str) {
        if self.history.len() > mark {
            self.history.script_last(command.into());
        }
    }

    /// The last `count` steps as a script; steps no command made are noted in comments.
    pub fn script(&self, count: usize) -> String {
        self.history
            .scripts(count)
            .into_iter()
            .map(|(label, command)| match command {
                Some(command) => format!("flare.run({command});\n"),
                None => {
                    format!("// {label}: not recorded (done with the pointer or by a script)\n")
                }
            })
            .collect()
    }

    /// Takes on another drawing as one step, such as what a script made of this one.
    pub fn replace_document(&mut self, label: &str, document: Document, selection: Vec<NodeId>) {
        self.cancel();
        let before = std::mem::replace(&mut self.document, document);
        let selected = std::mem::replace(&mut self.selection, selection);
        self.commit(label, before, selected);
        self.pixels = None;
        self.prune();
    }

    /// Goes back one change.
    pub fn undo(&mut self) {
        self.cancel();
        if let Some(selection) = self.history.undo(&mut self.document, &self.selection) {
            self.selection = selection;
            self.pen = None;
            self.revision += 1;
            self.prune();
        }
    }

    /// Repeats an undone change.
    pub fn redo(&mut self) {
        self.cancel();
        if let Some(selection) = self.history.redo(&mut self.document, &self.selection) {
            self.selection = selection;
            self.pen = None;
            self.revision += 1;
            self.prune();
        }
    }
}
