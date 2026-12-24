//! What the pointer does with each tool.

mod drag;
mod handles;
mod marks;
mod press;
mod release;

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
    /// Proportions are locked, so a resize keeps them.
    pub locked: bool,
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
    /// A corner of one item among several selected, which resizes that item alone.
    ResizeOne {
        id: NodeId,
        corner: Corner,
    },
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
}
