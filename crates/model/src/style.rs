//! How objects are painted.

use kurbo::Point;
use serde::{Deserialize, Serialize};

/// Straight (not premultiplied) RGBA.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color(pub [u8; 4]);

impl Color {
    /// Opaque white.
    pub const WHITE: Color = Color([255; 4]);
    /// Opaque black.
    pub const BLACK: Color = Color([0, 0, 0, 255]);
    /// Fully transparent.
    pub const CLEAR: Color = Color([0; 4]);
}

/// One color of a gradient.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GradientStop {
    /// Position from 0 to 1.
    pub offset: f64,
    /// Color there.
    pub color: Color,
}

/// What fills an area or a line. Gradient points are fractions of the object's box, so a
/// gradient follows the object when it is resized.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Paint {
    /// One color.
    Solid {
        /// The color.
        color: Color,
    },
    /// Colors along a line.
    Linear {
        /// Where offset 0 is.
        from: Point,
        /// Where offset 1 is.
        to: Point,
        /// The colors.
        stops: Vec<GradientStop>,
    },
    /// Colors spreading from a center.
    Radial {
        /// Where offset 0 is.
        from: Point,
        /// A point where offset 1 is; its distance from `from` is the radius.
        to: Point,
        /// The colors.
        stops: Vec<GradientStop>,
    },
}

impl Paint {
    /// A single color.
    pub fn solid(color: Color) -> Self {
        Paint::Solid { color }
    }
}

/// The outline of an object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    /// Line color or gradient.
    pub paint: Paint,
    /// Line width in document pixels.
    pub width: f64,
}

/// Fill and outline.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Style {
    /// Inside paint.
    pub fill: Option<Paint>,
    /// Outline.
    pub stroke: Option<Stroke>,
}
