//! A paintable mask: what of an object is hidden, without changing the object.

use crate::{Node, Raster};
use kurbo::{Affine, Rect};
use serde::{Deserialize, Serialize};

/// Largest mask, in pixels.
const MAX_MASK: f64 = (1u32 << 24) as f64;

/// The alpha of each pixel says how much is hidden, so an empty mask hides nothing and
/// everything outside it shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mask {
    /// The object's box, in its own coordinates, when the mask was made. The mask moves and
    /// stretches with that box.
    pub base: Rect,
    /// Where the pixels lie in the same coordinates, one per unit.
    pub area: Rect,
    /// The pixels; saved beside the document.
    #[serde(skip)]
    pub pixels: Raster,
}

impl Mask {
    /// A mask hiding nothing over an object whose box is `base`, with room for `margin` around
    /// it. `None` if the object has no size or is too large.
    pub fn new(base: Rect, margin: f64) -> Option<Self> {
        let area = base.inflate(margin, margin).expand();
        let (w, h) = (area.width(), area.height());
        (w >= 1.0 && h >= 1.0 && w * h <= MAX_MASK).then(|| Mask {
            base,
            area,
            pixels: Raster::new(w as u32, h as u32),
        })
    }

    /// Makes the pixels match the area, after loading. An unusable area is emptied.
    pub(crate) fn repair(&mut self) {
        let (w, h) = (self.area.width(), self.area.height());
        if !(w >= 1.0 && h >= 1.0 && w * h <= MAX_MASK) {
            self.area = Rect::new(0.0, 0.0, 1.0, 1.0);
        }
        let size = (self.area.width() as u32, self.area.height() as u32);
        if (self.pixels.width(), self.pixels.height()) != size {
            self.pixels = Raster::new(size.0, size.1);
        }
    }

    /// From mask pixels into the object's coordinates, given its box now.
    pub fn placement(&self, now: Rect) -> Affine {
        let ratio = |a: f64, b: f64| if b > 1e-9 { a / b } else { 1.0 };
        Affine::translate(now.origin().to_vec2())
            * Affine::scale_non_uniform(
                ratio(now.width(), self.base.width()),
                ratio(now.height(), self.base.height()),
            )
            * Affine::translate(self.area.origin() - self.base.origin())
    }
}

impl Node {
    /// The object's box in its own coordinates, without its placement.
    pub fn own_box(&self) -> Option<Rect> {
        let mut placed = self.clone();
        placed.transform = Affine::IDENTITY;
        placed.bounds(Affine::IDENTITY)
    }

    /// From mask pixels into the object's coordinates.
    pub fn mask_placement(&self) -> Option<Affine> {
        let mask = self.mask.as_ref()?;
        Some(mask.placement(self.own_box().unwrap_or(mask.base)))
    }
}
