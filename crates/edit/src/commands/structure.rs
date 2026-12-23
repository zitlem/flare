//! Groups, masks and symbols.

use super::*;

impl Session {
    /// Gathers the selection into a group, or into combined shapes.
    pub(super) fn group(&mut self, combine: Option<BoolOp>) {
        let label = if combine.is_some() {
            "Combine"
        } else {
            "Group"
        };
        self.edit(label, |s| {
            let ids = s.ordered();
            // Only things with an outline can be combined.
            if combine.is_some() && (ids.len() < 2 || ids.iter().any(|&id| !s.has_area(id))) {
                return false;
            }
            // The group takes the place of the front-most selected object.
            let Some(&front) = ids.last() else {
                return false;
            };
            let parent = s.document.parent_of(front);
            let deepest = ids
                .iter()
                .filter_map(|&id| Some(depth(s.document.node(id)?)))
                .max();
            let above = s.document.path_to(front).map_or(0, |p| p.len());
            if parent.is_none() || above + deepest.unwrap_or(0) > MAX_DEPTH {
                return false;
            }
            let to_parent = s.document.parent_transform(front);
            if to_parent.determinant().abs() < 1e-12 {
                return false;
            }
            let front_index = s
                .document
                .children(parent)
                .iter()
                .position(|n| n.id == front)
                .unwrap_or(0);
            let below = s.document.children(parent)[..front_index]
                .iter()
                .filter(|n| !ids.contains(&n.id))
                .count();
            let mut children = Vec::new();
            for &id in &ids {
                let world = s.document.world_transform(id);
                if let Some(node) = s.document.remove(id) {
                    let mut node = node.as_ref().clone();
                    node.transform = to_parent.inverse() * world;
                    children.push(Arc::new(node));
                }
            }
            let (name, content) = match combine {
                Some(op) => {
                    // The result is painted like the back-most original.
                    let style = children
                        .iter()
                        .find_map(|c| painted(c))
                        .and_then(|n| n.style().cloned())
                        .unwrap_or_default();
                    let content = Content::Boolean {
                        op,
                        children,
                        style,
                        cache: Default::default(),
                    };
                    ("Combined shape", content)
                }
                None => (
                    "Group",
                    Content::Group {
                        children,
                        layer: false,
                    },
                ),
            };
            let group = s.document.new_node(name, content);
            s.selection = vec![group.id];
            s.document.insert(parent, Some(below), Arc::new(group))
        });
    }

    pub(super) fn ungroup(&mut self) {
        self.edit("Ungroup", |s| {
            let mut released = Vec::new();
            let mut changed = false;
            for id in std::mem::take(&mut s.selection) {
                let group = s.document.node(id).cloned();
                match group {
                    Some(group)
                        if matches!(
                            group.content,
                            Content::Group { layer: false, .. } | Content::Boolean { .. }
                        ) =>
                    {
                        let parent = s.document.parent_of(id);
                        let index = s
                            .document
                            .children(parent)
                            .iter()
                            .position(|n| n.id == id)
                            .unwrap_or(0);
                        s.document.remove(id);
                        for (at, child) in (index..).zip(group.children()) {
                            released.push(child.id);
                            s.document.insert(parent, Some(at), lift(&group, child));
                        }
                        changed = true;
                    }
                    Some(Node {
                        content: Content::Instance { ref shown, .. },
                        transform,
                        ..
                    }) => {
                        // An instance becomes an ordinary group of its own.
                        let parent = s.document.parent_of(id);
                        let index = s.document.children(parent).iter().position(|n| n.id == id);
                        let copy = s.document.break_apart(&shown.0, transform);
                        released.push(copy.id);
                        s.document.remove(id);
                        s.document.insert(parent, index, Arc::new(copy));
                        changed = true;
                    }
                    _ => released.push(id),
                }
            }
            s.selection = released;
            s.prune();
            changed
        });
    }

    pub(super) fn make_mask(&mut self) {
        let front = self.ordered().last().copied();
        if self.selection.len() < 2 || !front.is_some_and(|id| self.has_area(id)) {
            return;
        }
        let before = self.document.clone();
        let selection = self.selection.clone();
        let depth = self.history.labels().1;
        self.group(None);
        if self.history.labels().1 == depth {
            return;
        }
        // Record the grouping and the clipping as one step.
        self.history.pop();
        if let [group] = self.selection[..] {
            self.document.update(group, |n| {
                n.clip = true;
                n.name = "Masked group".into();
            });
        }
        self.commit("Mask", before, selection);
    }

    pub(super) fn make_symbol(&mut self, name: &str) {
        self.edit("Make symbol", |s| {
            let ids = s.ordered();
            let Some(area) = s.selection_bounds() else {
                return false;
            };
            let Some(&front) = ids.last() else {
                return false;
            };
            let parent = s.document.parent_of(front);
            let to_parent = s.document.parent_transform(front);
            if parent.is_none() || to_parent.determinant().abs() < 1e-12 {
                return false;
            }
            // The symbol's contents start at its own top left.
            let mut nodes = Vec::new();
            for &id in &ids {
                let world = s.document.world_transform(id);
                if let Some(node) = s.document.remove(id) {
                    let mut node = node.as_ref().clone();
                    node.transform = Affine::translate(-area.origin().to_vec2()) * world;
                    nodes.push(Arc::new(node));
                }
            }
            let name = if name.trim().is_empty() {
                "Symbol"
            } else {
                name.trim()
            };
            let symbol = s
                .document
                .add_symbol(name, area.width(), area.height(), nodes);
            let Some(mut instance) = s.document.instance(symbol) else {
                return false;
            };
            instance.transform = to_parent.inverse() * Affine::translate(area.origin().to_vec2());
            s.selection = vec![instance.id];
            s.document.insert(parent, None, Arc::new(instance))
        });
    }

    pub(super) fn place_symbol(&mut self, symbol: u32) {
        if self.document.would_loop(symbol) {
            return;
        }
        let middle = self.middle();
        let Some(mut instance) = self.document.instance(symbol) else {
            return;
        };
        if let Some(b) = instance.local_box() {
            instance.transform = Affine::translate((middle - b.center()).round());
        }
        self.place("Place symbol", vec![instance]);
    }
}
