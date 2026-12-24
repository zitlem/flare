//! Order, alignment, spacing and the canvas around the objects.

use super::*;

impl Session {
    pub(super) fn arrange(&mut self, to: Arrange) -> bool {
        let mut ids = self.ordered();
        // Move the ones nearest the destination first so they keep their order.
        if matches!(to, Arrange::Forward | Arrange::Back) {
            ids.reverse();
        }
        let mut changed = false;
        for id in ids {
            let parent = self.document.parent_of(id);
            let Some(list) = self.document.children_mut(parent) else {
                continue;
            };
            let Some(at) = list.iter().position(|n| n.id == id) else {
                continue;
            };
            let last = list.len() - 1;
            let new = match to {
                Arrange::Front => last,
                Arrange::Back => 0,
                Arrange::Forward => (at + 1).min(last),
                Arrange::Backward => at.saturating_sub(1),
            };
            // Do not leapfrog another selected object.
            let blocked = matches!(to, Arrange::Forward | Arrange::Backward)
                && self.selection.contains(&list[new].id);
            if new != at && !blocked {
                let node = list.remove(at);
                list.insert(new, node);
                changed = true;
            }
        }
        changed
    }

    pub(super) fn align(&mut self, to: Align) -> bool {
        let area = if self.selection.len() > 1 {
            self.selection_bounds()
        } else {
            Some(self.document.canvas())
        };
        let Some(area) = area else {
            return false;
        };
        let mut changed = false;
        for id in self.selection.clone() {
            let Some(b) = self.document.world_bounds(id) else {
                continue;
            };
            let by = match to {
                Align::Left => Vec2::new(area.x0 - b.x0, 0.0),
                Align::Center => Vec2::new(area.center().x - b.center().x, 0.0),
                Align::Right => Vec2::new(area.x1 - b.x1, 0.0),
                Align::Top => Vec2::new(0.0, area.y0 - b.y0),
                Align::Middle => Vec2::new(0.0, area.center().y - b.center().y),
                Align::Bottom => Vec2::new(0.0, area.y1 - b.y1),
            };
            if by.hypot() > 1e-9 {
                translate(&mut self.document, &[id], by);
                changed = true;
            }
        }
        changed
    }

    /// Makes the gaps between three or more objects equal.
    pub(super) fn distribute(&mut self, vertical: bool) -> bool {
        let span = |r: Rect| if vertical { (r.y0, r.y1) } else { (r.x0, r.x1) };
        let mut items: Vec<(NodeId, (f64, f64))> = self
            .selection
            .iter()
            .filter_map(|&id| Some((id, span(self.document.world_bounds(id)?))))
            .collect();
        if items.len() < 3 {
            return false;
        }
        items.sort_by(|a, b| (a.1.0 + a.1.1).total_cmp(&(b.1.0 + b.1.1)));
        let start = items[0].1.0;
        let end = items[items.len() - 1].1.1;
        let filled: f64 = items.iter().map(|i| i.1.1 - i.1.0).sum();
        let gap = (end - start - filled) / (items.len() - 1) as f64;
        let mut at = start;
        for (id, (lo, hi)) in items {
            let d = at - lo;
            let by = if vertical {
                Vec2::new(0.0, d)
            } else {
                Vec2::new(d, 0.0)
            };
            translate(&mut self.document, &[id], by);
            at += hi - lo + gap;
        }
        true
    }

    /// Shrinks or grows the canvas to what is on it.
    pub(super) fn rotate_canvas(&mut self, degrees: i32) {
        let turns = degrees.rem_euclid(360) / 90;
        if turns == 0 || degrees % 90 != 0 {
            return;
        }
        self.edit("Rotate canvas", |s| {
            for _ in 0..turns {
                s.document.turn_quarter();
            }
            s.pixels = None;
            true
        });
    }

    pub(super) fn trim(&mut self) -> bool {
        let content = self
            .document
            .layers
            .iter()
            .filter(|l| l.visible)
            .filter_map(|l| l.bounds(Affine::IDENTITY))
            .reduce(|a, b| a.union(b));
        let Some(content) = content else {
            return false;
        };
        let content = content.expand();
        if content == self.document.canvas() {
            return false;
        }
        self.document.move_content(-content.origin().to_vec2());
        self.document.width = usable_size(content.width());
        self.document.height = usable_size(content.height());
        true
    }
}
