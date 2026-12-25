//! Everything the menus and panels can ask for. Changes to the document are recorded for undo.

mod arrange;
mod change;
mod convert;
mod holders;
mod layers;
mod motion;
mod recolor;
mod selection;
mod structure;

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

/// A ready-made way of moving.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Motion {
    /// Up and down.
    Bounce,
    /// From side to side about its foot.
    Sway,
    /// Round about its middle.
    Spin,
    /// Larger and smaller.
    Pulse,
    /// In from the left.
    FlyIn,
    /// From clear to solid.
    Fade,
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

/// Which way to space things.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    /// Left to right.
    Across,
    /// Top to bottom.
    Down,
    /// Rows from top to bottom, each left to right.
    Both,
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
    /// Changes one of the selection's parent colors and all its shades.
    Recolor {
        from: Color,
        to: Color,
    },
    /// Colors the one item of the selection at a point.
    RecolorAt {
        x: f64,
        y: f64,
        to: Color,
    },
    RemoveColors,
    ResetColors,
    /// Makes the selection move through a ready-made motion.
    Animate {
        motion: Motion,
    },
    /// Turns the page into black outlines on white, to print and colour in.
    ColoringPage {
        width: f64,
    },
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
    /// Both sides at once, for a size typed with the proportions locked.
    SetSize {
        width: f64,
        height: f64,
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
    /// The same time on screen for every state of the page.
    SetAllDelays {
        ms: u32,
    },
    MoveState {
        from: usize,
        to: usize,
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
    /// Turns this page and all on it by 90, 180 or 270 degrees clockwise.
    RotateCanvas {
        degrees: i32,
    },
    AddGuide {
        vertical: bool,
        position: f64,
    },
    ClearGuides,
    /// Guides that divide the page into columns and rows, inside a margin and apart by a gap.
    PageGrid {
        columns: u32,
        rows: u32,
        margin: f64,
        gap: f64,
        #[serde(default)]
        keep: bool,
    },
    /// Placeholders in rows and columns: over an area, or the whole page. With a sheet
    /// selected, that one is changed.
    StickerSheet {
        layout: flare_model::SheetLayout,
        /// Left, top, width and height.
        area: Option<[f64; 4]>,
    },
    MakePlaceholder,
    FillSlot {
        slot: NodeId,
        from: NodeId,
    },
    SetSlotFit {
        fit: flare_model::Fit,
    },
    EmptyPlaceholder,
    FillAll,
    /// Takes one box out of its sheet, leaving the room empty.
    RemoveBox {
        id: NodeId,
    },
    RestoreBoxes,
    /// Moves one layer or object forward or back among its neighbours.
    ArrangeNode {
        id: NodeId,
        to: Arrange,
    },
    /// An exact copy of a layer or object, just in front of it.
    DuplicateNode {
        id: NodeId,
    },
    /// Empties a layer into the one below it.
    MergeDown {
        id: NodeId,
    },
    /// Moves the selection to the front of a layer.
    MoveToLayer {
        layer: NodeId,
    },
    /// Hides everything beside this one, or shows it all again.
    ShowOnly {
        id: NodeId,
    },
    /// Shares the page out among the selection, with equal room between and at the edges.
    /// Without a direction it goes by how the objects already lie.
    SpaceEvenly {
        direction: Option<Direction>,
    },
    SetSettings {
        auto_shape: Option<flare_model::AutoShape>,
        grid: Option<f64>,
        show_grid: Option<bool>,
        snap_grid: Option<bool>,
        snap: Option<bool>,
    },
}

impl Session {
    fn page_grid(&mut self, columns: u32, rows: u32, margin: f64, gap: f64, keep: bool) {
        self.edit("Page grid", |s| {
            let mut guides = if keep {
                s.document.guides.clone()
            } else {
                Vec::new()
            };
            let (margin, gap) = (margin.max(0.0), gap.max(0.0));
            let sides = [
                (true, columns, s.document.width),
                (false, rows, s.document.height),
            ];
            for (vertical, count, length) in sides {
                let count = count.min(100);
                let each = (length - 2.0 * margin - gap * f64::from(count.saturating_sub(1)))
                    / f64::from(count.max(1));
                if count == 0 || each < 1.0 {
                    continue;
                }
                for i in 0..count {
                    let start = margin + f64::from(i) * (each + gap);
                    for position in [start, start + each] {
                        let guide = Guide {
                            vertical,
                            position: position.round(),
                        };
                        // The canvas edges need no guide.
                        let edge = guide.position <= 0.0 || guide.position >= length;
                        if !edge && !guides.contains(&guide) {
                            guides.push(guide);
                        }
                    }
                }
            }
            let changed = guides != s.document.guides;
            s.document.guides = guides;
            changed
        });
    }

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
            Command::ColoringPage { width } => self.coloring_page(sane(width)),
            Command::Recolor { from, to } => self.recolor(from, to),
            Command::RecolorAt { x, y, to } => self.recolor_at(Point::new(sane(x), sane(y)), to),
            Command::RemoveColors => self.remove_colors(),
            Command::Animate { motion } => self.animate(motion),
            Command::ResetColors => self.reset_colors(),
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
            Command::SetSize { width, height } => self.edit("Size", |s| {
                s.set_size(Some(sane(width)), Some(sane(height)))
            }),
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
            Command::SetAllDelays { ms } => self.edit("State delay", |s| {
                s.document.set_all_delays(ms.clamp(10, 60_000))
            }),
            Command::MoveState { from, to } => {
                self.page_edit("Move frame", |d| d.move_state(from, to));
            }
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
            Command::RotateCanvas { degrees } => self.rotate_canvas(degrees),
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
            Command::PageGrid {
                columns,
                rows,
                margin,
                gap,
                keep,
            } => self.page_grid(columns, rows, sane(margin), sane(gap), keep),
            Command::StickerSheet { layout, area } => {
                let area = area.map(|[x, y, w, h]| {
                    Rect::new(sane(x), sane(y), sane(x) + sane(w), sane(y) + sane(h))
                });
                self.sticker_sheet(area, layout);
            }
            Command::MakePlaceholder => self.make_placeholder(),
            Command::FillSlot { slot, from } => {
                let selected = self.selection.clone();
                self.fill_slot(slot, from, selected);
            }
            Command::SetSlotFit { fit } => self.set_slot_fit(fit),
            Command::EmptyPlaceholder => self.empty_placeholders(),
            Command::FillAll => self.fill_all(),
            Command::RemoveBox { id } => {
                self.remove_boxes(&[id]);
            }
            Command::RestoreBoxes => self.restore_boxes(),
            Command::ArrangeNode { id, to } => {
                self.edit("Arrange", |s| s.arrange_node(id, to));
            }
            Command::DuplicateNode { id } => self.duplicate_node(id),
            Command::MergeDown { id } => self.merge_down(id),
            Command::MoveToLayer { layer } => self.move_to_layer(layer),
            Command::ShowOnly { id } => self.show_only(id),
            Command::SpaceEvenly { direction } => {
                self.edit("Space evenly", |s| s.space_evenly(direction));
            }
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
}
