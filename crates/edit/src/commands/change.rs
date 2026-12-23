//! Changing what is selected: its look, place, size and angle.

use super::*;

impl Session {
    /// Changes every selected node, as one step.
    pub(crate) fn change_selected(&mut self, label: &str, change: impl Fn(&mut Node)) {
        self.edit(label, |s| {
            let mut changed = false;
            for id in s.selection.clone() {
                let before = s.document.node(id).cloned();
                s.document.update(id, &change);
                changed |= before.as_ref() != s.document.node(id);
            }
            changed
        });
    }

    /// Changes every selected node and everything inside selected groups, as one step.
    pub(super) fn change_leaves(&mut self, label: &str, change: impl Fn(&mut Node)) {
        self.edit(label, |s| {
            let mut changed = false;
            for id in with_descendants(&s.document, &s.selection) {
                let before = s.document.node(id).cloned();
                s.document.update(id, &change);
                changed |= before.as_ref() != s.document.node(id);
            }
            changed
        });
    }

    pub(super) fn change_geometry(&mut self, label: &str, change: impl Fn(&mut Geometry)) {
        self.change_leaves(label, |n| {
            if let Content::Shape { geometry, .. } = &mut n.content {
                change(geometry);
            }
        });
    }

    pub(super) fn move_to(&mut self, x: Option<f64>, y: Option<f64>) -> bool {
        let Some(b) = self.selection_bounds() else {
            return false;
        };
        let by = Vec2::new(x.map_or(0.0, |x| x - b.x0), y.map_or(0.0, |y| y - b.y0));
        translate(&mut self.document, &self.selection.clone(), by);
        by.hypot() > 1e-9
    }

    pub(super) fn set_size(&mut self, width: Option<f64>, height: Option<f64>) -> bool {
        let factor = |new: Option<f64>, old: f64| match new {
            Some(v) if old > 1e-9 => v.max(0.01) / old,
            _ => 1.0,
        };
        match self.selection[..] {
            [id] => {
                let Some(old) = self.document.node(id).and_then(Node::local_box) else {
                    return false;
                };
                let kx = factor(width, old.width());
                let ky = factor(height, old.height());
                let size = Vec2::new(old.width() * kx, old.height() * ky);
                self.document.update(id, |n| {
                    crate::transform::resize_local(n, old, (old.origin(), old.origin() + size));
                });
                true
            }
            _ => {
                let Some(b) = self.selection_bounds() else {
                    return false;
                };
                let by = Affine::translate(b.origin().to_vec2())
                    * Affine::scale_non_uniform(
                        factor(width, b.width()),
                        factor(height, b.height()),
                    )
                    * Affine::translate(-b.origin().to_vec2());
                for id in self.selection.clone() {
                    apply_world(&mut self.document, id, by);
                }
                true
            }
        }
    }

    pub(super) fn rotate(&mut self, degrees: f64) -> bool {
        let center = match self.selection[..] {
            [id] => self
                .document
                .node(id)
                .and_then(Node::local_box)
                .map(|b| self.document.world_transform(id) * b.center()),
            _ => self.selection_bounds().map(|b| b.center()),
        };
        let Some(center) = center else {
            return false;
        };
        for id in self.selection.clone() {
            apply_world(
                &mut self.document,
                id,
                Affine::rotate_about(degrees.to_radians(), center),
            );
        }
        degrees.abs() > 1e-9
    }
}
