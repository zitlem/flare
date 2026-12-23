//! What the pointer does with each tool.

use crate::distort::Distortion;
use crate::snap::Targets;
use crate::transform::{apply_world, resize_local, translate};
use crate::{Session, paths};
use flare_model::kurbo::{Affine, BezPath, Circle, Point, Rect, Shape as _, Vec2};
use flare_model::{
    Anchor, Content, Document, Geometry, GradientShape, Node, NodeId, Paint, Path, Style,
    TextAlign, TextSpec,
};
use flare_render::Mark;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// The tool in use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    /// Select, move, resize and rotate objects.
    #[default]
    Select,
    /// Edit the points of a path.
    Points,
    /// Draw rectangles.
    Rect,
    /// Draw ellipses.
    Ellipse,
    /// Draw polygons.
    Polygon,
    /// Draw stars.
    Star,
    /// Draw straight lines.
    Line,
    /// Draw paths point by point.
    Pen,
    /// Draw thin freehand paths.
    Pencil,
    /// Draw thick freehand paths.
    Brush,
    /// Place text.
    Text,
    /// Move the ends of a gradient.
    Gradient,
    /// Choose which part of a picture shows.
    Crop,
    /// Cut shapes and paths with a straight stroke.
    Knife,
    /// Push and pull the outline of a path.
    Reshape,
    /// Drag the corners of a box independently.
    Distort,
    /// Copy one part of a bitmap over another, or heal with it.
    Clone,
    /// Lighten, darken, sharpen or soften parts of a bitmap.
    Retouch,
    /// Paint on a bitmap.
    Paint,
    /// Erase from a bitmap.
    Eraser,
    /// Fill an area of a bitmap.
    Bucket,
    /// Select a rectangle of pixels.
    Marquee,
    /// Draw an Auto Shape.
    #[serde(rename = "autoShape")]
    AutoShape,
    /// Select pixels by drawing around them.
    Lasso,
    /// Select an oval of pixels.
    #[serde(rename = "ovalMarquee")]
    OvalMarquee,
    /// Select pixels by clicking the corners of a polygon.
    #[serde(rename = "polygonLasso")]
    PolygonLasso,
    /// Select connected pixels of like color.
    Wand,
    /// Mark out parts of the canvas to export.
    Slice,
}

/// Keys held during a pointer event.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Modifiers {
    /// Constrain, or add to the selection.
    pub shift: bool,
    /// Duplicate, draw from the center, or break a smooth point.
    pub alt: bool,
}

/// A handle of the selection box, as fractions of it: (0, 0) top left, (1, 1) bottom right.
type Corner = (f64, f64);

const CORNERS: [Corner; 8] = [
    (0.0, 0.0),
    (0.5, 0.0),
    (1.0, 0.0),
    (1.0, 0.5),
    (1.0, 1.0),
    (0.5, 1.0),
    (0.0, 1.0),
    (0.0, 0.5),
];

/// Screen pixels within which a handle is grabbed.
const GRAB: f64 = 7.0;
/// Screen pixels the pointer must travel before a press becomes a drag.
const SLOP: f64 = 3.0;

/// The box around the selection, possibly turned.
pub(crate) struct Frame {
    /// The box in its own coordinates.
    rect: Rect,
    /// From those coordinates into the document.
    to_world: Affine,
}

impl Frame {
    fn at(&self, (fx, fy): Corner) -> Point {
        self.to_world
            * Point::new(
                self.rect.x0 + self.rect.width() * fx,
                self.rect.y0 + self.rect.height() * fy,
            )
    }

    fn outline(&self) -> BezPath {
        self.to_world * self.rect.to_path(0.1)
    }

    /// The rotate handle, out beyond the top edge.
    fn rotator(&self, zoom: f64) -> Point {
        let (top, bottom) = (self.at((0.5, 0.0)), self.at((0.5, 1.0)));
        let out = top - bottom;
        let out = if out.hypot() > 1e-9 {
            out / out.hypot()
        } else {
            Vec2::new(0.0, -1.0)
        };
        top + out * (22.0 / zoom)
    }
}

enum Kind {
    Move,
    Resize(Corner),
    Rotate,
    Marquee {
        keep: Vec<NodeId>,
    },
    Create {
        id: NodeId,
    },
    Freehand {
        id: NodeId,
        points: Vec<Point>,
    },
    PenHandle {
        id: NodeId,
    },
    Anchor {
        id: NodeId,
        at: (usize, usize),
    },
    Handle {
        id: NodeId,
        at: (usize, usize),
        out: bool,
    },
    GradientEnd {
        id: NodeId,
        stroke: bool,
        /// 0 the start, 1 the end, 2 the second handle.
        end: u8,
    },
    AutoHandle {
        id: NodeId,
        index: usize,
    },
    Radius {
        id: NodeId,
    },
    Crop {
        id: NodeId,
        corner: Corner,
    },
    Guide {
        index: usize,
    },
    Knife,
    /// The path to reshape, already given the extra points it needs.
    Reshape {
        id: NodeId,
        path: Path,
    },
    Paint,
    Distort {
        from: Box<Distortion>,
        corner: usize,
    },
    PixelBox {
        id: NodeId,
    },
    Lasso {
        id: NodeId,
        points: Vec<Point>,
    },
    Slice,
}

/// The corners of a box, or points around the oval inside it.
fn area_outline(r: Rect, oval: bool) -> Vec<Point> {
    if !oval {
        return vec![
            r.origin(),
            Point::new(r.x1, r.y0),
            Point::new(r.x1, r.y1),
            Point::new(r.x0, r.y1),
        ];
    }
    let (centre, a, b) = (r.center(), r.width() / 2.0, r.height() / 2.0);
    (0..180)
        .map(|i| {
            let (sin, cos) = (f64::from(i) * std::f64::consts::TAU / 180.0).sin_cos();
            centre + Vec2::new(a * cos, b * sin)
        })
        .collect()
}

pub(crate) struct Drag {
    kind: Kind,
    start: Point,
    /// Where the pointer last was.
    now: Point,
    before: Document,
    selection: Vec<NodeId>,
    moved: bool,
}

impl Session {
    /// Changes the tool, finishing any path in progress.
    pub fn set_tool(&mut self, tool: Tool) {
        self.cancel();
        self.finish_pen();
        self.anchor = None;
        self.polygon.clear();
        self.tool = tool;
    }

    pub(crate) fn frame(&self) -> Option<Frame> {
        match self.selection[..] {
            [id] => {
                let node = self.document.node(id)?;
                Some(Frame {
                    rect: node.local_box()?,
                    to_world: self.document.world_transform(id),
                })
            }
            _ => Some(Frame {
                rect: self.selection_bounds()?,
                to_world: Affine::IDENTITY,
            }),
        }
    }

    /// The selected path node, if exactly one shape is selected.
    fn path_target(&self) -> Option<(NodeId, Path, Affine)> {
        let [id] = self.selection[..] else {
            return None;
        };
        let node = self.document.node(id)?;
        let Content::Shape { geometry, .. } = &node.content else {
            return None;
        };
        let path = match geometry {
            Geometry::Path { path } => path.clone(),
            other => Path::from_bez(&other.outline()),
        };
        Some((id, path, self.document.world_transform(id)))
    }

    /// Replaces a shape's geometry with a path, which drops settings such as corner radius.
    fn set_path(&mut self, id: NodeId, new: Path) {
        self.document.update(id, |node| {
            if let Content::Shape { geometry, .. } = &mut node.content {
                *geometry = Geometry::Path { path: new };
            }
        });
    }

    fn radius_knob(&self) -> Option<(NodeId, Point)> {
        let [id] = self.selection[..] else {
            return None;
        };
        let node = self.document.node(id)?;
        let Content::Shape {
            geometry:
                Geometry::Rect {
                    width,
                    height,
                    radius,
                },
            ..
        } = &node.content
        else {
            return None;
        };
        let inset = radius.clamp(0.0, width.min(*height) / 2.0);
        Some((
            id,
            self.document.world_transform(id) * Point::new(inset, inset),
        ))
    }

    /// The handles of the selected Auto Shape, in document coordinates.
    fn auto_handles(&self) -> Option<(NodeId, Vec<Point>)> {
        let [id] = self.selection[..] else {
            return None;
        };
        let Content::Shape {
            geometry:
                Geometry::Auto {
                    shape,
                    width,
                    height,
                    p,
                },
            ..
        } = &self.document.node(id)?.content
        else {
            return None;
        };
        let to_world = self.document.world_transform(id);
        let handles = shape.handles(*width, *height, *p);
        Some((id, handles.into_iter().map(|h| to_world * h).collect()))
    }

    fn gradient_ends(&self) -> Option<(NodeId, bool, Point, Point)> {
        let [id] = self.selection[..] else {
            return None;
        };
        let node = self.document.node(id)?;
        let style = node.style()?;
        let ends = |p: &Paint| match p {
            Paint::Linear { from, to, .. }
            | Paint::Radial { from, to, .. }
            | Paint::Shaped { from, to, .. } => Some((*from, *to)),
            Paint::Solid { .. } | Paint::Pattern { .. } => None,
        };
        let (stroke, (from, to)) = style
            .fill
            .as_ref()
            .and_then(ends)
            .map(|e| (false, e))
            .or_else(|| {
                style
                    .stroke
                    .as_ref()
                    .and_then(|s| ends(&s.paint))
                    .map(|e| (true, e))
            })?;
        let b = node.local_box()?;
        let place = |f: Point| {
            self.document.world_transform(id)
                * Point::new(b.x0 + f.x * b.width(), b.y0 + f.y * b.height())
        };
        Some((id, stroke, place(from), place(to)))
    }

    /// Where the second handle of a shaped gradient ends, square to the first.
    fn gradient_cross(&self) -> Option<Point> {
        let (id, stroke, _, _) = self.gradient_ends()?;
        let node = self.document.node(id)?;
        let style = node.style()?;
        let paint = if stroke {
            style.stroke.as_ref().map(|s| &s.paint)
        } else {
            style.fill.as_ref()
        };
        let Some(Paint::Shaped {
            shape,
            from,
            to,
            cross,
            ..
        }) = paint
        else {
            return None;
        };
        if *shape == GradientShape::Contour {
            return None;
        }
        let b = node.local_box()?;
        let place = |f: &Point| Point::new(b.x0 + f.x * b.width(), b.y0 + f.y * b.height());
        let axis = place(to) - place(from);
        let end = place(from) + Vec2::new(-axis.y, axis.x) * *cross;
        Some(self.document.world_transform(id) * end)
    }

    /// The pointer was pressed at document point `p`. `zoom` is screen pixels per document pixel.
    pub fn pointer_down(&mut self, p: Point, mods: Modifiers, zoom: f64) {
        self.cancel();
        let near = |a: Point| a.distance(p) * zoom <= GRAB;
        let kind = match self.tool {
            Tool::Select => self.press_select(p, mods, zoom),
            Tool::Points => self.press_points(p, zoom),
            Tool::Gradient => match self.gradient_ends() {
                Some((id, stroke, from, to))
                    if near(to) || near(from) || self.gradient_cross().is_some_and(near) =>
                {
                    Some(Kind::GradientEnd {
                        id,
                        stroke,
                        end: if near(to) {
                            1
                        } else if near(from) {
                            0
                        } else {
                            2
                        },
                    })
                }
                _ => {
                    self.selection = self.hit(p, GRAB / zoom / 2.0).into_iter().collect();
                    None
                }
            },
            Tool::Crop => self.press_crop(p, zoom),
            Tool::Text => match self.hit(p, 2.0 / zoom) {
                Some(id)
                    if matches!(
                        self.document.node(id).map(|n| &n.content),
                        Some(Content::Text { .. })
                    ) =>
                {
                    self.selection = vec![id];
                    self.edit_text = Some(id);
                    None
                }
                _ => Some(self.press_create(p, zoom)),
            },
            Tool::Pen => self.press_pen(p, zoom),
            Tool::Knife => Some(Kind::Knife),
            Tool::Distort => self.press_distort(p, zoom),
            Tool::Reshape => self.press_reshape(p, zoom),
            Tool::Slice => Some(Kind::Slice),
            Tool::Paint | Tool::Eraser | Tool::Retouch => self.press_paint(p),
            // Option picks where to copy from.
            Tool::Clone if mods.alt => {
                self.clone_from = Some((p, None));
                None
            }
            Tool::Clone if self.clone_from.is_some() => self.press_paint(p),
            Tool::Clone => None,
            Tool::Bucket => {
                if let Some(id) = self.paint_target(p, false) {
                    self.edit("Fill", |s| {
                        s.bucket(id, p);
                        true
                    });
                }
                None
            }
            Tool::Wand => {
                if let Some(id) = self.select_target(p) {
                    self.wand(id, p, mods.shift);
                }
                None
            }
            Tool::Marquee | Tool::OvalMarquee => {
                self.select_target(p).map(|id| Kind::PixelBox { id })
            }
            Tool::PolygonLasso => {
                self.polygon_click(p, mods, zoom);
                None
            }
            Tool::Lasso => self.select_target(p).map(|id| Kind::Lasso {
                id,
                points: vec![p],
            }),
            _ => Some(self.press_create(p, zoom)),
        };
        if let Some(kind) = kind {
            // `before` for a new object was stored by the press itself.
            let (before, selection) = self.drag.take().map_or_else(
                || (self.document.clone(), self.selection.clone()),
                |d| (d.before, d.selection),
            );
            self.drag = Some(Drag {
                kind,
                start: p,
                now: p,
                before,
                selection,
                moved: false,
            });
        }
    }

    /// Remembers the document before a press that changes it at once.
    fn keep_before(&mut self) {
        self.drag = Some(Drag {
            kind: Kind::Move,
            start: Point::ZERO,
            now: Point::ZERO,
            before: self.document.clone(),
            selection: self.selection.clone(),
            moved: false,
        });
    }

    fn press_select(&mut self, p: Point, mods: Modifiers, zoom: f64) -> Option<Kind> {
        let near = |a: Point| a.distance(p) * zoom <= GRAB;
        // An Auto Shape's handles win over the resize handles.
        if let Some((id, handles)) = self.auto_handles()
            && let Some(index) = handles.iter().position(|&h| near(h))
        {
            return Some(Kind::AutoHandle { id, index });
        }
        if let Some(frame) = self.frame() {
            if let Some((id, knob)) = self.radius_knob() {
                // The knob sits on the corner when the radius is zero; the resize handle wins.
                if near(knob) && !near(frame.at((0.0, 0.0))) {
                    return Some(Kind::Radius { id });
                }
            }
            if near(frame.rotator(zoom)) {
                return Some(Kind::Rotate);
            }
            if let Some(&corner) = CORNERS.iter().find(|&&c| near(frame.at(c))) {
                return Some(Kind::Resize(corner));
            }
        }
        match self.hit(p, GRAB / zoom / 2.0) {
            Some(id) => {
                if mods.shift {
                    if let Some(at) = self.selection.iter().position(|&s| s == id) {
                        self.selection.remove(at);
                        return None;
                    }
                    self.selection.push(id);
                } else if !self.selection.contains(&id) {
                    self.selection = vec![id];
                }
                if mods.alt {
                    self.keep_before();
                    self.duplicate_selection(Vec2::ZERO);
                }
                Some(Kind::Move)
            }
            None => {
                if let Some(index) = self.guide_at(p, zoom) {
                    return Some(Kind::Guide { index });
                }
                let keep = if mods.shift {
                    self.selection.clone()
                } else {
                    Vec::new()
                };
                self.selection = keep.clone();
                Some(Kind::Marquee { keep })
            }
        }
    }

    fn guide_at(&self, p: Point, zoom: f64) -> Option<usize> {
        self.document.guides.iter().position(|g| {
            let along = if g.vertical { p.x } else { p.y };
            (along - g.position).abs() * zoom <= 4.0
        })
    }

    fn press_points(&mut self, p: Point, zoom: f64) -> Option<Kind> {
        let near = |a: Point| a.distance(p) * zoom <= GRAB;
        if let Some((id, path, to_world)) = self.path_target() {
            // Handles of the selected anchor come first: they can sit close to it.
            if let Some((s, i)) = self.anchor
                && let Some(a) = path.subpaths.get(s).and_then(|sp| sp.anchors.get(i))
            {
                for (handle, out) in [(a.handle_out, true), (a.handle_in, false)] {
                    if handle != a.point && near(to_world * handle) {
                        return Some(Kind::Handle {
                            id,
                            at: (s, i),
                            out,
                        });
                    }
                }
            }
            for (s, sub) in path.subpaths.iter().enumerate() {
                if let Some(i) = sub.anchors.iter().position(|a| near(to_world * a.point)) {
                    self.anchor = Some((s, i));
                    return Some(Kind::Anchor { id, at: (s, i) });
                }
            }
            if to_world.determinant().abs() > 1e-12 {
                let local = to_world.inverse() * p;
                let reach = GRAB / zoom / to_world.determinant().abs().sqrt();
                if let Some((s, i, t, d)) = paths::nearest_segment(&path, local)
                    && d <= reach
                {
                    let mut path = path;
                    if let Some(added) = paths::split(&mut path, s, i, t) {
                        self.keep_before();
                        self.set_path(id, path);
                        self.anchor = Some((s, added));
                        return Some(Kind::Anchor { id, at: (s, added) });
                    }
                }
            }
        }
        self.anchor = None;
        self.selection = self.hit(p, GRAB / zoom / 2.0).into_iter().collect();
        None
    }

    fn press_paint(&mut self, p: Point) -> Option<Kind> {
        self.keep_before();
        let erase = self.tool == Tool::Eraser;
        let Some(id) = self.paint_target(p, self.tool == Tool::Paint) else {
            self.drag = None;
            return None;
        };
        // Erasing from a placed picture hides it with a mask, leaving the picture itself.
        if erase && self.raster(id).is_none() && self.is_picture(id) {
            self.erase_mask(id);
        }
        self.begin_stroke(id, p, erase);
        Some(Kind::Paint)
    }

    /// A corner of the polygon lasso; a click on the first one closes it.
    fn polygon_click(&mut self, p: Point, mods: Modifiers, zoom: f64) {
        let closes = self.polygon.len() > 2
            && self
                .polygon
                .first()
                .is_some_and(|f| f.distance(p) * zoom <= GRAB);
        if closes {
            self.close_polygon(mods.shift);
            return;
        }
        if self.polygon.is_empty() {
            if self.select_target(p).is_none() {
                return;
            }
        } else if self
            .polygon
            .last()
            .is_some_and(|l| l.distance(p) * zoom < 1.0)
        {
            return;
        }
        self.polygon.push(p);
    }

    pub(crate) fn close_polygon(&mut self, add: bool) {
        let points = std::mem::take(&mut self.polygon);
        if let [id] = self.selection[..]
            && points.len() > 2
        {
            self.select_area(id, &points, add);
        }
    }

    fn press_crop(&mut self, p: Point, zoom: f64) -> Option<Kind> {
        let near = |a: Point| a.distance(p) * zoom <= GRAB * 1.5;
        if let [id] = self.selection[..]
            && matches!(
                self.document.node(id).map(|n| &n.content),
                Some(Content::Image { .. })
            )
        {
            let frame = self.frame()?;
            if let Some(&corner) = CORNERS.iter().find(|&&c| near(frame.at(c))) {
                return Some(Kind::Crop { id, corner });
            }
        }
        self.selection = self.hit(p, 0.0).into_iter().collect();
        None
    }

    /// Adds a new node to the active layer or group, placed at a document point.
    fn add_at(&mut self, name: &str, content: Content, at: Point) -> NodeId {
        let parent = self.target();
        let to_world = self.document.world_transform(parent);
        let mut node = self.document.new_node(name, content);
        if to_world.determinant().abs() > 1e-12 {
            node.transform = to_world.inverse() * Affine::translate(at.to_vec2());
        }
        let id = node.id;
        self.document.insert(Some(parent), None, Arc::new(node));
        id
    }

    fn press_create(&mut self, p: Point, zoom: f64) -> Kind {
        self.keep_before();
        let targets = Targets::collect(&self.document, &[]);
        let p = match self.tool {
            Tool::Pencil | Tool::Brush => p,
            _ => self.snap_point(&targets, p, zoom),
        };
        let set = &self.settings;
        let shape = |geometry| Content::shape(geometry, set.style.clone());
        let line = |stroke| {
            Content::shape(
                Geometry::Path {
                    path: Path::default(),
                },
                Style {
                    fill: None,
                    stroke: Some(stroke),
                },
            )
        };
        let (name, content) = match self.tool {
            Tool::Ellipse => (
                "Ellipse",
                shape(Geometry::Ellipse {
                    width: 0.0,
                    height: 0.0,
                }),
            ),
            Tool::Polygon => (
                "Polygon",
                shape(Geometry::Polygon {
                    width: 0.0,
                    height: 0.0,
                    sides: set.sides,
                }),
            ),
            Tool::Star => (
                "Star",
                shape(Geometry::Star {
                    width: 0.0,
                    height: 0.0,
                    points: set.points,
                    inner: set.inner,
                }),
            ),
            Tool::AutoShape => {
                let geometry = Geometry::Auto {
                    shape: set.auto,
                    width: 0.0,
                    height: 0.0,
                    p: set.auto.start(),
                };
                let content = if set.auto.is_open() {
                    Content::shape(
                        geometry,
                        Style {
                            fill: None,
                            stroke: Some(set.line.clone()),
                        },
                    )
                } else {
                    shape(geometry)
                };
                ("Auto shape", content)
            }
            Tool::Line => ("Line", line(set.line.clone())),
            Tool::Pencil => ("Path", line(set.line.clone())),
            Tool::Brush => ("Brush stroke", line(set.brush.clone())),
            Tool::Text => {
                let text = TextSpec {
                    text: String::new(),
                    font: set.font.clone(),
                    weight: 400,
                    italic: false,
                    size: set.text_size,
                    line_height: 1.2,
                    spacing: 0.0,
                    align: TextAlign::Left,
                    underline: false,
                    width: None,
                    along: None,
                    runs: Vec::new(),
                    measured: (0.0, 0.0),
                    options: Default::default(),
                };
                let fill = set
                    .style
                    .fill
                    .clone()
                    .or_else(|| Some(Paint::solid(flare_model::Color::BLACK)));
                (
                    "Text",
                    Content::Text {
                        text,
                        style: Style { fill, stroke: None },
                    },
                )
            }
            _ => (
                "Rectangle",
                shape(Geometry::Rect {
                    width: 0.0,
                    height: 0.0,
                    radius: set.radius,
                }),
            ),
        };
        let freehand = matches!(self.tool, Tool::Pencil | Tool::Brush | Tool::Line);
        // Paths keep document coordinates inside; shapes are placed by their transform.
        let id = self.add_at(name, content, if freehand { Point::ZERO } else { p });
        self.selection = vec![id];
        match self.tool {
            Tool::Pencil | Tool::Brush => Kind::Freehand {
                id,
                points: vec![p],
            },
            _ => Kind::Create { id },
        }
    }

    /// Picks the path to reshape: the selected one, or the one under the pointer. A shape
    /// becomes a path first.
    fn press_reshape(&mut self, p: Point, zoom: f64) -> Option<Kind> {
        let radius = self.settings.reshape_size / 2.0;
        let shape = |s: &Session, id: NodeId| match &s.document.node(id)?.content {
            Content::Shape { .. } => Some(id),
            _ => None,
        };
        let id = match self.selection[..] {
            [id] if shape(self, id).is_some() && self.document.is_editable(id) => id,
            _ => shape(self, self.hit(p, radius.max(GRAB / zoom))?)?,
        };
        self.selection = vec![id];
        let node = self.document.node(id)?;
        let Content::Shape { geometry, .. } = &node.content else {
            return None;
        };
        let mut path = match geometry {
            Geometry::Path { path } => path.clone(),
            other => Path::from_bez(&other.outline()),
        };
        let to_world = self.document.world_transform(id);
        crate::paths::refine(&mut path, to_world, p, radius);
        self.keep_before();
        Some(Kind::Reshape { id, path })
    }

    /// Moves the points near `at` along with the pointer, those nearest the most.
    fn reshape(&mut self, id: NodeId, path: &Path, at: Point, by: Vec2) {
        let to_world = self.document.world_transform(id);
        if to_world.determinant().abs() < 1e-12 {
            return;
        }
        let to_local = to_world.inverse();
        let radius = self.settings.reshape_size / 2.0;
        let mut path = path.clone();
        path.map(|q| {
            let world = to_world * q;
            let near = (1.0 - (world.distance(at) / radius).powi(2)).max(0.0);
            to_local * (world + by * (near * near))
        });
        self.document.update(id, |n| {
            if let Content::Shape { geometry, .. } = &mut n.content {
                *geometry = Geometry::Path { path };
            }
        });
    }

    /// Takes hold of a corner; elsewhere, picks what to distort.
    fn press_distort(&mut self, p: Point, zoom: f64) -> Option<Kind> {
        if let Some(from) = self.distortion()
            && let Some(corner) = from
                .corners
                .iter()
                .position(|c| c.distance(p) * zoom <= GRAB)
        {
            self.keep_before();
            return Some(Kind::Distort {
                from: Box::new(from),
                corner,
            });
        }
        self.selection = self.hit(p, GRAB / zoom).into_iter().collect();
        None
    }

    fn press_pen(&mut self, p: Point, zoom: f64) -> Option<Kind> {
        if let Some(id) = self.pen.filter(|&id| self.document.node(id).is_some()) {
            let (mut path, to_world) = self.pen_path(id)?;
            let local = to_world.inverse() * p;
            let sub = path.subpaths.first_mut()?;
            if sub.anchors.len() > 1 && (to_world * sub.anchors[0].point).distance(p) * zoom <= GRAB
            {
                self.keep_before();
                sub.closed = true;
                self.set_path(id, path);
                self.document.update(id, |n| {
                    if let Some(style) = n.style_mut()
                        && style.fill.is_none()
                    {
                        style.fill = self.settings.style.fill.clone();
                    }
                });
                self.pen = None;
                return Some(Kind::Move);
            }
            self.keep_before();
            sub.anchors.push(Anchor::corner(local));
            self.set_path(id, path);
            return Some(Kind::PenHandle { id });
        }
        self.keep_before();
        let content = Content::shape(
            Geometry::Path {
                path: Path::single(vec![Anchor::corner(p)], false),
            },
            Style {
                fill: None,
                stroke: Some(self.settings.line.clone()),
            },
        );
        let id = self.add_at("Path", content, Point::ZERO);
        self.selection = vec![id];
        self.pen = Some(id);
        Some(Kind::PenHandle { id })
    }

    fn pen_path(&self, id: NodeId) -> Option<(Path, Affine)> {
        let node = self.document.node(id)?;
        match &node.content {
            Content::Shape {
                geometry: Geometry::Path { path },
                ..
            } => Some((path.clone(), self.document.world_transform(id))),
            _ => None,
        }
    }

    /// Ends the path the pen is drawing; a single point is thrown away.
    pub(crate) fn finish_pen(&mut self) {
        let Some(id) = self.pen.take() else {
            return;
        };
        if self
            .pen_path(id)
            .is_some_and(|(p, _)| p.subpaths.first().is_none_or(|s| s.anchors.len() < 2))
        {
            self.document.remove(id);
            self.selection.clear();
        }
    }

    /// The pointer moved while pressed.
    pub fn pointer_move(&mut self, p: Point, mods: Modifiers, zoom: f64) {
        let Some(mut drag) = self.drag.take() else {
            return;
        };
        if !drag.moved && drag.start.distance(p) * zoom < SLOP {
            self.drag = Some(drag);
            return;
        }
        drag.moved = true;
        drag.now = p;
        self.apply_drag(&mut drag, p, mods, zoom);
        self.drag = Some(drag);
    }

    fn apply_drag(&mut self, drag: &mut Drag, p: Point, mods: Modifiers, zoom: f64) {
        let start = drag.start;
        match &mut drag.kind {
            Kind::Move => {
                self.document = drag.before.clone();
                // Alt-drag copies were made after `before` was stored.
                if self
                    .selection
                    .iter()
                    .any(|&id| self.document.node(id).is_none())
                {
                    self.selection = drag.selection.clone();
                    self.duplicate_selection(Vec2::ZERO);
                }
                let mut by = p - start;
                if mods.shift {
                    if by.x.abs() > by.y.abs() {
                        by.y = 0.0;
                    } else {
                        by.x = 0.0;
                    }
                }
                if let Some(bounds) = self.selection_bounds() {
                    let targets = Targets::collect(&self.document, &self.selection);
                    by += self.snap_move(&targets, bounds + by, zoom);
                }
                translate(&mut self.document, &self.selection.clone(), by);
            }
            Kind::Resize(corner) => {
                let corner = *corner;
                self.document = drag.before.clone();
                self.resize_by(corner, p, mods, zoom);
            }
            Kind::Rotate => {
                self.document = drag.before.clone();
                let Some(bounds) = self.frame().map(|f| f.at((0.5, 0.5))) else {
                    return;
                };
                let angle = |q: Point| (q - bounds).atan2();
                let mut by = angle(p) - angle(start);
                if mods.shift {
                    let step = std::f64::consts::PI / 12.0;
                    by = (by / step).round() * step;
                }
                for id in self.selection.clone() {
                    apply_world(&mut self.document, id, Affine::rotate_about(by, bounds));
                }
            }
            Kind::Marquee { keep } => {
                let area = Rect::from_points(start, p);
                let inside: Vec<NodeId> = match self.scope {
                    Some(group) => {
                        let to_world = self.document.world_transform(group);
                        touched(self.document.children(Some(group)), area, to_world)
                    }
                    None => self
                        .document
                        .layers
                        .iter()
                        .filter(|l| l.visible && !l.locked)
                        .flat_map(|l| touched(l.children(), area, l.transform))
                        .collect(),
                };
                self.selection = keep.clone();
                self.selection
                    .extend(inside.into_iter().filter(|id| !keep.contains(id)));
            }
            Kind::Create { id } => {
                let id = *id;
                self.shape_to(id, start, p, mods, zoom);
            }
            Kind::Freehand { id, points } => {
                if points.last().is_none_or(|l| l.distance(p) * zoom >= 1.5) {
                    points.push(p);
                }
                let mut bez = BezPath::new();
                bez.move_to(points[0]);
                points[1..].iter().for_each(|&q| bez.line_to(q));
                let path = Path::from_bez(&bez);
                let id = *id;
                self.set_path(id, path);
            }
            Kind::PenHandle { id } => {
                let id = *id;
                let Some((mut path, to_world)) = self.pen_path(id) else {
                    return;
                };
                let local = to_world.inverse() * p;
                if let Some(a) = path.subpaths.first_mut().and_then(|s| s.anchors.last_mut()) {
                    a.handle_out = local;
                    a.handle_in = a.point - (local - a.point);
                    a.smooth = true;
                }
                self.set_path(id, path);
            }
            Kind::Anchor { id, at } | Kind::Handle { id, at, .. } => {
                let (id, (s, i)) = (*id, *at);
                let out = match drag.kind {
                    Kind::Handle { out, .. } => Some(out),
                    _ => None,
                };
                let Some((_, mut path, to_world)) = self.path_target() else {
                    return;
                };
                if to_world.determinant().abs() < 1e-12 {
                    return;
                }
                let local = to_world.inverse() * p;
                if let Some(a) = path
                    .subpaths
                    .get_mut(s)
                    .and_then(|sp| sp.anchors.get_mut(i))
                {
                    match out {
                        None => {
                            let by = local - a.point;
                            a.point += by;
                            a.handle_in += by;
                            a.handle_out += by;
                        }
                        Some(out) => {
                            let (this, other) = if out {
                                (&mut a.handle_out, &mut a.handle_in)
                            } else {
                                (&mut a.handle_in, &mut a.handle_out)
                            };
                            *this = local;
                            if mods.alt {
                                a.smooth = false;
                            } else if a.smooth {
                                let length = (*other - a.point).hypot();
                                let dir = a.point - local;
                                if dir.hypot() > 1e-9 {
                                    *other = a.point + dir / dir.hypot() * length;
                                }
                            }
                        }
                    }
                }
                self.set_path(id, path);
            }
            Kind::GradientEnd { id, stroke, end } => {
                let (id, stroke, end) = (*id, *stroke, *end);
                let to_world = self.document.world_transform(id);
                if to_world.determinant().abs() < 1e-12 {
                    return;
                }
                let local = to_world.inverse() * p;
                self.document.update(id, |node| {
                    let Some(b) = node.local_box() else {
                        return;
                    };
                    let f = Point::new(
                        (local.x - b.x0) / b.width().max(1e-9),
                        (local.y - b.y0) / b.height().max(1e-9),
                    );
                    let Some(style) = node.style_mut() else {
                        return;
                    };
                    let paint = if stroke {
                        style.stroke.as_mut().map(|s| &mut s.paint)
                    } else {
                        style.fill.as_mut()
                    };
                    match paint {
                        Some(
                            Paint::Linear { from, to, .. }
                            | Paint::Radial { from, to, .. }
                            | Paint::Shaped { from, to, .. },
                        ) if end < 2 => *(if end == 1 { to } else { from }) = f,
                        Some(Paint::Shaped {
                            from, to, cross, ..
                        }) => {
                            let place = |f: &Point| {
                                Point::new(b.x0 + f.x * b.width(), b.y0 + f.y * b.height())
                            };
                            let axis = place(to) - place(from);
                            let square = Vec2::new(-axis.y, axis.x);
                            let out = (local - place(from)).dot(square);
                            *cross = (out.abs() / axis.hypot2().max(1e-9)).clamp(0.05, 20.0);
                        }
                        _ => {}
                    }
                });
            }
            Kind::AutoHandle { id, index } => {
                let (id, index) = (*id, *index);
                let to_world = self.document.world_transform(id);
                if to_world.determinant().abs() < 1e-12 {
                    return;
                }
                let local = to_world.inverse() * p;
                self.document.update(id, |node| {
                    if let Content::Shape {
                        geometry:
                            Geometry::Auto {
                                shape,
                                width,
                                height,
                                p,
                            },
                        ..
                    } = &mut node.content
                    {
                        *p = shape.drag(index, local, *width, *height, *p);
                    }
                });
            }
            Kind::Radius { id } => {
                let id = *id;
                let to_world = self.document.world_transform(id);
                if to_world.determinant().abs() < 1e-12 {
                    return;
                }
                let local = to_world.inverse() * p;
                self.document.update(id, |node| {
                    if let Content::Shape {
                        geometry:
                            Geometry::Rect {
                                width,
                                height,
                                radius,
                            },
                        ..
                    } = &mut node.content
                    {
                        *radius = local
                            .x
                            .min(local.y)
                            .clamp(0.0, width.min(*height) / 2.0)
                            .round();
                    }
                });
            }
            Kind::Crop { id, corner } => {
                let (id, corner) = (*id, *corner);
                self.document = drag.before.clone();
                self.crop_to(id, corner, p);
            }
            // The cut happens on release; until then only its line shows.
            Kind::Knife | Kind::PixelBox { .. } | Kind::Slice => {}
            Kind::Paint => self.extend_stroke(p),
            Kind::Distort { from, corner } => {
                let mut corners = from.corners;
                corners[*corner] += p - start;
                // Crossed or flat corners are refused, which leaves the objects as they were.
                self.apply_distortion(from, corners);
            }
            Kind::Reshape { id, path } => {
                self.document = drag.before.clone();
                self.reshape(*id, path, start, p - start);
            }
            Kind::Lasso { points, .. } => {
                if points.last().is_none_or(|l| l.distance(p) * zoom >= 2.0) {
                    points.push(p);
                }
            }
            Kind::Guide { index } => {
                if let Some(g) = self.document.guides.get_mut(*index) {
                    g.position = (if g.vertical { p.x } else { p.y }).round();
                }
            }
        }
    }

    fn resize_by(&mut self, corner: Corner, p: Point, mods: Modifiers, zoom: f64) {
        let Some(frame) = self.frame() else {
            return;
        };
        if frame.to_world.determinant().abs() < 1e-12 {
            return;
        }
        let targets = Targets::collect(&self.document, &self.selection);
        let p = self.snap_point(&targets, p, zoom);
        let r = frame.rect;
        let local = frame.to_world.inverse() * p;
        // The opposite handle, or the middle, stays where it is.
        let fixed = |f: f64, lo: f64, size: f64| {
            if mods.alt {
                lo + size / 2.0
            } else {
                lo + size * (1.0 - f)
            }
        };
        let anchor = Point::new(
            fixed(corner.0, r.x0, r.width()),
            fixed(corner.1, r.y0, r.height()),
        );
        let handle = Point::new(r.x0 + r.width() * corner.0, r.y0 + r.height() * corner.1);
        let factor = |f: f64, to: f64, from: f64, base: f64| {
            if f == 0.5 || (from - base).abs() < 1e-9 {
                1.0
            } else {
                (to - base) / (from - base)
            }
        };
        let mut kx = factor(corner.0, local.x, handle.x, anchor.x);
        let mut ky = factor(corner.1, local.y, handle.y, anchor.y);
        if mods.shift {
            let k = if corner.0 == 0.5 {
                ky.abs()
            } else if corner.1 == 0.5 {
                kx.abs()
            } else {
                kx.abs().max(ky.abs())
            };
            kx = k * if kx < 0.0 { -1.0 } else { 1.0 };
            ky = k * if ky < 0.0 { -1.0 } else { 1.0 };
        }
        let scaled = |q: Point| {
            Point::new(
                anchor.x + (q.x - anchor.x) * kx,
                anchor.y + (q.y - anchor.y) * ky,
            )
        };
        match self.selection[..] {
            [id] => {
                let new = (scaled(r.origin()), scaled(Point::new(r.x1, r.y1)));
                self.document.update(id, |node| resize_local(node, r, new));
            }
            _ => {
                let by = Affine::translate(anchor.to_vec2())
                    * Affine::scale_non_uniform(kx, ky)
                    * Affine::translate(-anchor.to_vec2());
                for id in self.selection.clone() {
                    apply_world(&mut self.document, id, by);
                }
            }
        }
    }

    /// Drags an edge of a picture: the window onto the original changes, the picture stays put.
    fn crop_to(&mut self, id: NodeId, corner: Corner, p: Point) {
        let to_world = self.document.world_transform(id);
        let Some(Content::Image { image }) = self.document.node(id).map(|n| n.content.clone())
        else {
            return;
        };
        let Some(asset) = self.document.images.get(&image.image).cloned() else {
            return;
        };
        if to_world.determinant().abs() < 1e-12 {
            return;
        }
        let local = to_world.inverse() * p;
        // Canvas units per original pixel.
        let kx = image.width / image.crop.width().max(1e-9);
        let ky = image.height / image.crop.height().max(1e-9);
        let full = Rect::new(
            -image.crop.x0 * kx,
            -image.crop.y0 * ky,
            (f64::from(asset.width) - image.crop.x0) * kx,
            (f64::from(asset.height) - image.crop.y0) * ky,
        );
        let mut shown = Rect::new(0.0, 0.0, image.width, image.height);
        let x = local.x.clamp(full.x0, full.x1);
        let y = local.y.clamp(full.y0, full.y1);
        if corner.0 == 0.0 {
            shown.x0 = x.min(shown.x1 - kx);
        } else if corner.0 == 1.0 {
            shown.x1 = x.max(shown.x0 + kx);
        }
        if corner.1 == 0.0 {
            shown.y0 = y.min(shown.y1 - ky);
        } else if corner.1 == 1.0 {
            shown.y1 = y.max(shown.y0 + ky);
        }
        self.document.update(id, |node| {
            if let Content::Image { image } = &mut node.content {
                image.crop = Rect::new(
                    image.crop.x0 + shown.x0 / kx,
                    image.crop.y0 + shown.y0 / ky,
                    image.crop.x0 + shown.x1 / kx,
                    image.crop.y0 + shown.y1 / ky,
                );
                image.width = shown.width();
                image.height = shown.height();
                node.transform *= Affine::translate(shown.origin().to_vec2());
            }
        });
    }

    /// Sizes the shape or line being drawn.
    fn shape_to(&mut self, id: NodeId, start: Point, p: Point, mods: Modifiers, zoom: f64) {
        let targets = Targets::collect(&self.document, &[id]);
        let start = self.snap_point(&targets, start, zoom);
        let mut end = self.snap_point(&targets, p, zoom);
        let Some(node) = self.document.node(id) else {
            return;
        };
        if let Content::Shape {
            geometry: Geometry::Path { .. },
            ..
        } = node.content
        {
            if mods.shift {
                let v = end - start;
                let step = std::f64::consts::FRAC_PI_4;
                let angle = (v.atan2() / step).round() * step;
                end = start + Vec2::from_angle(angle) * v.hypot();
            }
            let from = if mods.alt {
                start - (end - start)
            } else {
                start
            };
            self.set_path(
                id,
                Path::single(vec![Anchor::corner(from), Anchor::corner(end)], false),
            );
            return;
        }
        let text = matches!(node.content, Content::Text { .. });
        let mut v = end - start;
        if mods.shift && !text {
            let side = v.x.abs().max(v.y.abs());
            v = Vec2::new(side.copysign(v.x), side.copysign(v.y));
        }
        let from = if mods.alt { start - v } else { start };
        let area = Rect::from_points(from, start + v);
        let parent = self.document.parent_transform(id);
        if parent.determinant().abs() < 1e-12 {
            return;
        }
        self.document.update(id, |node| {
            node.transform = parent.inverse() * Affine::translate(area.origin().to_vec2());
            match &mut node.content {
                Content::Shape { geometry, .. } => geometry.resize(area.size()),
                Content::Text { text, .. } => text.width = Some(area.width().max(text.size)),
                _ => {}
            }
        });
    }

    /// The pointer was released.
    pub fn pointer_up(&mut self, p: Point, mods: Modifiers, zoom: f64) {
        self.pointer_move(p, mods, zoom);
        let Some(drag) = self.drag.take() else {
            return;
        };
        self.snapped.clear();
        let label = match drag.kind {
            Kind::Marquee { .. } => return,
            Kind::Knife => {
                self.knife(drag.start, p);
                return;
            }
            Kind::Slice => {
                if drag.moved {
                    let (a, b) = (drag.start, p);
                    self.run(crate::Command::AddSlice {
                        x0: a.x,
                        y0: a.y,
                        x1: b.x,
                        y1: b.y,
                    });
                }
                return;
            }
            Kind::PixelBox { id } => {
                let r = Rect::from_points(drag.start, p);
                let corners = area_outline(r, self.tool == Tool::OvalMarquee);
                if drag.moved {
                    self.select_area(id, &corners, mods.shift);
                } else {
                    self.pixels = None;
                }
                return;
            }
            Kind::Lasso { id, points } => {
                if points.len() > 2 {
                    self.select_area(id, &points, mods.shift);
                } else {
                    self.pixels = None;
                }
                return;
            }
            Kind::Reshape { .. } => "Reshape",
            Kind::Distort { .. } => "Distort",
            Kind::Paint => {
                self.stroke = None;
                self.end_erasing();
                "Paint"
            }
            Kind::Move if drag.moved => "Move",
            Kind::Move => {
                if self.document.layers == drag.before.layers {
                    return;
                }
                "Change path"
            }
            Kind::Resize(_) => "Resize",
            Kind::Rotate => "Rotate",
            Kind::Radius { .. } => "Corner radius",
            Kind::AutoHandle { .. } => "Shape handle",
            Kind::Crop { .. } => "Crop",
            Kind::Anchor { .. } => "Move point",
            Kind::Handle { .. } => "Curve handle",
            Kind::GradientEnd { .. } => "Gradient",
            Kind::PenHandle { .. } => "Add point",
            Kind::Guide { index } => {
                // Dragged off the canvas, a guide is removed.
                if let Some(g) = self.document.guides.get(index) {
                    let limit = if g.vertical {
                        self.document.width
                    } else {
                        self.document.height
                    };
                    if g.position < 0.0 || g.position > limit {
                        self.document.guides.remove(index);
                    }
                }
                "Guide"
            }
            Kind::Create { id } => {
                let text = matches!(
                    self.document.node(id).map(|n| &n.content),
                    Some(Content::Text { .. })
                );
                if text {
                    // The words are typed next; the step is recorded when they arrive.
                    if !drag.moved {
                        self.document.update(id, |n| {
                            if let Content::Text { text, .. } = &mut n.content {
                                text.width = None;
                            }
                        });
                    }
                    self.edit_text = Some(id);
                    return;
                } else if !drag.moved {
                    // A click without a drag draws nothing.
                    self.document = drag.before;
                    self.selection = drag.selection;
                    return;
                }
                "Draw"
            }
            Kind::Freehand { id, points } => {
                if points.len() < 2 {
                    self.document = drag.before;
                    self.selection = drag.selection;
                    return;
                }
                self.set_path(id, paths::fit(&points, 1.5 / zoom));
                "Draw"
            }
        };
        if self.document.layers != drag.before.layers || self.document.guides != drag.before.guides
        {
            let label = match self.tool {
                Tool::Eraser => "Erase",
                Tool::Clone if self.settings.heal => "Heal",
                Tool::Clone => "Clone",
                Tool::Retouch => "Retouch",
                _ => label,
            };
            self.commit(label, drag.before, drag.selection);
            self.keep_distortion();
        }
    }

    /// Abandons a drag, restoring the document.
    pub fn cancel(&mut self) {
        if let Some(drag) = self.drag.take() {
            self.document = drag.before;
            self.selection = drag.selection;
        }
        self.snapped.clear();
        self.stroke = None;
        self.end_erasing();
    }

    /// A double click: enter a group, edit text or points, or finish a path.
    pub fn double_click(&mut self, p: Point, zoom: f64) {
        match self.tool {
            Tool::PolygonLasso => self.close_polygon(false),
            Tool::Pen => {
                self.finish_pen();
            }
            Tool::Points => {
                if let Some((id, path, to_world)) = self.path_target() {
                    let found = path.subpaths.iter().enumerate().find_map(|(s, sub)| {
                        let at = sub
                            .anchors
                            .iter()
                            .position(|a| (to_world * a.point).distance(p) * zoom <= GRAB);
                        at.map(|i| (s, i))
                    });
                    if let Some((s, i)) = found {
                        self.edit("Convert point", |session| {
                            let mut path = path;
                            paths::toggle_smooth(&mut path, s, i);
                            session.set_path(id, path);
                            true
                        });
                    }
                }
            }
            _ => {
                let Some(id) = self.hit(p, GRAB / zoom / 2.0) else {
                    self.leave_group();
                    return;
                };
                match self.document.node(id).map(|n| &n.content) {
                    Some(Content::Instance { symbol, .. }) => {
                        // Open the symbol's page to edit every instance at once.
                        let symbol = *symbol;
                        self.open_symbol(symbol);
                    }
                    Some(Content::Group { .. } | Content::Boolean { .. }) => {
                        self.scope = Some(id);
                        self.selection = self.hit(p, GRAB / zoom / 2.0).into_iter().collect();
                    }
                    Some(Content::Text { .. }) => {
                        self.selection = vec![id];
                        self.edit_text = Some(id);
                    }
                    Some(Content::Shape { .. }) => {
                        self.set_tool(Tool::Points);
                        self.selection = vec![id];
                    }
                    _ => {}
                }
            }
        }
    }

    fn open_symbol(&mut self, symbol: u32) {
        let pages = self.document.page_count();
        let now = self.document.page_index();
        for index in (0..pages).filter(|&i| i != now) {
            if self.document.go_to_page(index) {
                if self.document.symbol == Some(symbol) {
                    self.leave_page();
                    return;
                }
                self.document.go_to_page(now);
            }
        }
    }

    /// Steps out of the group being edited.
    pub(crate) fn leave_group(&mut self) {
        if let Some(group) = self.scope {
            self.scope = self
                .document
                .parent_of(group)
                .filter(|&p| self.document.parent_of(p).is_some());
            self.selection = vec![group];
        }
    }

    /// The box or lasso being dragged out to select pixels, closed up.
    pub(crate) fn dragged_area(&self) -> Option<Vec<Point>> {
        match &self.drag {
            Some(Drag {
                kind: Kind::PixelBox { .. },
                start,
                now,
                ..
            }) => {
                let r = Rect::from_points(*start, *now);
                let mut outline = area_outline(r, self.tool == Tool::OvalMarquee);
                outline.extend(outline.first().copied());
                Some(outline)
            }
            Some(Drag {
                kind: Kind::Lasso { points, .. },
                ..
            }) => Some(points.clone()),
            _ if !self.polygon.is_empty() => Some(self.polygon.clone()),
            _ => None,
        }
    }

    /// Outlines and handles to draw over the document.
    pub fn marks(&self, zoom: f64) -> Vec<Mark> {
        let mut marks = Vec::new();
        for guide in &self.document.guides {
            marks.push(Mark::Guide {
                vertical: guide.vertical,
                position: guide.position,
            });
        }
        for &(vertical, position) in &self.snapped {
            marks.push(Mark::Guide { vertical, position });
        }
        if let Some(b) = self.scope.and_then(|g| self.document.world_bounds(g)) {
            marks.push(Mark::Marquee(b));
        }
        if self.tool == Tool::Slice {
            marks.extend(self.document.slices.iter().map(|s| Mark::Marquee(s.area)));
            if let Some(Drag {
                kind: Kind::Slice,
                start,
                now,
                ..
            }) = &self.drag
            {
                marks.push(Mark::Marquee(Rect::from_points(*start, *now)));
            }
        }
        // A cross where cloning copies from.
        if self.tool == Tool::Clone
            && let Some((source, by)) = self.clone_from
        {
            let at = match (&self.drag, by) {
                (Some(drag), Some(by)) => drag.now + by,
                _ => source,
            };
            let arm = 7.0 / zoom;
            for way in [Vec2::new(arm, 0.0), Vec2::new(0.0, arm)] {
                marks.push(Mark::Line(at - way, at + way));
            }
        }
        if let (Tool::Reshape, Some(drag)) = (self.tool, &self.drag) {
            let area = Circle::new(drag.now, self.settings.reshape_size / 2.0);
            marks.push(Mark::Outline(area.to_path(0.1)));
        }
        if let Some(Drag {
            kind: Kind::Knife,
            start,
            now,
            ..
        }) = &self.drag
        {
            marks.push(Mark::Line(*start, *now));
        }
        for m in self.measures() {
            marks.push(Mark::Line(m.from.into(), m.to.into()));
        }
        if let Some(Drag {
            kind: Kind::Marquee { .. },
            start,
            now,
            ..
        }) = &self.drag
        {
            marks.push(Mark::Marquee(Rect::from_points(*start, *now)));
        }
        for &id in &self.selection {
            if let Some(outline) = self.document.node(id).and_then(Node::outline) {
                marks.push(Mark::Outline(self.document.world_transform(id) * outline));
            }
        }
        match self.tool {
            Tool::Points | Tool::Pen => {
                if let Some((_, path, to_world)) = self.path_target() {
                    for (s, sub) in path.subpaths.iter().enumerate() {
                        for (i, a) in sub.anchors.iter().enumerate() {
                            let active = self.anchor == Some((s, i));
                            let shown =
                                active || (self.pen.is_some() && i + 1 == sub.anchors.len());
                            if shown {
                                for handle in [a.handle_in, a.handle_out] {
                                    if handle != a.point {
                                        marks.push(Mark::Line(
                                            to_world * a.point,
                                            to_world * handle,
                                        ));
                                        marks.push(Mark::Knob {
                                            at: to_world * handle,
                                        });
                                    }
                                }
                            }
                            marks.push(Mark::Handle {
                                at: to_world * a.point,
                                active,
                            });
                        }
                    }
                }
            }
            Tool::Gradient => {
                if let Some((_, _, from, to)) = self.gradient_ends() {
                    marks.push(Mark::Line(from, to));
                    marks.push(Mark::Knob { at: from });
                    marks.push(Mark::Knob { at: to });
                    if let Some(side) = self.gradient_cross() {
                        marks.push(Mark::Line(from, side));
                        marks.push(Mark::Knob { at: side });
                    }
                }
            }
            Tool::Distort => {
                if let Some(d) = self.distortion() {
                    for (i, &corner) in d.corners.iter().enumerate() {
                        marks.push(Mark::Line(corner, d.corners[(i + 1) % 4]));
                        marks.push(Mark::Handle {
                            at: corner,
                            active: false,
                        });
                    }
                }
            }
            _ => {
                if let Some(frame) = self.frame() {
                    marks.push(Mark::Outline(frame.outline()));
                    for corner in CORNERS {
                        marks.push(Mark::Handle {
                            at: frame.at(corner),
                            active: self.tool == Tool::Crop,
                        });
                    }
                    if self.tool == Tool::Select {
                        let rotator = frame.rotator(zoom);
                        marks.push(Mark::Line(frame.at((0.5, 0.0)), rotator));
                        marks.push(Mark::Knob { at: rotator });
                        if let Some((_, handles)) = self.auto_handles() {
                            marks.extend(handles.into_iter().map(|at| Mark::Knob { at }));
                        }
                        if let Some((_, knob)) = self.radius_knob() {
                            marks.push(Mark::Knob { at: knob });
                        }
                    }
                }
            }
        }
        marks
    }
}

/// Visible, unlocked nodes whose boxes meet an area.
fn touched(nodes: &[Arc<Node>], area: Rect, parent: Affine) -> Vec<NodeId> {
    nodes
        .iter()
        .filter(|n| n.visible && !n.locked)
        .filter(|n| n.bounds(parent).is_some_and(|b| b.overlaps(area)))
        .map(|n| n.id)
        .collect()
}

impl Session {
    /// While something is moved or resized: the gaps to the nearest object, or to the canvas
    /// edge, on each side.
    pub(crate) fn measures(&self) -> Vec<crate::Measure> {
        let moving = matches!(
            &self.drag,
            Some(Drag {
                kind: Kind::Move | Kind::Resize(_),
                moved: true,
                ..
            })
        );
        let Some(a) = moving.then(|| self.selection_bounds()).flatten() else {
            return Vec::new();
        };
        let others: Vec<Rect> = self
            .document
            .layers
            .iter()
            .filter(|l| l.visible)
            .flat_map(|l| l.children().iter().map(move |n| (n, l.transform)))
            .filter(|(n, _)| n.visible && !self.selection.contains(&n.id))
            .filter_map(|(n, t)| n.bounds(t))
            .collect();
        let canvas = self.document.canvas();
        let (cx, cy) = (a.center().x, a.center().y);
        // Objects count on a side when they overlap the selection across it.
        let beside = |o: &&Rect| o.y0 < a.y1 && o.y1 > a.y0;
        let above = |o: &&Rect| o.x0 < a.x1 && o.x1 > a.x0;
        let left = others
            .iter()
            .filter(beside)
            .map(|o| o.x1)
            .filter(|&x| x <= a.x0)
            .fold(canvas.x0, f64::max);
        let right = others
            .iter()
            .filter(beside)
            .map(|o| o.x0)
            .filter(|&x| x >= a.x1)
            .fold(canvas.x1, f64::min);
        let top = others
            .iter()
            .filter(above)
            .map(|o| o.y1)
            .filter(|&y| y <= a.y0)
            .fold(canvas.y0, f64::max);
        let bottom = others
            .iter()
            .filter(above)
            .map(|o| o.y0)
            .filter(|&y| y >= a.y1)
            .fold(canvas.y1, f64::min);
        [
            ((left, cy), (a.x0, cy)),
            ((a.x1, cy), (right, cy)),
            ((cx, top), (cx, a.y0)),
            ((cx, a.y1), (cx, bottom)),
        ]
        .into_iter()
        .filter_map(|(from, to)| {
            let value = (to.0 - from.0) + (to.1 - from.1);
            (value > 0.5).then_some(crate::Measure { from, to, value })
        })
        .collect()
    }
}
