//! How a picture is written to a file: format, palette and transparency. Saved with slices.

use crate::Color;
use serde::{Deserialize, Serialize};

/// What becomes of see-through pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Transparency {
    /// Laid over the matte color.
    None,
    /// Each pixel is either clear or opaque.
    Index,
    /// Partly see-through pixels stay so. GIF cannot, and uses `Index` instead.
    #[default]
    Alpha,
}

/// The settings of one export.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Optimize {
    /// "png", "png8", "jpg", "webp", "gif", "agif" or "svg".
    pub format: String,
    /// JPEG quality, 1 to 100.
    pub quality: u8,
    /// Most colors in a PNG-8 or GIF palette, 2 to 256.
    pub colors: u16,
    /// How much of the rounding error is spread to neighbours, 0 to 1.
    pub dither: f64,
    /// What becomes of see-through pixels.
    pub transparency: Transparency,
    /// The color behind see-through pixels where the format or the settings drop them.
    pub matte: Color,
    /// An animation plays through once instead of over and over.
    #[serde(default)]
    pub once: bool,
}

impl Default for Optimize {
    fn default() -> Self {
        Optimize {
            format: "png".into(),
            quality: 90,
            colors: 256,
            dither: 1.0,
            transparency: Transparency::Alpha,
            matte: Color::WHITE,
            once: false,
        }
    }
}
