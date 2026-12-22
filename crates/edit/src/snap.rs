//! Pulling moved things onto guides, the grid, the canvas and other objects.

use crate::Session;
use flare_model::kurbo::{Point, Rect, Vec2};
use flare_model::{Document, NodeId};

/// Screen pixels within which things snap.
const REACH: f64 = 6.0;

/// Lines that can be snapped to.
#[derive(Default)]
pub(crate) struct Targets {
    x: Vec<f64>,
    y: Vec<f64>,
    /// The boxes of the other objects, for equal spacing.
    boxes: Vec<Rect>,
}

impl Targets {
    /// Guides, the canvas and the edges and centers of objects other than `skip`.
    pub(crate) fn collect(document: &Document, skip: &[NodeId]) -> Self {
        let mut targets = Targets::default();
        targets.add(document.canvas());
        for guide in &document.guides {
            if guide.vertical {
                targets.x.push(guide.position);
            } else {
                targets.y.push(guide.position);
            }
        }
        for layer in &document.layers {
            if !layer.visible {
                continue;
            }
            for node in layer.children() {
                if node.visible
                    && !skip.contains(&node.id)
                    && let Some(b) = node.bounds(layer.transform)
                {
                    targets.add(b);
                    targets.boxes.push(b);
                }
            }
        }
        targets
    }

    fn add(&mut self, r: Rect) {
        self.x.extend([r.x0, r.center().x, r.x1]);
        self.y.extend([r.y0, r.center().y, r.y1]);
    }
}

/// The smallest shift that puts one of `values` on a target, if any is within reach.
fn best(values: &[f64], targets: &[f64], grid: Option<f64>, reach: f64) -> Option<(f64, f64)> {
    let mut found: Option<(f64, f64)> = None;
    for &v in values {
        let grid_line = grid.map(|g| (v / g).round() * g);
        for &t in targets.iter().chain(grid_line.iter()) {
            let shift = t - v;
            if shift.abs() <= reach && found.is_none_or(|(s, _)| shift.abs() < s.abs()) {
                found = Some((shift, t));
            }
        }
    }
    found
}

/// The smallest shift along x that leaves `moving` evenly spaced among the boxes in its row:
/// halfway between two neighbours, or repeating the gap of two neighbours past either end.
fn spacing(moving: Rect, boxes: &[Rect], reach: f64) -> Option<f64> {
    let mut row: Vec<&Rect> = boxes
        .iter()
        .filter(|b| b.y0 < moving.y1 && b.y1 > moving.y0)
        .collect();
    row.sort_by(|a, b| a.x0.total_cmp(&b.x0));
    let w = moving.width();
    row.windows(2)
        .flat_map(|pair| {
            let (a, b) = (pair[0], pair[1]);
            let gap = b.x0 - a.x1;
            let between = (gap >= w).then(|| a.x1 + (gap - w) / 2.0);
            let repeated = (gap > 0.0).then_some([b.x1 + gap, a.x0 - gap - w]);
            between.into_iter().chain(repeated.into_iter().flatten())
        })
        .map(|x0| x0 - moving.x0)
        .filter(|shift| shift.abs() <= reach)
        .min_by(|a, b| a.abs().total_cmp(&b.abs()))
}

/// A box with its axes exchanged, so rows and columns share the code.
fn transposed(r: Rect) -> Rect {
    Rect::new(r.y0, r.x0, r.y1, r.x1)
}

impl Session {
    fn grid_step(&self) -> Option<f64> {
        (self.settings.snap_grid && self.settings.grid >= 1.0).then_some(self.settings.grid)
    }

    /// The extra movement that snaps a box, and remembers the lines it snapped to.
    pub(crate) fn snap_box(&mut self, targets: &Targets, r: Rect, zoom: f64) -> Vec2 {
        self.snapped.clear();
        let reach = REACH / zoom;
        let none = Vec::new();
        let pick = |list| if self.settings.snap { list } else { &none };
        let grid = self.grid_step();
        let x = best(&[r.x0, r.center().x, r.x1], pick(&targets.x), grid, reach);
        let y = best(&[r.y0, r.center().y, r.y1], pick(&targets.y), grid, reach);
        let lines = [x.map(|(_, at)| (true, at)), y.map(|(_, at)| (false, at))];
        self.snapped.extend(lines.into_iter().flatten());
        Vec2::new(x.map_or(0.0, |s| s.0), y.map_or(0.0, |s| s.0))
    }

    /// The extra movement for a box being moved: lines first, unless an equal spacing is
    /// nearer.
    pub(crate) fn snap_move(&mut self, targets: &Targets, r: Rect, zoom: f64) -> Vec2 {
        let mut by = self.snap_box(targets, r, zoom);
        if !self.settings.snap {
            return by;
        }
        let reach = REACH / zoom;
        let columns: Vec<Rect> = targets.boxes.iter().map(|&b| transposed(b)).collect();
        let x = spacing(r, &targets.boxes, reach);
        let y = spacing(transposed(r), &columns, reach);
        for (vertical, shift, current) in [(true, x, &mut by.x), (false, y, &mut by.y)] {
            let lined_up = self.snapped.iter().any(|&(v, _)| v == vertical);
            if let Some(shift) = shift
                && (!lined_up || shift.abs() < current.abs())
            {
                *current = shift;
                self.snapped.retain(|&(v, _)| v != vertical);
            }
        }
        by
    }

    /// A point snapped to the nearest lines.
    pub(crate) fn snap_point(&mut self, targets: &Targets, p: Point, zoom: f64) -> Point {
        p + self.snap_box(targets, Rect::from_points(p, p), zoom)
    }
}
