//! Placeholders and sticker sheets: making them, filling them and laying them out again.

use crate::Session;
use flare_model::kurbo::{Affine, Point, Rect, Shape as _, Vec2};
use flare_model::{Content, Document, Fit, Geometry, Holder, Node, NodeId, SheetLayout, SlotShape};
use std::sync::Arc;

/// The box of everything a node paints, with its lines' widths, in its parent's coordinates.
fn painted_box(node: &Node, parent: Affine) -> Option<Rect> {
    let to = parent * node.transform;
    if node.holder.is_none() && matches!(node.content, Content::Group { .. }) {
        return node
            .painted_children()
            .iter()
            .filter(|c| c.visible)
            .filter_map(|c| painted_box(c, to))
            .reduce(|a, b| a.union(b));
    }
    let line = node
        .style()
        .and_then(|s| s.stroke.as_ref())
        .map_or(0.0, |s| s.width / 2.0 * to.determinant().abs().sqrt());
    node.bounds(parent).map(|b| b.inflate(line, line))
}

/// Scales and centres a placeholder's picture for its box, keeping its proportions.
fn fit_content(slot: &mut Node) {
    let Some(Holder::Slot {
        width,
        height,
        shape,
        fit,
    }) = slot.holder
    else {
        return;
    };
    // A little air round the edge, and more in a circle so that corners stay inside.
    let air = match (fit, shape) {
        (Fit::Fill, _) => 1.0,
        (Fit::Fit, SlotShape::Circle) => 0.78,
        (Fit::Fit, _) => 0.92,
    };
    let Some(children) = slot.children_mut() else {
        return;
    };
    for child in children {
        let Some(area) = painted_box(child, Affine::IDENTITY) else {
            continue;
        };
        if area.width() < 1e-6 || area.height() < 1e-6 {
            continue;
        }
        let (across, down) = (width / area.width(), height / area.height());
        let k = air
            * match fit {
                Fit::Fit => across.min(down),
                Fit::Fill => across.max(down),
            };
        let place = Affine::translate((width / 2.0, height / 2.0))
            * Affine::scale(k)
            * Affine::translate(-area.center().to_vec2());
        let child = Arc::make_mut(child);
        child.transform = place * child.transform;
    }
}

fn empty_slot(document: &mut Document, area: Rect, shape: SlotShape) -> Node {
    let mut slot = document.new_node(
        "Placeholder",
        Content::Group {
            children: Vec::new(),
            layer: false,
        },
    );
    slot.holder = Some(Holder::Slot {
        width: area.width(),
        height: area.height(),
        shape,
        fit: Fit::Fit,
    });
    slot.transform = Affine::translate(area.origin().to_vec2());
    slot
}

/// Lays a sheet's placeholders out again for its size and settings, keeping the pictures in
/// their order. Pictures that no longer fit are returned, to be left beside the sheet.
fn lay_out(document: &mut Document, sheet: &mut Node) -> Vec<Arc<Node>> {
    let Some(Holder::Sheet {
        width,
        height,
        layout,
    }) = sheet.holder
    else {
        return Vec::new();
    };
    let mut old: Vec<Arc<Node>> = sheet.children().to_vec();
    let cells = layout.cells(width, height);
    let mut slots = Vec::with_capacity(cells.len());
    // With fewer places than before, empty ones make way for full ones.
    let mut extra = old.len().saturating_sub(cells.len());
    old.retain(|slot| {
        let drop = extra > 0 && slot.children().is_empty();
        extra -= usize::from(drop);
        !drop
    });
    let mut old = old.into_iter();
    for area in cells {
        let mut slot = empty_slot(document, area, layout.shape);
        if let Some(before) = old.next() {
            slot.id = before.id;
            slot.visible = before.visible;
            if let (Some(Holder::Slot { fit, .. }), Some(Holder::Slot { fit: kept, .. })) =
                (&mut slot.holder, before.holder)
            {
                *fit = kept;
            }
            if let (Some(to), content) = (slot.children_mut(), before.children()) {
                *to = content.to_vec();
            }
            fit_content(&mut slot);
        }
        slots.push(Arc::new(slot));
    }
    let left = old
        .flat_map(|slot| {
            let out = sheet.transform * slot.transform;
            slot.children()
                .iter()
                .map(|content| {
                    let mut content = content.as_ref().clone();
                    content.transform = out * content.transform;
                    Arc::new(content)
                })
                .collect::<Vec<_>>()
        })
        .collect();
    if let Some(children) = sheet.children_mut() {
        *children = slots;
    }
    left
}

/// The topmost placeholder under a point, however deep, and its box in the document.
fn slot_under(nodes: &[Arc<Node>], to_world: Affine, point: Point) -> Option<(NodeId, Rect)> {
    nodes
        .iter()
        .rev()
        .filter(|n| n.visible && !n.locked)
        .find_map(|n| match n.holder {
            Some(holder @ Holder::Slot { .. }) => holder
                .outline()
                .is_some_and(|o| (to_world * n.transform * o).winding(point) != 0)
                .then(|| n.bounds(to_world).map(|b| (n.id, b)))
                .flatten(),
            _ => slot_under(n.children(), to_world * n.transform, point),
        })
}

fn first_empty(nodes: &[Arc<Node>]) -> Option<NodeId> {
    nodes.iter().find_map(|n| match n.holder {
        Some(Holder::Slot { .. }) => (n.visible && n.children().is_empty()).then_some(n.id),
        _ => first_empty(n.children()),
    })
}

impl Session {
    /// The placeholder at a point, for a picture being dragged over it.
    pub fn slot_at(&self, point: Point) -> Option<(NodeId, Rect)> {
        self.document
            .layers
            .iter()
            .rev()
            .filter(|l| l.visible && !l.locked)
            .find_map(|l| slot_under(l.children(), l.transform, point))
    }

    /// What a click on an empty box takes hold of, when nothing else is under it.
    pub(crate) fn holder_hit(&self, point: Point) -> Option<NodeId> {
        let over = |nodes: &[Arc<Node>], to_world: Affine| {
            nodes
                .iter()
                .rev()
                .filter(|n| n.visible && !n.locked)
                .find(|n| slot_under(std::slice::from_ref(n), to_world, point).is_some())
                .map(|n| n.id)
        };
        match self.scope {
            Some(group) => over(
                self.document.children(Some(group)),
                self.document.world_transform(group),
            ),
            None => self
                .document
                .layers
                .iter()
                .rev()
                .filter(|l| l.visible && !l.locked)
                .find_map(|l| over(l.children(), l.transform)),
        }
    }

    /// The empty box that what is being moved would drop into at a point. Placeholders, and
    /// pictures already in one, are moved as usual.
    pub(crate) fn drop_slot(&self, point: Point) -> Option<(NodeId, Rect)> {
        let movable = !self.selection.is_empty()
            && self.selection.iter().all(|&id| {
                self.document.path_to(id).is_some_and(|path| {
                    path.iter()
                        .all(|&p| self.document.node(p).is_some_and(|n| n.holder.is_none()))
                })
            });
        let (slot, area) = self.slot_at(point).filter(|_| movable)?;
        let empty = self
            .document
            .node(slot)
            .is_some_and(|n| n.children().is_empty());
        empty.then_some((slot, area))
    }

    /// Puts what was dropped into the box under the pointer and, with several, the empty
    /// ones after it.
    pub(crate) fn drop_into_slots(&mut self, point: Point) {
        let Some((slot, _)) = self.drop_slot(point) else {
            return;
        };
        let moved = self.ordered();
        let mut target = Some(slot);
        for from in moved {
            let Some(slot) = target else { break };
            let mark = self.mark();
            self.fill_slot(slot, from, vec![slot]);
            if self.mark() == mark {
                break;
            }
            target = self
                .selection
                .first()
                .copied()
                .filter(|&next| next != slot)
                .filter(|&next| {
                    self.document
                        .node(next)
                        .is_some_and(|n| n.children().is_empty())
                });
        }
        self.selection = vec![slot];
    }

    /// The sheet a box belongs to.
    fn sheet_of(&self, id: NodeId) -> Option<NodeId> {
        let node = self.document.node(id)?;
        if !matches!(node.holder, Some(Holder::Slot { .. })) {
            return None;
        }
        self.document.parent_of(id).filter(|&parent| {
            self.document
                .node(parent)
                .is_some_and(|p| matches!(p.holder, Some(Holder::Sheet { .. })))
        })
    }

    /// Takes boxes out of their sheets, to leave room. False if these are not all such boxes.
    pub(crate) fn remove_boxes(&mut self, ids: &[NodeId]) -> bool {
        if ids.is_empty() || ids.iter().any(|&id| self.sheet_of(id).is_none()) {
            return false;
        }
        self.edit("Remove box", |s| {
            for &id in ids {
                s.document.update(id, |n| {
                    n.visible = false;
                    if let Some(children) = n.children_mut() {
                        children.clear();
                    }
                });
            }
            s.selection.clear();
            true
        });
        true
    }

    /// Empties the selected boxes, if only boxes are selected and one has a picture.
    pub(crate) fn empty_filled_boxes(&mut self) -> bool {
        let boxes = |id: &NodeId| {
            self.document
                .node(*id)
                .filter(|n| matches!(n.holder, Some(Holder::Slot { .. })))
        };
        if !self.selection.iter().all(|id| boxes(id).is_some())
            || self
                .selection
                .iter()
                .filter_map(boxes)
                .all(|n| n.children().is_empty())
        {
            return false;
        }
        self.empty_placeholders();
        true
    }

    /// Brings back the boxes removed from the selected sheet, or from the selected box's.
    pub(crate) fn restore_boxes(&mut self) {
        let [id] = self.selection[..] else {
            return;
        };
        let sheet = self.sheet_of(id).unwrap_or(id);
        self.edit("Restore boxes", |s| {
            let removed: Vec<NodeId> = s
                .document
                .children(Some(sheet))
                .iter()
                .filter(|n| matches!(n.holder, Some(Holder::Slot { .. })) && !n.visible)
                .map(|n| n.id)
                .collect();
            for &slot in &removed {
                s.document.update(slot, |n| n.visible = true);
            }
            !removed.is_empty()
        });
    }

    /// The placeholder a new picture should go into: the selected one, or the first empty one
    /// of the selected sheet.
    pub fn chosen_slot(&self) -> Option<NodeId> {
        let [id] = self.selection[..] else {
            return None;
        };
        let node = self.document.node(id)?;
        match node.holder? {
            Holder::Slot { .. } => Some(id),
            Holder::Sheet { .. } => first_empty(node.children()),
        }
    }

    /// Moves an object just placed into a placeholder; `before` was selected until then.
    pub fn fill_placeholder(&mut self, slot: NodeId, from: NodeId, before: Vec<NodeId>) {
        self.fill_slot(slot, from, before);
    }

    /// Brings a placeholder's picture or a sheet's boxes up to date after it changed size.
    pub(crate) fn settle_holder(&mut self, id: NodeId) {
        let Some(mut node) = self.document.node(id).cloned() else {
            return;
        };
        match node.holder {
            Some(Holder::Slot { .. }) => fit_content(&mut node),
            Some(Holder::Sheet { .. }) => {
                let left = lay_out(&mut self.document, &mut node);
                if !left.is_empty() {
                    let parent = self.document.parent_of(id);
                    for content in left {
                        self.document.insert(parent, None, content);
                    }
                }
            }
            None => return,
        }
        self.document.update(id, |n| *n = node);
    }

    /// Makes a sheet over `area`, or changes the selected one.
    pub(crate) fn sticker_sheet(&mut self, area: Option<Rect>, layout: SheetLayout) {
        let chosen = match self.selection[..] {
            [id] => self
                .document
                .node(id)
                .filter(|n| matches!(n.holder, Some(Holder::Sheet { .. })))
                .cloned(),
            _ => None,
        };
        let area = area.filter(|a| a.width() >= 1.0 && a.height() >= 1.0);
        let size = area
            .map(|a| (a.width(), a.height()))
            .or_else(|| {
                chosen
                    .as_ref()?
                    .local_box()
                    .map(|b| (b.width(), b.height()))
            })
            .unwrap_or((self.document.width, self.document.height));
        if layout.cells(size.0, size.1).is_empty() {
            return;
        }
        self.edit("Sticker sheet", |s| {
            let holder = Holder::Sheet {
                width: size.0,
                height: size.1,
                layout,
            };
            if let Some(mut sheet) = chosen {
                sheet.holder = Some(holder);
                if let Some(area) = area {
                    sheet.transform = Affine::translate(area.origin().to_vec2());
                }
                let id = sheet.id;
                s.document.update(id, |n| *n = sheet);
                s.settle_holder(id);
                return true;
            }
            let mut sheet = s.document.new_node(
                "Sticker sheet",
                Content::Group {
                    children: Vec::new(),
                    layer: false,
                },
            );
            sheet.holder = Some(holder);
            lay_out(&mut s.document, &mut sheet);
            let parent = s.target();
            let origin = area.map_or(Point::ZERO, |a| a.origin());
            sheet.transform =
                s.document.world_transform(parent).inverse() * Affine::translate(origin.to_vec2());
            s.selection = vec![sheet.id];
            s.document.insert(Some(parent), None, Arc::new(sheet));
            true
        });
    }

    /// Turns each selected object into an empty placeholder of its size.
    pub(crate) fn make_placeholder(&mut self) {
        self.edit("Make placeholder", |s| {
            let mut made = Vec::new();
            for id in s.selection.clone() {
                let Some(node) = s.document.node(id).filter(|n| n.holder.is_none()) else {
                    continue;
                };
                let shape = match &node.content {
                    Content::Shape {
                        geometry: Geometry::Ellipse { .. },
                        ..
                    } => SlotShape::Circle,
                    Content::Shape {
                        geometry: Geometry::Rect { radius, .. },
                        ..
                    } if *radius > 0.0 => SlotShape::Rounded,
                    _ => SlotShape::Rectangle,
                };
                let parent = s.document.parent_of(id);
                let outer = s.document.parent_transform(id);
                let Some(area) = node.bounds(outer) else {
                    continue;
                };
                let index = s
                    .document
                    .children(parent)
                    .iter()
                    .position(|n| n.id == id)
                    .unwrap_or(0);
                let mut slot = empty_slot(&mut s.document, area, shape);
                slot.transform = outer.inverse() * slot.transform;
                made.push(slot.id);
                s.document.remove(id);
                s.document.insert(parent, Some(index), Arc::new(slot));
            }
            let changed = !made.is_empty();
            if changed {
                s.selection = made;
            }
            changed
        });
    }

    /// Moves an object into a placeholder, in place of what was there. With the placeholder
    /// selected before, the next empty one of its sheet is selected after.
    pub(crate) fn fill_slot(&mut self, slot: NodeId, from: NodeId, selected_before: Vec<NodeId>) {
        self.edit("Fill placeholder", |s| {
            let inside = |id: NodeId, outer: NodeId| {
                s.document
                    .path_to(id)
                    .is_some_and(|path| path.contains(&outer))
            };
            let is_slot = s
                .document
                .node(slot)
                .is_some_and(|n| matches!(n.holder, Some(Holder::Slot { .. })));
            if !is_slot || inside(slot, from) || inside(from, slot) {
                return false;
            }
            let Some(mut content) = s.document.node(from).cloned() else {
                return false;
            };
            content.transform = s.document.world_transform(from);
            s.document.remove(from);
            s.document.update(slot, |n| {
                if let Some(children) = n.children_mut() {
                    *children = vec![Arc::new(content)];
                }
                fit_content(n);
            });
            s.selection = if selected_before == [slot] {
                let next = s
                    .document
                    .parent_of(slot)
                    .filter(|&p| s.document.node(p).is_some_and(|n| n.holder.is_some()))
                    .and_then(|p| first_empty(s.document.children(Some(p))));
                vec![
                    next.or_else(|| {
                        s.document
                            .parent_of(slot)
                            .filter(|&p| s.document.node(p).is_some_and(|n| n.holder.is_some()))
                    })
                    .unwrap_or(slot),
                ]
            } else {
                selected_before
                    .into_iter()
                    .filter(|&id| s.document.node(id).is_some())
                    .collect()
            };
            true
        });
    }

    /// Takes the pictures out of the selected placeholders and sheets.
    pub(crate) fn empty_placeholders(&mut self) {
        fn empty(node: &mut Node) -> bool {
            let mut changed = false;
            let slot = matches!(node.holder, Some(Holder::Slot { .. }));
            if let Some(children) = node.children_mut() {
                if slot {
                    changed = !children.is_empty();
                    children.clear();
                } else {
                    for child in children {
                        changed |= empty(Arc::make_mut(child));
                    }
                }
            }
            changed
        }
        self.edit("Empty placeholder", |s| {
            let mut changed = false;
            for id in s.selection.clone() {
                s.document.update(id, |n| {
                    if n.holder.is_some() {
                        changed |= empty(n);
                    }
                });
            }
            changed
        });
    }

    /// Fit or fill, for the selected placeholders and those of selected sheets.
    pub(crate) fn set_slot_fit(&mut self, to: Fit) {
        fn set(node: &mut Node, to: Fit) -> bool {
            if let Some(Holder::Slot { fit, .. }) = &mut node.holder {
                let changed = *fit != to;
                *fit = to;
                fit_content(node);
                return changed;
            }
            let mut changed = false;
            for child in node.children_mut().into_iter().flatten() {
                if child.holder.is_some() {
                    changed |= set(Arc::make_mut(child), to);
                }
            }
            changed
        }
        self.edit("Picture fit", |s| {
            let mut changed = false;
            for id in s.selection.clone() {
                s.document.update(id, |n| {
                    if n.holder.is_some() {
                        changed |= set(n, to);
                    }
                });
            }
            changed
        });
    }

    /// Copies one picture into every empty placeholder of its sheet: the selected
    /// placeholder's, or the first picture of the selected sheet.
    pub(crate) fn fill_all(&mut self) {
        let [id] = self.selection[..] else {
            return;
        };
        let Some(node) = self.document.node(id) else {
            return;
        };
        let (sheet, source) = match node.holder {
            Some(Holder::Sheet { .. }) => {
                let source = node.children().iter().find(|s| !s.children().is_empty());
                (id, source.map(|s| s.as_ref().clone()))
            }
            Some(Holder::Slot { .. }) => match self.document.parent_of(id) {
                Some(parent) => (parent, Some(node.clone())),
                None => return,
            },
            None => return,
        };
        let Some(picture) = source.and_then(|s| s.children().first().cloned()) else {
            return;
        };
        self.edit("Fill all", |s| {
            let empty: Vec<NodeId> = s
                .document
                .children(Some(sheet))
                .iter()
                .filter(|n| matches!(n.holder, Some(Holder::Slot { .. })))
                .filter(|n| n.visible && n.children().is_empty())
                .map(|n| n.id)
                .collect();
            for &slot in &empty {
                let mut copy = s.document.duplicate(&picture);
                // Placed back at the origin; fitting it centres it again.
                copy.transform = Affine::translate(Vec2::ZERO) * copy.transform;
                s.document.update(slot, |n| {
                    if let Some(children) = n.children_mut() {
                        *children = vec![Arc::new(copy)];
                    }
                    fit_content(n);
                });
            }
            !empty.is_empty()
        });
    }
}
