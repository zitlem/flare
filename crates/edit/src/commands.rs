//! Everything the menus and panels can ask for. Changes to the document are recorded for undo.

use crate::transform::{apply_world, lift, translate};
use crate::{Clipboard, MAX_DEPTH, Session, Tool};
use flare_model::kurbo::{Affine, Point, Rect, Vec2};
use flare_model::{
    Blend, BoolOp, Cap, Color, Content, Document, Effect, Geometry, Guide, Join, Node, NodeId,
    Paint, Slice, Stroke, StrokeAlign, Style, TextAlign, usable_ppi, usable_size,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Which edge or center to line objects up on.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    /// Left edges.
    Left,
    /// Horizontal centers.
    Center,
    /// Right edges.
    Right,
    /// Top edges.
    Top,
    /// Vertical centers.
    Middle,
    /// Bottom edges.
    Bottom,
}

/// Where to move objects in the stacking order.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Arrange {
    /// In front of everything in the same layer or group.
    Front,
    /// One step forward.
    Forward,
    /// One step back.
    Backward,
    /// Behind everything.
    Back,
}

/// A request from the interface.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "cmd", rename_all = "camelCase", rename_all_fields = "camelCase")]
#[allow(missing_docs)]
pub enum Command {
    Undo,
    Redo,
    /// Undo or redo until this many changes are applied.
    GoTo {
        at: usize,
    },
    SetTool {
        tool: Tool,
    },
    Delete,
    SelectAll,
    Deselect,
    Duplicate,
    Copy,
    Cut,
    Paste,
    Group,
    Ungroup,
    /// Combines the selected shapes, keeping them editable.
    Combine {
        op: BoolOp,
    },
    /// Adds a clear bitmap the size of the canvas.
    NewBitmap,
    /// Gives the selected object a paintable mask.
    AddMask,
    RemoveMask,
    /// Whether the paint tools work on the selected object's mask.
    EditMask {
        on: bool,
    },
    SetPaint {
        size: Option<f64>,
        hardness: Option<f64>,
        tolerance: Option<u8>,
        reshape: Option<f64>,
        retouch: Option<crate::Retouch>,
        strength: Option<f64>,
        heal: Option<bool>,
    },
    /// Softens the edge of the pixel selection.
    Feather {
        radius: f64,
    },
    ClearPixelSelection,
    /// Flattens the selection into a bitmap. Needs drawing, so the caller carries it out.
    FlattenToBitmap,
    AddSlice {
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
    },
    /// A hotspot or slice the size of the selection.
    SliceSelection {
        hotspot: bool,
    },
    RenameSlice {
        index: usize,
        name: String,
    },
    /// Where a slice or hotspot leads when exported for the web, and how.
    LinkSlice {
        index: usize,
        link: Option<String>,
        alt: Option<String>,
        target: Option<String>,
        hotspot: Option<bool>,
        /// The state shown under the pointer; a negative number takes the rollover away.
        over: Option<i64>,
    },
    /// Turns the selection into a button symbol with Up, Over and Down states.
    MakeButton {
        name: String,
    },
    /// Where the selected button leads.
    SetButton {
        link: Option<String>,
        alt: Option<String>,
        target: Option<String>,
    },
    DeleteSlice {
        index: usize,
    },
    /// A slice's own export settings, or none.
    OptimizeSlice {
        index: usize,
        optimize: Option<flare_model::Optimize>,
    },
    /// Nine-slice borders of the selected pictures; all zero turns it off.
    SetNine {
        left: f64,
        top: f64,
        right: f64,
        bottom: f64,
    },
    /// Makes the selected text follow the selected path, which becomes part of it.
    AttachText,
    /// Takes text off its path and gives the path back.
    DetachText,
    /// Joins open paths, or closes a single one.
    Join,
    /// Slants the selection by angles in degrees.
    Skew {
        x: f64,
        y: f64,
    },
    /// Turns outlines into shapes of their own.
    OutlineStroke,
    /// Needs the fonts, so the caller carries it out with `convert_to_paths`.
    ConvertToPath,
    Arrange {
        to: Arrange,
    },
    Align {
        to: Align,
    },
    Distribute {
        vertical: bool,
    },
    Flip {
        vertical: bool,
    },
    Rotate {
        degrees: f64,
    },
    Nudge {
        dx: f64,
        dy: f64,
    },
    Escape,
    Enter,
    SetX {
        value: f64,
    },
    SetY {
        value: f64,
    },
    SetWidth {
        value: f64,
    },
    SetHeight {
        value: f64,
    },
    SetAngle {
        value: f64,
    },
    SetOpacity {
        value: f64,
    },
    SetRadius {
        value: f64,
    },
    SetSides {
        value: u32,
    },
    SetPoints {
        value: u32,
    },
    SetInner {
        value: f64,
    },
    SetFill {
        paint: Option<Paint>,
    },
    SetStroke {
        paint: Option<Paint>,
    },
    SetStrokeWidth {
        value: f64,
    },
    SetStrokeStyle {
        /// "solid", "dashed" or "dotted".
        pattern: Option<String>,
        cap: Option<Cap>,
        join: Option<Join>,
        align: Option<StrokeAlign>,
        start_arrow: Option<bool>,
        end_arrow: Option<bool>,
        /// "none", "grain", "chalk" or "canvas".
        texture: Option<String>,
        /// How strong the texture is, 0 to 1.
        amount: Option<f64>,
        /// How soft the edges are, 0 to 1.
        soft: Option<f64>,
        /// A brush preset as "Category/Name"; an empty one gives a plain line.
        brush: Option<String>,
    },
    /// Stamps a stored picture along the selected lines.
    HosePicture {
        image: u32,
    },
    /// Changes the selected Auto Shapes: their kind, or one of their settings.
    SetAuto {
        shape: Option<flare_model::AutoShape>,
        index: Option<usize>,
        value: Option<f64>,
    },
    /// Selects the next object on the page that holds what is looked for.
    FindNext {
        search: flare_model::Search,
    },
    /// Replaces everywhere, or within the selection.
    ReplaceAll {
        search: flare_model::Search,
        #[serde(default)]
        selection_only: bool,
    },
    /// The steps between the selected instances of one symbol.
    Tween {
        steps: u32,
        to_states: bool,
    },
    SetBlend {
        blend: Blend,
    },
    /// Styles some characters of the selected text apart from the rest; `clear` makes them
    /// follow the text's own style again.
    SetTextRun {
        start: usize,
        end: usize,
        #[serde(default)]
        clear: bool,
        font: Option<String>,
        weight: Option<u16>,
        italic: Option<bool>,
        size: Option<f64>,
        color: Option<Color>,
        underline: Option<bool>,
        kern: Option<f64>,
    },
    SetEffects {
        effects: Vec<Effect>,
    },
    SetText {
        id: Option<NodeId>,
        text: Option<String>,
        font: Option<String>,
        weight: Option<u16>,
        italic: Option<bool>,
        size: Option<f64>,
        line_height: Option<f64>,
        spacing: Option<f64>,
        align: Option<TextAlign>,
        underline: Option<bool>,
        kerning: Option<bool>,
        /// Line distance in pixels; 0 goes back to the multiple of the size.
        leading: Option<f64>,
        vertical: Option<flare_model::Vertical>,
        smoothing: Option<flare_model::Smoothing>,
    },
    AddLayer,
    AddSublayer,
    AddPage,
    /// Copies the current state after itself and goes to the copy.
    AddState,
    DeleteState,
    GoToState {
        index: usize,
    },
    /// How long the current state shows, in milliseconds.
    SetStateDelay {
        ms: u32,
    },
    SetOnion {
        on: bool,
    },
    DuplicatePage,
    DeletePage,
    GoToPage {
        index: usize,
    },
    RenamePage {
        name: String,
    },
    SetMaster {
        value: bool,
    },
    /// Groups the selection with the front object cutting out the rest.
    MakeMask,
    /// Turns the selection into a symbol and leaves an instance in its place.
    MakeSymbol {
        name: String,
    },
    PlaceSymbol {
        symbol: u32,
    },
    SaveStyle {
        name: String,
    },
    ApplyStyle {
        id: u32,
    },
    RedefineStyle {
        id: u32,
    },
    DeleteStyle {
        id: u32,
    },
    Select {
        id: NodeId,
        add: bool,
    },
    Rename {
        id: NodeId,
        name: String,
    },
    SetVisible {
        id: NodeId,
        value: bool,
    },
    SetLocked {
        id: NodeId,
        value: bool,
    },
    /// Moves a node into a layer or group (or the layer list) at a position counted from the back.
    MoveNode {
        id: NodeId,
        parent: Option<NodeId>,
        index: usize,
    },
    DeleteNode {
        id: NodeId,
    },
    SetCanvas {
        width: f64,
        height: f64,
        /// The part of the drawing that stays put, each 0, 0.5 or 1; the top left if absent.
        #[serde(default)]
        anchor: Option<[f64; 2]>,
        #[serde(default)]
        all_pages: bool,
        /// Pixels to an inch.
        ppi: Option<f64>,
    },
    /// Makes the whole drawing larger or smaller.
    ImageSize {
        width: f64,
        height: f64,
        #[serde(default)]
        all_pages: bool,
        /// Pixels to an inch.
        ppi: Option<f64>,
    },
    SetBackground {
        color: Color,
    },
    TrimCanvas,
    AddGuide {
        vertical: bool,
        position: f64,
    },
    ClearGuides,
    SetSettings {
        auto_shape: Option<flare_model::AutoShape>,
        grid: Option<f64>,
        show_grid: Option<bool>,
        snap_grid: Option<bool>,
        snap: Option<bool>,
    },
}

impl Session {
    /// Selects the first match after the selected object, going round to the start.
    fn find_next(&mut self, search: &flare_model::Search) {
        fn collect(nodes: &[Arc<Node>], search: &flare_model::Search, out: &mut Vec<NodeId>) {
            for node in nodes.iter().filter(|n| n.visible && !n.locked) {
                if search.matches(node) {
                    out.push(node.id);
                }
                collect(node.children(), search, out);
            }
        }
        let mut order = Vec::new();
        fn every(nodes: &[Arc<Node>], out: &mut Vec<NodeId>) {
            for node in nodes {
                out.push(node.id);
                every(node.children(), out);
            }
        }
        every(&self.document.layers, &mut order);
        let mut found = Vec::new();
        collect(&self.document.layers, search, &mut found);
        let place = |id: &NodeId| order.iter().position(|o| o == id);
        let after = self.selection.first().and_then(place);
        let next = found
            .iter()
            .find(|id| place(id) > after)
            .or_else(|| found.first());
        self.selection = next.copied().into_iter().collect();
        self.scope = next
            .and_then(|&id| self.document.parent_of(id))
            .filter(|p| !self.document.layers.iter().any(|l| l.id == *p));
    }
}

fn renumber(node: &mut Node, numbers: &std::collections::BTreeMap<u32, u32>) {
    let new = |old: u32| numbers.get(&old).copied().unwrap_or(old);
    if let Content::Image { image } = &mut node.content {
        image.image = new(image.image);
    }
    if let Some(style) = node.style_mut() {
        if let Some(picture) = style
            .stroke
            .as_mut()
            .and_then(|s| s.tip.as_mut()?.picture.as_mut())
        {
            *picture = new(*picture);
        }
        for paint in [
            style.fill.as_mut(),
            style.stroke.as_mut().map(|s| &mut s.paint),
        ] {
            if let Some(Paint::Pattern { image, .. }) = paint {
                *image = new(*image);
            }
        }
    }
    for child in node.children_mut().into_iter().flatten() {
        renumber(Arc::make_mut(child), numbers);
    }
}

/// Levels of nodes from this one down.
fn depth(node: &Node) -> usize {
    1 + node.children().iter().map(|c| depth(c)).max().unwrap_or(0)
}

/// Keeps a typed-in number within what drawing and saving can handle.
fn sane(value: f64) -> f64 {
    if value.is_finite() {
        value.clamp(-1e7, 1e7)
    } else {
        0.0
    }
}

/// The first node, at or below this one, that has paint.
fn painted(node: &Node) -> Option<&Node> {
    if node.style().is_some() {
        return Some(node);
    }
    node.children().iter().find_map(|c| painted(c))
}

/// Every node in `ids` and below them.
fn with_descendants(document: &Document, ids: &[NodeId]) -> Vec<NodeId> {
    fn walk(node: &Node, out: &mut Vec<NodeId>) {
        out.push(node.id);
        node.children().iter().for_each(|c| walk(c, out));
    }
    let mut out = Vec::new();
    for &id in ids {
        if let Some(node) = document.node(id) {
            walk(node, &mut out);
        }
    }
    out
}

impl Session {
    /// Carries out a request.
    pub fn run(&mut self, command: Command) {
        match command {
            Command::Undo => self.undo(),
            Command::Redo => self.redo(),
            Command::GoTo { at } => {
                while self.history.labels().1 > at {
                    self.undo();
                }
                while self.history.labels().1 < at.min(self.history.labels().0.len()) {
                    self.redo();
                }
            }
            Command::SetTool { tool } => self.set_tool(tool),
            Command::Delete => {
                // With pixels selected, Delete clears them rather than the object.
                if !self.clear_pixels() {
                    self.delete();
                }
            }
            Command::SelectAll => self.select_all(),
            Command::Deselect => self.selection.clear(),
            Command::Duplicate => self.edit("Duplicate", |s| {
                s.duplicate_selection(Vec2::new(10.0, 10.0))
            }),
            Command::Copy => self.copy(),
            Command::Cut => {
                self.copy();
                self.delete();
            }
            Command::Paste => self.paste(),
            Command::Group => self.group(None),
            Command::MakeMask => self.make_mask(),
            Command::MakeSymbol { name } => self.make_symbol(&name),
            Command::PlaceSymbol { symbol } => self.place_symbol(symbol),
            Command::SaveStyle { name } => self.edit("Save style", |s| {
                let Some(node) = s
                    .selection
                    .first()
                    .and_then(|&id| s.document.node(id))
                    .cloned()
                else {
                    return false;
                };
                let style = s.document.save_style(&name, &node);
                s.document.apply_style(style, node.id)
            }),
            Command::ApplyStyle { id } => self.edit("Apply style", |s| {
                let mut changed = false;
                for node in s.selection.clone() {
                    changed |= s.document.apply_style(id, node);
                }
                changed
            }),
            Command::RedefineStyle { id } => self.edit("Redefine style", |s| {
                let node = s
                    .selection
                    .first()
                    .and_then(|&n| s.document.node(n))
                    .cloned();
                node.is_some_and(|node| s.document.redefine_style(id, &node))
            }),
            Command::DeleteStyle { id } => {
                self.edit("Delete style", |s| s.document.delete_style(id))
            }
            Command::Combine { op } => self.group(Some(op)),
            Command::OutlineStroke => self.outline_stroke(),
            Command::Join => self.join(),
            Command::AttachText => self.attach_text(),
            Command::DetachText => self.detach_text(),
            Command::AddSlice { x0, y0, x1, y1 } => self.edit("Add slice", |s| {
                let area = Rect::from_points((sane(x0), sane(y0)), (sane(x1), sane(y1)))
                    .intersect(s.document.canvas())
                    .round();
                if area.width() < 1.0 || area.height() < 1.0 {
                    return false;
                }
                let name = format!("slice-{}", s.document.slices.len() + 1);
                s.document.slices.push(Slice {
                    name,
                    area,
                    link: String::new(),
                    optimize: None,
                    hotspot: false,
                    alt: String::new(),
                    target: String::new(),
                    over: None,
                });
                true
            }),
            Command::RenameSlice { index, name } => self.edit("Rename slice", |s| {
                let slice = s
                    .document
                    .slices
                    .get_mut(index)
                    .filter(|_| !name.is_empty());
                slice.map(|slice| slice.name = name).is_some()
            }),
            Command::LinkSlice {
                index,
                link,
                alt,
                target,
                hotspot,
                over,
            } => self.edit("Link slice", |s| {
                let Some(slice) = s.document.slices.get_mut(index) else {
                    return false;
                };
                let before = slice.clone();
                let tidy = |v: String| v.trim().chars().take(2000).collect::<String>();
                slice.link = link.map_or(before.link.clone(), tidy);
                slice.alt = alt.map_or(before.alt.clone(), tidy);
                slice.target = target.map_or(before.target.clone(), tidy);
                slice.hotspot = hotspot.unwrap_or(slice.hotspot);
                if let Some(v) = over {
                    slice.over = u32::try_from(v).ok().filter(|&v| v < 200);
                }
                *slice != before
            }),
            Command::SliceSelection { hotspot } => {
                let bounds = self.selection_bounds();
                self.edit("Add slice", |s| {
                    let Some(area) = bounds.map(|b| b.intersect(s.document.canvas()).round())
                    else {
                        return false;
                    };
                    if area.width() < 1.0 || area.height() < 1.0 {
                        return false;
                    }
                    let kind = if hotspot { "hotspot" } else { "slice" };
                    let name = format!("{kind}-{}", s.document.slices.len() + 1);
                    s.document.slices.push(Slice {
                        name,
                        area,
                        link: String::new(),
                        optimize: None,
                        hotspot,
                        alt: String::new(),
                        target: String::new(),
                        over: None,
                    });
                    true
                });
            }
            Command::OptimizeSlice { index, optimize } => {
                self.edit("Slice export settings", |s| {
                    s.document.slices.get_mut(index).is_some_and(|slice| {
                        let changed = slice.optimize != optimize;
                        slice.optimize = optimize;
                        changed
                    })
                });
            }
            Command::DeleteSlice { index } => self.edit("Delete slice", |s| {
                let there = index < s.document.slices.len();
                if there {
                    s.document.slices.remove(index);
                }
                there
            }),
            Command::SetNine {
                left,
                top,
                right,
                bottom,
            } => {
                let borders = [left, top, right, bottom].map(|v| sane(v).max(0.0));
                let nine = borders.iter().any(|&v| v > 0.0).then_some(borders);
                self.change_selected("Nine-slice", |n| {
                    if let Content::Image { image } = &mut n.content {
                        image.nine = nine;
                    }
                });
            }
            Command::NewBitmap => self.edit("New bitmap", |s| s.add_bitmap().is_some()),
            Command::AddMask => self.add_mask(),
            Command::RemoveMask => self.remove_mask(),
            Command::EditMask { on } => self.edit_mask(on),
            Command::SetPaint {
                size,
                hardness,
                tolerance,
                reshape,
                retouch,
                strength,
                heal,
            } => {
                let set = &mut self.settings;
                set.brush_size = sane(size.unwrap_or(set.brush_size)).clamp(1.0, 1000.0);
                set.hardness = sane(hardness.unwrap_or(set.hardness)).clamp(0.0, 1.0);
                set.tolerance = tolerance.unwrap_or(set.tolerance);
                set.retouch = retouch.unwrap_or(set.retouch);
                set.strength = sane(strength.unwrap_or(set.strength)).clamp(0.0, 1.0);
                set.heal = heal.unwrap_or(set.heal);
                set.reshape_size = sane(reshape.unwrap_or(set.reshape_size)).clamp(4.0, 2000.0);
            }
            Command::Feather { radius } => self.feather(sane(radius)),
            Command::ClearPixelSelection => self.pixels = None,
            Command::FlattenToBitmap => {}
            Command::Skew { x, y } => self.skew(sane(x), sane(y)),
            Command::ConvertToPath => {}
            Command::Ungroup => self.ungroup(),
            Command::Arrange { to } => self.edit("Arrange", |s| s.arrange(to)),
            Command::Align { to } => self.edit("Align", |s| s.align(to)),
            Command::Distribute { vertical } => self.edit("Distribute", |s| s.distribute(vertical)),
            Command::Flip { vertical } => self.edit("Flip", |s| {
                let Some(center) = s.selection_bounds().map(|b| b.center()) else {
                    return false;
                };
                let scale = if vertical { (1.0, -1.0) } else { (-1.0, 1.0) };
                let by = Affine::translate(center.to_vec2())
                    * Affine::scale_non_uniform(scale.0, scale.1)
                    * Affine::translate(-center.to_vec2());
                for id in s.selection.clone() {
                    apply_world(&mut s.document, id, by);
                }
                true
            }),
            Command::Rotate { degrees } => self.edit("Rotate", |s| s.rotate(degrees)),
            Command::Nudge { dx, dy } => self.edit("Move", |s| {
                translate(
                    &mut s.document,
                    &s.selection.clone(),
                    Vec2::new(sane(dx), sane(dy)),
                );
                !s.selection.is_empty()
            }),
            Command::Escape => {
                if !self.polygon.is_empty() {
                    self.polygon.clear();
                } else if self.drag.is_some() {
                    self.cancel();
                } else if self.pixels.is_some() {
                    self.pixels = None;
                } else if self.pen.is_some() {
                    self.finish_pen();
                } else if !self.selection.is_empty() && self.scope.is_none() {
                    self.selection.clear();
                } else {
                    self.leave_group();
                }
            }
            Command::Enter => {
                self.close_polygon(false);
                self.finish_pen();
            }
            Command::SetX { value } => {
                self.edit("Position", |s| s.move_to(Some(sane(value)), None))
            }
            Command::SetY { value } => {
                self.edit("Position", |s| s.move_to(None, Some(sane(value))))
            }
            Command::SetWidth { value } => {
                self.edit("Size", |s| s.set_size(Some(sane(value)), None))
            }
            Command::SetHeight { value } => {
                self.edit("Size", |s| s.set_size(None, Some(sane(value))))
            }
            Command::SetAngle { value } => self.edit("Rotate", |s| {
                let [id] = s.selection[..] else {
                    return false;
                };
                let [a, b, ..] = s.document.world_transform(id).as_coeffs();
                s.rotate(value - b.atan2(a).to_degrees())
            }),
            Command::SetOpacity { value } => {
                let value = value.clamp(0.0, 1.0);
                self.change_selected("Opacity", |n| n.opacity = value);
            }
            Command::SetRadius { value } => {
                self.settings.radius = value.max(0.0);
                self.change_geometry("Corner radius", |g| {
                    if let Geometry::Rect { radius, .. } = g {
                        *radius = value.max(0.0);
                    }
                });
            }
            Command::SetSides { value } => {
                let value = value.clamp(3, 360);
                self.settings.sides = value;
                self.change_geometry("Sides", |g| {
                    if let Geometry::Polygon { sides, .. } = g {
                        *sides = value;
                    }
                });
            }
            Command::SetPoints { value } => {
                let value = value.clamp(3, 360);
                self.settings.points = value;
                self.change_geometry("Points", |g| {
                    if let Geometry::Star { points, .. } = g {
                        *points = value;
                    }
                });
            }
            Command::SetInner { value } => {
                let value = value.clamp(0.01, 1.0);
                self.settings.inner = value;
                self.change_geometry("Inner radius", |g| {
                    if let Geometry::Star { inner, .. } = g {
                        *inner = value;
                    }
                });
            }
            Command::SetFill { paint } => {
                self.settings.style.fill = paint.clone();
                self.change_leaves("Fill", |n| {
                    if let Some(style) = n.style_mut() {
                        style.fill = paint.clone();
                    }
                });
            }
            Command::SetStroke { paint } => {
                // Changing the color keeps the rest of the line as it was.
                let with = |old: Option<&Stroke>| {
                    paint.clone().map(|paint| match old {
                        Some(old) => Stroke {
                            paint,
                            ..old.clone()
                        },
                        None => Stroke::new(paint, 1.0),
                    })
                };
                self.settings.style.stroke = with(self.settings.style.stroke.as_ref());
                if let Some(p) = &paint {
                    self.settings.line.paint = p.clone();
                    self.settings.brush.paint = p.clone();
                }
                self.change_leaves("Stroke", |n| {
                    if let Some(style) = n.style_mut() {
                        style.stroke = with(style.stroke.as_ref());
                    }
                });
            }
            Command::SetStrokeWidth { value } => {
                let width = value.clamp(0.0, 1000.0);
                if let Some(s) = &mut self.settings.style.stroke {
                    s.width = width;
                }
                match self.tool {
                    Tool::Brush => self.settings.brush.width = width,
                    _ => self.settings.line.width = width,
                }
                self.change_leaves("Stroke width", |n| {
                    if let Some(s) = n.style_mut().and_then(|s| s.stroke.as_mut()) {
                        s.width = width;
                    }
                });
            }
            Command::SetStrokeStyle {
                pattern,
                cap,
                join,
                align,
                start_arrow,
                end_arrow,
                texture,
                amount,
                soft,
                brush,
            } => {
                let change = |s: &mut Stroke| {
                    if let Some(brush) = brush.as_deref() {
                        match brush.split_once('/') {
                            Some((category, name)) => {
                                flare_model::apply_preset(s, category, name);
                            }
                            None => (s.tip, s.soft, s.texture) = (None, 0.0, None),
                        }
                    }
                    match pattern.as_deref() {
                        Some("solid") => s.dash = None,
                        // Dashes are sized from the line, and round ends make dots.
                        Some("dashed") => s.dash = Some([s.width * 3.0, s.width * 2.5]),
                        Some("dotted") => {
                            s.dash = Some([0.0, s.width * 2.0]);
                            s.cap = Cap::Round;
                        }
                        _ => {}
                    }
                    s.cap = cap.unwrap_or(s.cap);
                    s.join = join.unwrap_or(s.join);
                    s.align = align.unwrap_or(s.align);
                    s.start_arrow = start_arrow.unwrap_or(s.start_arrow);
                    s.end_arrow = end_arrow.unwrap_or(s.end_arrow);
                    s.soft = soft.map_or(s.soft, |v| sane(v).clamp(0.0, 1.0));
                    let amount = amount.map(|a| sane(a).clamp(0.0, 1.0));
                    let kind = match texture.as_deref() {
                        Some(name) => {
                            let kind = flare_model::TextureKind::named(name);
                            if kind.is_none() {
                                s.texture = None;
                            }
                            kind
                        }
                        None => s.texture.map(|t| t.kind),
                    };
                    if let Some(kind) = kind {
                        let amount = amount.or(s.texture.map(|t| t.amount)).unwrap_or(0.6);
                        s.texture = Some(flare_model::Texture { kind, amount });
                    }
                };
                change(&mut self.settings.line);
                change(&mut self.settings.brush);
                if let Some(s) = &mut self.settings.style.stroke {
                    change(s);
                }
                self.change_leaves("Line style", |n| {
                    if let Some(s) = n.style_mut().and_then(|s| s.stroke.as_mut()) {
                        change(s);
                    }
                });
            }
            Command::HosePicture { image } => {
                let brush = flare_model::Brush {
                    tip: flare_model::Tip::Picture,
                    spacing: 1.0,
                    picture: Some(image),
                    ..flare_model::Brush::default()
                };
                let change = |s: &mut Stroke| {
                    s.tip = Some(brush);
                    s.width = s.width.max(24.0);
                };
                change(&mut self.settings.brush);
                self.change_leaves("Image hose", |n| {
                    if let Some(style) = n.style_mut() {
                        let line = style
                            .stroke
                            .get_or_insert_with(|| Stroke::new(Paint::solid(Color::BLACK), 24.0));
                        change(line);
                    }
                });
            }
            Command::SetAuto {
                shape: kind,
                index,
                value,
            } => self.change_leaves("Auto shape", |n| {
                if let Content::Shape {
                    geometry: Geometry::Auto { shape, p, .. },
                    ..
                } = &mut n.content
                {
                    if let Some(kind) = kind.filter(|k| *k != *shape) {
                        (*shape, *p) = (kind, kind.start());
                    }
                    if let (Some(i), Some(v)) = (index.filter(|&i| i < 4), value) {
                        p[i] = sane(v);
                    }
                    *p = shape.usable(*p);
                }
            }),
            Command::FindNext { search } => self.find_next(&search),
            Command::ReplaceAll {
                search,
                selection_only,
            } => {
                let only = selection_only.then(|| self.selection.clone());
                self.edit("Replace", |s| {
                    s.document.replace_all(&search, only.as_deref()) > 0
                });
            }
            Command::MakeButton { name } => {
                let name = if name.trim().is_empty() {
                    "Button"
                } else {
                    name.trim()
                };
                self.make_symbol(name);
                let [id] = self.selection[..] else {
                    return;
                };
                if let Some(Content::Instance { symbol, .. }) =
                    self.document.node(id).map(|n| &n.content)
                {
                    let symbol = *symbol;
                    self.document.add_button_states(symbol);
                    self.document
                        .update(id, |n| n.button = Some(Default::default()));
                }
            }
            Command::SetButton { link, alt, target } => {
                self.change_selected("Button link", |n| {
                    if let Some(button) = &mut n.button {
                        let tidy = |v: &String| v.trim().chars().take(2000).collect::<String>();
                        button.link = link.as_ref().map_or_else(|| button.link.clone(), tidy);
                        button.alt = alt.as_ref().map_or_else(|| button.alt.clone(), tidy);
                        button.target = target.as_ref().map_or_else(|| button.target.clone(), tidy);
                    }
                });
            }
            Command::Tween { steps, to_states } => self.tween(steps, to_states),
            Command::SetBlend { blend } => self.change_selected("Blend mode", |n| n.blend = blend),
            Command::SetEffects { effects } => {
                let effects: Vec<Effect> = effects.into_iter().take(8).collect();
                self.change_selected("Effects", |n| n.effects = effects.clone());
            }
            Command::SetTextRun {
                start,
                end,
                clear,
                font,
                weight,
                italic,
                size,
                color,
                underline,
                kern,
            } => {
                let change = flare_model::RunStyle {
                    font,
                    weight: weight.map(|w| w.clamp(100, 900)),
                    italic,
                    size: size.map(|s| sane(s).clamp(1.0, 2000.0)),
                    color,
                    underline,
                    kern: kern.map(|v| sane(v).clamp(-1000.0, 1000.0)),
                };
                self.change_selected("Style characters", |n| {
                    if let Content::Text { text, .. } = &mut n.content {
                        if clear {
                            text.unstyle(start, end);
                        } else {
                            text.restyle(start, end, &change);
                        }
                    }
                });
            }
            Command::SetText {
                id,
                text,
                font,
                weight,
                italic,
                size,
                line_height,
                spacing,
                align,
                underline,
                kerning,
                leading,
                vertical,
                smoothing,
            } => {
                if let Some(f) = &font {
                    self.settings.font = f.clone();
                }
                if let Some(v) = size {
                    self.settings.text_size = v.clamp(1.0, 2000.0);
                }
                let ids = id.map_or_else(|| self.selection.clone(), |i| vec![i]);
                let typed = text.is_some();
                let mut before = self.document.clone();
                let selection = self.selection.clone();
                let mut changed = false;
                let mut label = if typed { "Type" } else { "Text style" };
                for id in with_descendants(&self.document, &ids) {
                    let old = self.document.node(id).cloned();
                    self.document.update(id, |node| {
                        let Content::Text { text: spec, .. } = &mut node.content else {
                            return;
                        };
                        if let Some(v) = &text {
                            spec.retype(v.clone());
                            node.name = v
                                .lines()
                                .next()
                                .unwrap_or("Text")
                                .chars()
                                .take(30)
                                .collect();
                        }
                        if let Some(v) = &font {
                            spec.font = v.clone();
                        }
                        let options = &mut spec.options;
                        options.no_kerning = kerning.map_or(options.no_kerning, |k| !k);
                        if let Some(v) = leading {
                            options.leading = (sane(v) > 0.0).then(|| sane(v).min(10_000.0));
                        }
                        options.vertical = vertical.unwrap_or(options.vertical);
                        options.smoothing = smoothing.unwrap_or(options.smoothing);
                        // What is set for the whole text replaces what its parts said.
                        if font.is_some()
                            || weight.is_some()
                            || italic.is_some()
                            || size.is_some()
                            || underline.is_some()
                        {
                            spec.override_runs(|run| {
                                run.font = run.font.take().filter(|_| font.is_none());
                                run.weight = run.weight.filter(|_| weight.is_none());
                                run.italic = run.italic.filter(|_| italic.is_none());
                                run.size = run.size.filter(|_| size.is_none());
                                run.underline = run.underline.filter(|_| underline.is_none());
                            });
                        }
                        spec.weight = weight.unwrap_or(spec.weight).clamp(100, 900);
                        spec.italic = italic.unwrap_or(spec.italic);
                        spec.size = size.unwrap_or(spec.size).clamp(1.0, 2000.0);
                        spec.line_height = line_height.unwrap_or(spec.line_height).clamp(0.5, 5.0);
                        spec.spacing = spacing.unwrap_or(spec.spacing).clamp(-100.0, 500.0);
                        spec.align = align.unwrap_or(spec.align);
                        spec.underline = underline.unwrap_or(spec.underline);
                    });
                    changed |= old.as_ref() != self.document.node(id);
                }
                // A text with no words yet is new, and one left without words goes.
                let words = |d: &Document, id| match d.node(id).map(|n| &n.content) {
                    Some(Content::Text { text, .. }) => Some(!text.text.is_empty()),
                    _ => None,
                };
                if typed {
                    for &id in &ids {
                        if words(&before, id) == Some(false) {
                            before.remove(id);
                            label = "Add text";
                        }
                        if words(&self.document, id) == Some(false) {
                            self.document.remove(id);
                            self.prune();
                            changed = before.node(id).is_some();
                        }
                    }
                }
                if changed {
                    self.commit(label, before, selection);
                }
            }
            Command::AddState => self.page_edit("Add state", Document::add_state),
            Command::DeleteState => self.page_edit("Delete state", Document::remove_state),
            Command::GoToState { index } => {
                self.cancel();
                self.finish_pen();
                if self.document.go_to_state(index) {
                    self.leave_page();
                }
            }
            Command::SetStateDelay { ms } => self.edit("State delay", |s| {
                let ms = ms.clamp(10, 60_000);
                let changed = s.document.delay != ms;
                s.document.delay = ms;
                changed
            }),
            Command::SetOnion { on } => self.settings.onion = on,
            Command::AddPage => self.page_edit("Add page", |d| {
                d.add_page();
                true
            }),
            Command::DuplicatePage => self.page_edit("Duplicate page", |d| {
                d.duplicate_page();
                true
            }),
            Command::DeletePage => self.page_edit("Delete page", Document::remove_page),
            Command::GoToPage { index } => {
                // Looking at another page changes nothing, so it is not a step to undo.
                self.cancel();
                self.finish_pen();
                if self.document.go_to_page(index) {
                    self.document.relink();
                    self.leave_page();
                }
            }
            Command::RenamePage { name } => self.edit("Rename page", |s| {
                let changed = s.document.page_name != name && !name.is_empty();
                if changed {
                    s.document.rename_page(name);
                }
                changed
            }),
            Command::SetMaster { value } => self.edit("Master page", |s| {
                let changed = s.document.master != value;
                s.document.set_master(value);
                changed
            }),
            Command::AddLayer => self.edit("Add layer", |s| {
                let name = format!("Layer {}", s.document.layers.len() + 1);
                let node = s.document.new_node(&name, Content::layer(Vec::new()));
                s.layer = node.id;
                s.scope = None;
                s.selection.clear();
                s.document.layers.push(Arc::new(node));
                true
            }),
            Command::AddSublayer => self.edit("Add sublayer", |s| {
                let parent = s.target();
                if s.document
                    .path_to(parent)
                    .is_none_or(|p| p.len() >= MAX_DEPTH)
                {
                    return false;
                }
                let name = format!("Sublayer {}", s.document.children(Some(parent)).len() + 1);
                let node = s.document.new_node(&name, Content::layer(Vec::new()));
                s.layer = node.id;
                s.document.insert(Some(parent), None, Arc::new(node))
            }),
            Command::Select { id, add } => self.select(id, add),
            Command::Rename { id, name } => {
                self.edit("Rename", |s| s.document.update(id, |n| n.name = name))
            }
            Command::SetVisible { id, value } => self.edit("Show or hide", |s| {
                s.document.update(id, |n| n.visible = value)
            }),
            Command::SetLocked { id, value } => {
                self.edit("Lock", |s| s.document.update(id, |n| n.locked = value))
            }
            Command::MoveNode { id, parent, index } => {
                self.edit("Reorder", |s| s.move_node(id, parent, index))
            }
            Command::DeleteNode { id } => self.edit("Delete", |s| {
                // The last layer cannot go.
                if s.document.parent_of(id).is_none() && s.document.layers.len() <= 1 {
                    return false;
                }
                let removed = s.document.remove(id).is_some();
                s.prune();
                removed
            }),
            Command::SetCanvas {
                width,
                height,
                anchor,
                all_pages,
                ppi,
            } => self.edit("Canvas size", |s| {
                let [x, y] = anchor.unwrap_or_default();
                let resized = s.document.resize_canvas(width, height, (x, y), all_pages);
                if resized {
                    // It was marked out on the old canvas.
                    s.pixels = None;
                }
                let ppi = ppi.map_or(s.document.ppi, usable_ppi);
                let changed = resized || ppi != s.document.ppi;
                s.document.ppi = ppi;
                changed
            }),
            Command::ImageSize {
                width,
                height,
                all_pages,
                ppi,
            } => self.edit("Image size", |s| {
                let resized = s.document.scale_image(width, height, all_pages);
                if resized {
                    s.pixels = None;
                }
                let ppi = ppi.map_or(s.document.ppi, usable_ppi);
                let changed = resized || ppi != s.document.ppi;
                s.document.ppi = ppi;
                changed
            }),
            Command::SetBackground { color } => self.edit("Canvas color", |s| {
                let changed = s.document.background != color;
                s.document.background = color;
                changed
            }),
            Command::TrimCanvas => self.edit("Trim canvas", Session::trim),
            Command::AddGuide { vertical, position } => self.edit("Guide", |s| {
                s.document.guides.push(Guide {
                    vertical,
                    position: position.round(),
                });
                true
            }),
            Command::ClearGuides => self.edit("Clear guides", |s| {
                let any = !s.document.guides.is_empty();
                s.document.guides.clear();
                any
            }),
            Command::SetSettings {
                auto_shape,
                grid,
                show_grid,
                snap_grid,
                snap,
            } => {
                let set = &mut self.settings;
                set.auto = auto_shape.unwrap_or(set.auto);
                set.grid = grid.unwrap_or(set.grid).clamp(1.0, 1000.0);
                set.show_grid = show_grid.unwrap_or(set.show_grid);
                set.snap_grid = snap_grid.unwrap_or(set.snap_grid);
                set.snap = snap.unwrap_or(set.snap);
            }
        }
    }

    /// Forgets what referred to the page that was left.
    pub(crate) fn leave_page(&mut self) {
        self.selection.clear();
        self.scope = None;
        self.anchor = None;
        self.pen = None;
        self.layer = self.document.layers.last().map_or(0, |l| l.id);
    }

    fn page_edit(&mut self, label: &str, change: impl FnOnce(&mut Document) -> bool) {
        self.cancel();
        self.finish_pen();
        self.edit(label, |s| {
            let changed = change(&mut s.document);
            if changed {
                s.leave_page();
            }
            changed
        });
    }

    /// Changes every selected node, as one step.
    pub(crate) fn change_selected(&mut self, label: &str, change: impl Fn(&mut Node)) {
        self.edit(label, |s| {
            let mut changed = false;
            for id in s.selection.clone() {
                let before = s.document.node(id).cloned();
                s.document.update(id, &change);
                changed |= before.as_ref() != s.document.node(id);
            }
            changed
        });
    }

    /// Changes every selected node and everything inside selected groups, as one step.
    fn change_leaves(&mut self, label: &str, change: impl Fn(&mut Node)) {
        self.edit(label, |s| {
            let mut changed = false;
            for id in with_descendants(&s.document, &s.selection) {
                let before = s.document.node(id).cloned();
                s.document.update(id, &change);
                changed |= before.as_ref() != s.document.node(id);
            }
            changed
        });
    }

    fn change_geometry(&mut self, label: &str, change: impl Fn(&mut Geometry)) {
        self.change_leaves(label, |n| {
            if let Content::Shape { geometry, .. } = &mut n.content {
                change(geometry);
            }
        });
    }

    fn move_to(&mut self, x: Option<f64>, y: Option<f64>) -> bool {
        let Some(b) = self.selection_bounds() else {
            return false;
        };
        let by = Vec2::new(x.map_or(0.0, |x| x - b.x0), y.map_or(0.0, |y| y - b.y0));
        translate(&mut self.document, &self.selection.clone(), by);
        by.hypot() > 1e-9
    }

    fn set_size(&mut self, width: Option<f64>, height: Option<f64>) -> bool {
        let factor = |new: Option<f64>, old: f64| match new {
            Some(v) if old > 1e-9 => v.max(0.01) / old,
            _ => 1.0,
        };
        match self.selection[..] {
            [id] => {
                let Some(old) = self.document.node(id).and_then(Node::local_box) else {
                    return false;
                };
                let kx = factor(width, old.width());
                let ky = factor(height, old.height());
                let size = Vec2::new(old.width() * kx, old.height() * ky);
                self.document.update(id, |n| {
                    crate::transform::resize_local(n, old, (old.origin(), old.origin() + size));
                });
                true
            }
            _ => {
                let Some(b) = self.selection_bounds() else {
                    return false;
                };
                let by = Affine::translate(b.origin().to_vec2())
                    * Affine::scale_non_uniform(
                        factor(width, b.width()),
                        factor(height, b.height()),
                    )
                    * Affine::translate(-b.origin().to_vec2());
                for id in self.selection.clone() {
                    apply_world(&mut self.document, id, by);
                }
                true
            }
        }
    }

    fn rotate(&mut self, degrees: f64) -> bool {
        let center = match self.selection[..] {
            [id] => self
                .document
                .node(id)
                .and_then(Node::local_box)
                .map(|b| self.document.world_transform(id) * b.center()),
            _ => self.selection_bounds().map(|b| b.center()),
        };
        let Some(center) = center else {
            return false;
        };
        for id in self.selection.clone() {
            apply_world(
                &mut self.document,
                id,
                Affine::rotate_about(degrees.to_radians(), center),
            );
        }
        degrees.abs() > 1e-9
    }

    /// Selects a node from the layer list. A layer becomes the one new objects go into.
    fn select(&mut self, id: NodeId, add: bool) {
        let Some(node) = self.document.node(id) else {
            return;
        };
        if matches!(node.content, Content::Group { layer: true, .. }) {
            self.layer = id;
            self.scope = None;
            self.selection.clear();
            return;
        }
        // Objects inside a group can be picked from the list: edit inside that group.
        self.scope = self.document.parent_of(id).filter(|&p| {
            matches!(
                self.document.node(p).map(|n| &n.content),
                Some(Content::Group { layer: false, .. } | Content::Boolean { .. })
            )
        });
        if add {
            match self.selection.iter().position(|&s| s == id) {
                Some(at) => {
                    self.selection.remove(at);
                }
                None => self.selection.push(id),
            }
        } else {
            self.selection = vec![id];
        }
    }

    fn select_all(&mut self) {
        let editable = |nodes: &[Arc<Node>]| {
            nodes
                .iter()
                .filter(|n| n.visible && !n.locked)
                .map(|n| n.id)
                .collect::<Vec<_>>()
        };
        self.selection = match self.scope {
            Some(group) => editable(self.document.children(Some(group))),
            None => self
                .document
                .layers
                .iter()
                .filter(|l| l.visible && !l.locked)
                .flat_map(|l| editable(l.children()))
                .collect(),
        };
    }

    fn delete(&mut self) {
        // With points selected, Delete removes the point rather than the path.
        if self.tool == Tool::Points
            && let (Some((s, i)), [id]) = (self.anchor, &self.selection[..])
        {
            let id = *id;
            self.edit("Delete point", |session| {
                let mut remaining = 0;
                session.document.update(id, |node| {
                    if let Content::Shape { geometry, .. } = &mut node.content {
                        if !matches!(geometry, Geometry::Path { .. }) {
                            *geometry = Geometry::Path {
                                path: flare_model::Path::from_bez(&geometry.outline()),
                            };
                        }
                        if let Geometry::Path { path } = geometry {
                            if let Some(sub) = path.subpaths.get_mut(s)
                                && i < sub.anchors.len()
                            {
                                sub.anchors.remove(i);
                            }
                            path.subpaths.retain(|p| p.anchors.len() > 1);
                            remaining = path.subpaths.len();
                        }
                    }
                });
                if remaining == 0 {
                    session.document.remove(id);
                    session.prune();
                }
                session.anchor = None;
                true
            });
            return;
        }
        self.edit("Delete", |s| {
            let mut removed = false;
            for id in std::mem::take(&mut s.selection) {
                removed |= s.document.remove(id).is_some();
            }
            s.prune();
            removed
        });
    }

    /// Copies of the selection placed just in front of the originals; they become selected.
    pub(crate) fn duplicate_selection(&mut self, by: Vec2) -> bool {
        let mut copies = Vec::new();
        for id in std::mem::take(&mut self.selection) {
            let Some(node) = self.document.node(id).cloned() else {
                continue;
            };
            let parent = self.document.parent_of(id);
            let index = self
                .document
                .children(parent)
                .iter()
                .position(|n| n.id == id);
            let copy = self.document.duplicate(&node);
            let new = copy.id;
            self.document
                .insert(parent, index.map(|i| i + 1), Arc::new(copy));
            copies.push(new);
        }
        translate(&mut self.document, &copies, by);
        self.selection = copies;
        !self.selection.is_empty()
    }

    fn copy(&mut self) {
        let nodes: Vec<Node> = self
            .selection
            .iter()
            .filter_map(|&id| {
                let mut node = self.document.node(id)?.clone();
                node.transform = self.document.world_transform(id);
                Some(node)
            })
            .collect();
        if !nodes.is_empty() {
            self.clipboard = Clipboard {
                nodes,
                images: self.document.images.clone(),
            };
        }
    }

    /// What was copied, for pasting into another document.
    pub fn clipboard(&self) -> &Clipboard {
        &self.clipboard
    }

    /// Replaces what was copied.
    pub fn set_clipboard(&mut self, clipboard: Clipboard) {
        self.clipboard = clipboard;
    }

    fn paste(&mut self) {
        let Clipboard { mut nodes, images } = self.clipboard.clone();
        // Pictures get numbers of their own in this document.
        let mut numbers = std::collections::BTreeMap::new();
        for (old, asset) in images {
            let found = self
                .document
                .images
                .iter()
                .find(|(_, a)| Arc::ptr_eq(a, &asset));
            let new = match found {
                Some((&id, _)) => id,
                None => {
                    let id = self.document.images.keys().next_back().map_or(1, |k| k + 1);
                    self.document.images.insert(id, asset);
                    id
                }
            };
            numbers.insert(old, new);
        }
        nodes.iter_mut().for_each(|n| renumber(n, &numbers));
        // Instances of symbols this document does not have come across as groups.
        let known: Vec<u32> = self.document.symbols().iter().map(|s| s.0).collect();
        for node in &mut nodes {
            if let Content::Instance { symbol, shown } = &node.content
                && (!known.contains(symbol) || self.document.would_loop(*symbol))
            {
                let (layers, transform) = (shown.0.clone(), node.transform);
                *node = self.document.break_apart(&layers, transform);
            }
        }
        self.place("Paste", nodes);
    }

    /// Adds nodes whose transforms are in document coordinates, and selects them.
    pub fn place(&mut self, label: &str, nodes: Vec<Node>) {
        self.edit(label, |s| {
            let parent = s.target();
            let to_world = s.document.world_transform(parent);
            if nodes.is_empty() || to_world.determinant().abs() < 1e-12 {
                return false;
            }
            s.selection.clear();
            for node in &nodes {
                let mut copy = s.document.duplicate(node);
                copy.transform = to_world.inverse() * copy.transform;
                s.selection.push(copy.id);
                s.document.insert(Some(parent), None, Arc::new(copy));
            }
            true
        });
    }

    /// The selection in back-to-front order.
    pub(crate) fn ordered(&self) -> Vec<NodeId> {
        let mut with_path: Vec<(Vec<usize>, NodeId)> = self
            .selection
            .iter()
            .filter_map(|&id| {
                let path = self.document.path_to(id)?;
                let mut parent = None;
                let mut indexes = Vec::new();
                for step in path {
                    indexes.push(
                        self.document
                            .children(parent)
                            .iter()
                            .position(|n| n.id == step)?,
                    );
                    parent = Some(step);
                }
                Some((indexes, id))
            })
            .collect();
        with_path.sort();
        with_path.into_iter().map(|(_, id)| id).collect()
    }

    /// Gathers the selection into a group, or into combined shapes.
    fn group(&mut self, combine: Option<BoolOp>) {
        let label = if combine.is_some() {
            "Combine"
        } else {
            "Group"
        };
        self.edit(label, |s| {
            let ids = s.ordered();
            // Only things with an outline can be combined.
            if combine.is_some() && (ids.len() < 2 || ids.iter().any(|&id| !s.has_area(id))) {
                return false;
            }
            // The group takes the place of the front-most selected object.
            let Some(&front) = ids.last() else {
                return false;
            };
            let parent = s.document.parent_of(front);
            let deepest = ids
                .iter()
                .filter_map(|&id| Some(depth(s.document.node(id)?)))
                .max();
            let above = s.document.path_to(front).map_or(0, |p| p.len());
            if parent.is_none() || above + deepest.unwrap_or(0) > MAX_DEPTH {
                return false;
            }
            let to_parent = s.document.parent_transform(front);
            if to_parent.determinant().abs() < 1e-12 {
                return false;
            }
            let front_index = s
                .document
                .children(parent)
                .iter()
                .position(|n| n.id == front)
                .unwrap_or(0);
            let below = s.document.children(parent)[..front_index]
                .iter()
                .filter(|n| !ids.contains(&n.id))
                .count();
            let mut children = Vec::new();
            for &id in &ids {
                let world = s.document.world_transform(id);
                if let Some(node) = s.document.remove(id) {
                    let mut node = node.as_ref().clone();
                    node.transform = to_parent.inverse() * world;
                    children.push(Arc::new(node));
                }
            }
            let (name, content) = match combine {
                Some(op) => {
                    // The result is painted like the back-most original.
                    let style = children
                        .iter()
                        .find_map(|c| painted(c))
                        .and_then(|n| n.style().cloned())
                        .unwrap_or_default();
                    let content = Content::Boolean {
                        op,
                        children,
                        style,
                        cache: Default::default(),
                    };
                    ("Combined shape", content)
                }
                None => (
                    "Group",
                    Content::Group {
                        children,
                        layer: false,
                    },
                ),
            };
            let group = s.document.new_node(name, content);
            s.selection = vec![group.id];
            s.document.insert(parent, Some(below), Arc::new(group))
        });
    }

    fn ungroup(&mut self) {
        self.edit("Ungroup", |s| {
            let mut released = Vec::new();
            let mut changed = false;
            for id in std::mem::take(&mut s.selection) {
                let group = s.document.node(id).cloned();
                match group {
                    Some(group)
                        if matches!(
                            group.content,
                            Content::Group { layer: false, .. } | Content::Boolean { .. }
                        ) =>
                    {
                        let parent = s.document.parent_of(id);
                        let index = s
                            .document
                            .children(parent)
                            .iter()
                            .position(|n| n.id == id)
                            .unwrap_or(0);
                        s.document.remove(id);
                        for (at, child) in (index..).zip(group.children()) {
                            released.push(child.id);
                            s.document.insert(parent, Some(at), lift(&group, child));
                        }
                        changed = true;
                    }
                    Some(Node {
                        content: Content::Instance { ref shown, .. },
                        transform,
                        ..
                    }) => {
                        // An instance becomes an ordinary group of its own.
                        let parent = s.document.parent_of(id);
                        let index = s.document.children(parent).iter().position(|n| n.id == id);
                        let copy = s.document.break_apart(&shown.0, transform);
                        released.push(copy.id);
                        s.document.remove(id);
                        s.document.insert(parent, index, Arc::new(copy));
                        changed = true;
                    }
                    _ => released.push(id),
                }
            }
            s.selection = released;
            s.prune();
            changed
        });
    }

    fn make_mask(&mut self) {
        let front = self.ordered().last().copied();
        if self.selection.len() < 2 || !front.is_some_and(|id| self.has_area(id)) {
            return;
        }
        let before = self.document.clone();
        let selection = self.selection.clone();
        let depth = self.history.labels().1;
        self.group(None);
        if self.history.labels().1 == depth {
            return;
        }
        // Record the grouping and the clipping as one step.
        self.history.pop();
        if let [group] = self.selection[..] {
            self.document.update(group, |n| {
                n.clip = true;
                n.name = "Masked group".into();
            });
        }
        self.commit("Mask", before, selection);
    }

    fn make_symbol(&mut self, name: &str) {
        self.edit("Make symbol", |s| {
            let ids = s.ordered();
            let Some(area) = s.selection_bounds() else {
                return false;
            };
            let Some(&front) = ids.last() else {
                return false;
            };
            let parent = s.document.parent_of(front);
            let to_parent = s.document.parent_transform(front);
            if parent.is_none() || to_parent.determinant().abs() < 1e-12 {
                return false;
            }
            // The symbol's contents start at its own top left.
            let mut nodes = Vec::new();
            for &id in &ids {
                let world = s.document.world_transform(id);
                if let Some(node) = s.document.remove(id) {
                    let mut node = node.as_ref().clone();
                    node.transform = Affine::translate(-area.origin().to_vec2()) * world;
                    nodes.push(Arc::new(node));
                }
            }
            let name = if name.trim().is_empty() {
                "Symbol"
            } else {
                name.trim()
            };
            let symbol = s
                .document
                .add_symbol(name, area.width(), area.height(), nodes);
            let Some(mut instance) = s.document.instance(symbol) else {
                return false;
            };
            instance.transform = to_parent.inverse() * Affine::translate(area.origin().to_vec2());
            s.selection = vec![instance.id];
            s.document.insert(parent, None, Arc::new(instance))
        });
    }

    fn place_symbol(&mut self, symbol: u32) {
        if self.document.would_loop(symbol) {
            return;
        }
        let middle = self.middle();
        let Some(mut instance) = self.document.instance(symbol) else {
            return;
        };
        if let Some(b) = instance.local_box() {
            instance.transform = Affine::translate((middle - b.center()).round());
        }
        self.place("Place symbol", vec![instance]);
    }

    fn attach_text(&mut self) {
        self.edit("Text on path", |s| {
            let is_text = |id: &NodeId| {
                matches!(
                    s.document.node(*id).map(|n| &n.content),
                    Some(Content::Text { .. })
                )
            };
            let (texts, others): (Vec<NodeId>, Vec<NodeId>) =
                s.selection.iter().partition(|id| is_text(id));
            let ([text], [shape]) = (&texts[..], &others[..]) else {
                return false;
            };
            let (text, shape) = (*text, *shape);
            let to_text = s.document.world_transform(text);
            if to_text.determinant().abs() < 1e-12 {
                return false;
            }
            let Some(outline) = s.document.node(shape).and_then(Node::outline) else {
                return false;
            };
            let mut path = flare_model::Path::from_bez(&outline);
            let into = to_text.inverse() * s.document.world_transform(shape);
            path.map(|p| into * p);
            s.document.remove(shape);
            s.selection = vec![text];
            s.document.update(text, |n| {
                if let Content::Text { text, .. } = &mut n.content {
                    text.along = Some(path);
                }
            })
        });
    }

    fn detach_text(&mut self) {
        self.edit("Detach from path", |s| {
            let [id] = s.selection[..] else {
                return false;
            };
            let Some(node) = s.document.node(id) else {
                return false;
            };
            let Content::Text { text, .. } = &node.content else {
                return false;
            };
            let Some(path) = text.along.clone() else {
                return false;
            };
            let (transform, stroke) = (node.transform, s.settings.line.clone());
            let content = Content::shape(
                Geometry::Path { path },
                Style {
                    fill: None,
                    stroke: Some(stroke),
                },
            );
            let mut shape = s.document.new_node("Path", content);
            shape.transform = transform;
            let parent = s.document.parent_of(id);
            s.document.update(id, |n| {
                if let Content::Text { text, .. } = &mut n.content {
                    text.along = None;
                }
            });
            s.selection = vec![id, shape.id];
            s.document.insert(parent, None, Arc::new(shape))
        });
    }

    fn has_area(&self, id: NodeId) -> bool {
        self.document
            .node(id)
            .is_some_and(|node| match &node.content {
                Content::Shape { .. } | Content::Boolean { .. } => true,
                Content::Group { children, .. } => children.iter().any(|c| self.has_area(c.id)),
                _ => false,
            })
    }

    /// Replaces each selected line with a filled shape that looks the same.
    fn outline_stroke(&mut self) {
        self.edit("Outline stroke", |s| {
            let mut changed = false;
            for id in std::mem::take(&mut s.selection) {
                s.selection.push(id);
                let Some(node) = s.document.node(id).cloned() else {
                    continue;
                };
                let (Some(style), Some(outline)) = (node.style(), node.outline()) else {
                    continue;
                };
                let Some(stroke) = style.stroke.clone().filter(|s| s.width > 0.0) else {
                    continue;
                };
                let mut line = flare_render::line_path(&outline, &stroke);
                line.extend(
                    flare_render::arrowheads(&outline, &stroke)
                        .elements()
                        .iter()
                        .copied(),
                );
                let geometry = Geometry::Path {
                    path: flare_model::Path::from_bez(&line),
                };
                let painted = Style {
                    fill: Some(stroke.paint.clone()),
                    stroke: None,
                };
                let mut shape = s
                    .document
                    .new_node("Outline", Content::shape(geometry, painted));
                shape.transform = node.transform;
                let parent = s.document.parent_of(id);
                let index = s
                    .document
                    .children(parent)
                    .iter()
                    .position(|n| n.id == id)
                    .unwrap_or(0);
                if style.fill.is_some() {
                    // Keep the filled shape, without its line, under the new outline.
                    s.document.update(id, |n| {
                        if let Some(style) = n.style_mut() {
                            style.stroke = None;
                        }
                    });
                    s.selection.push(shape.id);
                    s.document.insert(parent, Some(index + 1), Arc::new(shape));
                } else {
                    shape.opacity = node.opacity;
                    shape.blend = node.blend;
                    shape.effects = node.effects.clone();
                    s.selection.pop();
                    s.selection.push(shape.id);
                    s.document.remove(id);
                    s.document.insert(parent, Some(index), Arc::new(shape));
                }
                changed = true;
            }
            changed
        });
    }

    /// Turns selected shapes, combined shapes and text into plain editable paths.
    pub fn convert_to_paths(&mut self, text: &mut dyn flare_render::Outlines) {
        self.edit("Convert to path", |s| {
            let mut changed = false;
            for id in with_descendants(&s.document, &s.selection) {
                let Some(node) = s.document.node(id) else {
                    continue;
                };
                // Text in several colors becomes a group with a path for each.
                if let Content::Text { text: spec, style } = &node.content {
                    let (colors, style) = (text.colored(spec), style.clone());
                    if colors.len() > 1 {
                        let parts = colors
                            .into_iter()
                            .filter(|(_, o)| !o.elements().is_empty())
                            .map(|(color, outline)| {
                                let mut style = style.clone();
                                if let Some(color) = color {
                                    style.fill = Some(flare_model::Paint::solid(color));
                                }
                                let path = flare_model::Path::from_bez(&outline);
                                let content = Content::shape(Geometry::Path { path }, style);
                                std::sync::Arc::new(s.document.new_node("Letters", content))
                            })
                            .collect();
                        changed |= s.document.update(id, |n| {
                            n.content = Content::Group {
                                children: parts,
                                layer: false,
                            }
                        });
                        continue;
                    }
                }
                let Some(node) = s.document.node(id) else {
                    continue;
                };
                let found = match &node.content {
                    Content::Shape {
                        geometry: Geometry::Path { .. },
                        ..
                    } => None,
                    Content::Shape { style, .. } | Content::Boolean { style, .. } => {
                        node.outline().map(|o| (o, style.clone()))
                    }
                    Content::Text { text: spec, style } => {
                        Some((text.outline(spec), style.clone()))
                            .filter(|(o, _)| !o.elements().is_empty())
                    }
                    _ => None,
                };
                if let Some((outline, style)) = found {
                    let geometry = Geometry::Path {
                        path: flare_model::Path::from_bez(&outline),
                    };
                    changed |= s
                        .document
                        .update(id, |n| n.content = Content::shape(geometry, style));
                }
            }
            changed
        });
    }

    fn arrange(&mut self, to: Arrange) -> bool {
        let mut ids = self.ordered();
        // Move the ones nearest the destination first so they keep their order.
        if matches!(to, Arrange::Forward | Arrange::Back) {
            ids.reverse();
        }
        let mut changed = false;
        for id in ids {
            let parent = self.document.parent_of(id);
            let Some(list) = self.document.children_mut(parent) else {
                continue;
            };
            let Some(at) = list.iter().position(|n| n.id == id) else {
                continue;
            };
            let last = list.len() - 1;
            let new = match to {
                Arrange::Front => last,
                Arrange::Back => 0,
                Arrange::Forward => (at + 1).min(last),
                Arrange::Backward => at.saturating_sub(1),
            };
            // Do not leapfrog another selected object.
            let blocked = matches!(to, Arrange::Forward | Arrange::Backward)
                && self.selection.contains(&list[new].id);
            if new != at && !blocked {
                let node = list.remove(at);
                list.insert(new, node);
                changed = true;
            }
        }
        changed
    }

    fn align(&mut self, to: Align) -> bool {
        let area = if self.selection.len() > 1 {
            self.selection_bounds()
        } else {
            Some(self.document.canvas())
        };
        let Some(area) = area else {
            return false;
        };
        let mut changed = false;
        for id in self.selection.clone() {
            let Some(b) = self.document.world_bounds(id) else {
                continue;
            };
            let by = match to {
                Align::Left => Vec2::new(area.x0 - b.x0, 0.0),
                Align::Center => Vec2::new(area.center().x - b.center().x, 0.0),
                Align::Right => Vec2::new(area.x1 - b.x1, 0.0),
                Align::Top => Vec2::new(0.0, area.y0 - b.y0),
                Align::Middle => Vec2::new(0.0, area.center().y - b.center().y),
                Align::Bottom => Vec2::new(0.0, area.y1 - b.y1),
            };
            if by.hypot() > 1e-9 {
                translate(&mut self.document, &[id], by);
                changed = true;
            }
        }
        changed
    }

    /// Makes the gaps between three or more objects equal.
    fn distribute(&mut self, vertical: bool) -> bool {
        let span = |r: Rect| if vertical { (r.y0, r.y1) } else { (r.x0, r.x1) };
        let mut items: Vec<(NodeId, (f64, f64))> = self
            .selection
            .iter()
            .filter_map(|&id| Some((id, span(self.document.world_bounds(id)?))))
            .collect();
        if items.len() < 3 {
            return false;
        }
        items.sort_by(|a, b| (a.1.0 + a.1.1).total_cmp(&(b.1.0 + b.1.1)));
        let start = items[0].1.0;
        let end = items[items.len() - 1].1.1;
        let filled: f64 = items.iter().map(|i| i.1.1 - i.1.0).sum();
        let gap = (end - start - filled) / (items.len() - 1) as f64;
        let mut at = start;
        for (id, (lo, hi)) in items {
            let d = at - lo;
            let by = if vertical {
                Vec2::new(0.0, d)
            } else {
                Vec2::new(d, 0.0)
            };
            translate(&mut self.document, &[id], by);
            at += hi - lo + gap;
        }
        true
    }

    /// Shrinks or grows the canvas to what is on it.
    fn trim(&mut self) -> bool {
        let content = self
            .document
            .layers
            .iter()
            .filter(|l| l.visible)
            .filter_map(|l| l.bounds(Affine::IDENTITY))
            .reduce(|a, b| a.union(b));
        let Some(content) = content else {
            return false;
        };
        let content = content.expand();
        if content == self.document.canvas() {
            return false;
        }
        self.document.move_content(-content.origin().to_vec2());
        self.document.width = usable_size(content.width());
        self.document.height = usable_size(content.height());
        true
    }

    fn move_node(&mut self, id: NodeId, parent: Option<NodeId>, index: usize) -> bool {
        // A node cannot go inside itself, and only layers live at the top.
        if parent
            .is_some_and(|p| p == id || self.document.path_to(p).is_none_or(|t| t.contains(&id)))
        {
            return false;
        }
        let Some(node) = self.document.node(id) else {
            return false;
        };
        let above = parent.map_or(0, |p| self.document.path_to(p).map_or(0, |t| t.len()));
        if above + depth(node) > MAX_DEPTH {
            return false;
        }
        let is_layer = matches!(node.content, Content::Group { layer: true, .. });
        if parent.is_none() && !is_layer {
            return false;
        }
        if self.document.parent_of(id).is_none() && self.document.layers.len() <= 1 {
            return false;
        }
        let to_world = parent.map_or(Affine::IDENTITY, |p| self.document.world_transform(p));
        if to_world.determinant().abs() < 1e-12 {
            return false;
        }
        let world = self.document.world_transform(id);
        let old_parent = self.document.parent_of(id);
        let old_index = self
            .document
            .children(old_parent)
            .iter()
            .position(|n| n.id == id);
        let Some(node) = self.document.remove(id) else {
            return false;
        };
        let mut node = node.as_ref().clone();
        node.transform = to_world.inverse() * world;
        let index = match old_index {
            Some(old) if old_parent == parent && old < index => index - 1,
            _ => index,
        };
        self.document.insert(parent, Some(index), Arc::new(node))
    }

    /// The point at the middle of the canvas, where pasted and imported things go.
    pub fn middle(&self) -> Point {
        self.document.canvas().center()
    }
}
