//! The Fireworks gradient shapes: where each place is along the colors.

use crate::Paint;
use crate::style::GradientStop;
use serde::{Deserialize, Serialize};
use std::f64::consts::{PI, TAU};

/// The shape a gradient follows, beyond the straight and round ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum GradientShape {
    #[default]
    Ellipse,
    Rectangle,
    Cone,
    Contour,
    Satin,
    Starburst,
    Bars,
    Folds,
    Ripples,
    Waves,
    Pinch,
}

/// A wave going 0, 1, 0 as `v` goes 0, 1, 2.
fn triangle(v: f64) -> f64 {
    let v = v.rem_euclid(2.0);
    if v > 1.0 { 2.0 - v } else { v }
}

impl GradientShape {
    /// The position from 0 to 1 of a place given along the handle (`u`) and across it (`v`),
    /// each as a multiple of that handle's length. `Contour` follows the outline instead, and
    /// is worked out by whoever has it.
    pub fn at(self, u: f64, v: f64) -> f64 {
        let t = match self {
            GradientShape::Ellipse | GradientShape::Contour => u.hypot(v),
            GradientShape::Rectangle => u.abs().max(v.abs()),
            // The same on both sides of the handle.
            GradientShape::Cone => v.atan2(u).abs() / PI,
            GradientShape::Satin => 0.5 + 0.5 * ((u + 0.5 * (v * PI).sin()) * PI).sin(),
            GradientShape::Starburst => triangle(v.atan2(u) / TAU * 32.0),
            GradientShape::Bars => triangle(u),
            GradientShape::Folds => (u.abs() * 2.0).rem_euclid(1.0),
            GradientShape::Ripples => triangle(u.hypot(v) * 3.0),
            GradientShape::Waves => triangle(u + 0.2 * (v * TAU).sin()),
            // Drawn in along the diagonals.
            GradientShape::Pinch => u.abs().sqrt() + v.abs().sqrt(),
        };
        if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            1.0
        }
    }
}

impl Paint {
    /// The colors of a gradient.
    pub fn stops(&self) -> Option<&[GradientStop]> {
        match self {
            Paint::Linear { stops, .. }
            | Paint::Radial { stops, .. }
            | Paint::Shaped { stops, .. } => Some(stops),
            Paint::Solid { .. } | Paint::Pattern { .. } => None,
        }
    }

    /// The colors of a gradient, to change.
    pub fn stops_mut(&mut self) -> Option<&mut Vec<GradientStop>> {
        match self {
            Paint::Linear { stops, .. }
            | Paint::Radial { stops, .. }
            | Paint::Shaped { stops, .. } => Some(stops),
            Paint::Solid { .. } | Paint::Pattern { .. } => None,
        }
    }

    /// One color standing for the paint, for swatches and tools that need just one.
    pub fn first_color(&self) -> Option<crate::Color> {
        match self {
            Paint::Solid { color } => Some(*color),
            _ => self.stops()?.first().map(|s| s.color),
        }
    }
}
