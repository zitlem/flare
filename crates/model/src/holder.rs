//! Placeholders that pictures are dropped into, and sticker sheets made of them. Both are
//! groups with a note saying what they are, so they move, save and undo like any group.

use kurbo::{BezPath, Circle, Ellipse, Rect, RoundedRect, Shape as _};
use serde::{Deserialize, Serialize};

/// The outline of a placeholder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SlotShape {
    /// Square corners.
    #[default]
    Rectangle,
    /// Rounded corners.
    Rounded,
    /// A circle, or an oval in a box that is not square.
    Circle,
}

/// How a picture sits in its placeholder. It is never stretched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    /// All of it shows.
    #[default]
    Fit,
    /// It covers the placeholder, and the edges are trimmed.
    Fill,
}

/// How a sticker sheet divides its area.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SheetLayout {
    /// Room left round the edge of the area.
    pub margin: f64,
    /// Room between placeholders.
    pub gap: f64,
    /// Their outline.
    pub shape: SlotShape,
    /// Across, when the size is worked out from the count.
    pub columns: u32,
    /// Down, when the size is worked out from the count.
    pub rows: u32,
    /// Width of each, when the count is worked out from the size; 0 to go by the count.
    pub cell_width: f64,
    /// Height of each, likewise.
    pub cell_height: f64,
}

/// Most placeholders across or down.
const MOST: u32 = 30;

impl SheetLayout {
    /// The boxes in an area of this size, row by row, the whole block centred.
    pub fn cells(&self, width: f64, height: f64) -> Vec<Rect> {
        let margin = self.margin.max(0.0);
        let gap = self.gap.max(0.0);
        let (inner_w, inner_h) = (width - 2.0 * margin, height - 2.0 * margin);
        let by_size = self.cell_width >= 1.0 && self.cell_height >= 1.0;
        let fit = |room: f64, each: f64| ((room + gap) / (each + gap) + 1e-9).floor();
        let (columns, rows) = if by_size {
            (
                fit(inner_w, self.cell_width).clamp(0.0, f64::from(MOST)) as u32,
                fit(inner_h, self.cell_height).clamp(0.0, f64::from(MOST)) as u32,
            )
        } else {
            (self.columns.clamp(1, MOST), self.rows.clamp(1, MOST))
        };
        let size = |room: f64, count: u32| (room - gap * f64::from(count - 1)) / f64::from(count);
        if columns == 0 || rows == 0 {
            return Vec::new();
        }
        let (w, h) = if by_size {
            (self.cell_width, self.cell_height)
        } else {
            (size(inner_w, columns), size(inner_h, rows))
        };
        if w < 1.0 || h < 1.0 {
            return Vec::new();
        }
        let block = |each: f64, count: u32| each * f64::from(count) + gap * f64::from(count - 1);
        let left = (width - block(w, columns)) / 2.0;
        let top = (height - block(h, rows)) / 2.0;
        (0..rows)
            .flat_map(|row| (0..columns).map(move |column| (column, row)))
            .map(|(column, row)| {
                let x = left + f64::from(column) * (w + gap);
                let y = top + f64::from(row) * (h + gap);
                Rect::new(x, y, x + w, y + h)
            })
            .collect()
    }
}

/// What makes a group a placeholder or a sheet. Its box starts at the group's origin.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Holder {
    /// One placeholder. Its only child, if it has one, is the picture.
    Slot {
        /// Width.
        width: f64,
        /// Height.
        height: f64,
        /// Outline.
        shape: SlotShape,
        /// How the picture sits.
        fit: Fit,
    },
    /// Placeholders in rows and columns, which are its children.
    Sheet {
        /// Width of the area.
        width: f64,
        /// Height of the area.
        height: f64,
        /// How it is divided.
        layout: SheetLayout,
    },
}

impl Holder {
    /// The box, in the group's own coordinates.
    pub fn area(&self) -> Rect {
        match *self {
            Holder::Slot { width, height, .. } | Holder::Sheet { width, height, .. } => {
                Rect::new(0.0, 0.0, width, height)
            }
        }
    }

    /// Gives it a new width and height.
    pub fn resize(&mut self, to_width: f64, to_height: f64) {
        match self {
            Holder::Slot { width, height, .. } | Holder::Sheet { width, height, .. } => {
                (*width, *height) = (to_width, to_height);
            }
        }
    }

    /// The outline a placeholder cuts its picture to; `None` for a sheet.
    pub fn outline(&self) -> Option<BezPath> {
        let Holder::Slot { shape, .. } = *self else {
            return None;
        };
        let area = self.area();
        Some(match shape {
            SlotShape::Rectangle => area.to_path(0.1),
            SlotShape::Rounded => {
                RoundedRect::from_rect(area, area.width().min(area.height()) * 0.12).to_path(0.1)
            }
            SlotShape::Circle if (area.width() - area.height()).abs() < 1e-6 => {
                Circle::new(area.center(), area.width() / 2.0).to_path(0.1)
            }
            SlotShape::Circle => Ellipse::from_rect(area).to_path(0.1),
        })
    }
}
