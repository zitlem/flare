//! Editing marks drawn over the document: outlines and handles. They are never exported.

use flare_model::kurbo::{BezPath, Point, Rect};

/// One mark, placed in document coordinates and drawn at a constant screen size.
#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    /// A thin outline.
    Outline(BezPath),
    /// A thin dashed rectangle, such as a selection marquee.
    Marquee(Rect),
    /// A square handle, filled when selected.
    Handle {
        /// Center.
        at: Point,
        /// Filled.
        active: bool,
    },
    /// A round handle for curve controls, gradients and corner radius.
    Knob {
        /// Center.
        at: Point,
    },
    /// A thin line, such as from an anchor to its curve handle.
    Line(Point, Point),
    /// A full-length snapping or ruler guide.
    Guide {
        /// Vertical at x, or else horizontal at y.
        vertical: bool,
        /// Position.
        position: f64,
    },
}
