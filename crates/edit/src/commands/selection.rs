//! Selecting, deleting, the clipboard and where objects are in the layers.

use super::*;

impl Session {
    /// Selects a node from the layer list. A layer becomes the one new objects go into.
    pub(super) fn select(&mut self, id: NodeId, add: bool) {
        let Some(node) = self.document.node(id) else {
            return;
        };
        if matches!(node.content, Content::Group { layer: true, .. }) {
            self.layer = id;
            self.scope = None;
            self.selection.clear();
            return;
        }
        // Objects inside a group can be picked from the list: edit inside that group.
        self.scope = self.document.parent_of(id).filter(|&p| {
            matches!(
                self.document.node(p).map(|n| &n.content),
                Some(Content::Group { layer: false, .. } | Content::Boolean { .. })
            )
        });
        if add {
            match self.selection.iter().position(|&s| s == id) {
                Some(at) => {
                    self.selection.remove(at);
                }
                None => self.selection.push(id),
            }
        } else {
            self.selection = vec![id];
        }
    }

    pub(super) fn select_all(&mut self) {
        let editable = |nodes: &[Arc<Node>]| {
            nodes
                .iter()
                .filter(|n| n.visible && !n.locked)
                .map(|n| n.id)
                .collect::<Vec<_>>()
        };
        self.selection = match self.scope {
            Some(group) => editable(self.document.children(Some(group))),
            None => self
                .document
                .layers
                .iter()
                .filter(|l| l.visible && !l.locked)
                .flat_map(|l| editable(l.children()))
                .collect(),
        };
    }

    pub(super) fn delete(&mut self) {
        // Delete takes the picture out of a box first, and only an empty box out of its sheet.
        // A removed box stays in the grid, out of sight, so it is not laid out again.
        if self.empty_filled_boxes() || self.remove_boxes(&self.selection.clone()) {
            return;
        }
        // With points selected, Delete removes the point rather than the path.
        if self.tool == Tool::Points
            && let (Some((s, i)), [id]) = (self.anchor, &self.selection[..])
        {
            let id = *id;
            self.edit("Delete point", |session| {
                let mut remaining = 0;
                session.document.update(id, |node| {
                    if let Content::Shape { geometry, .. } = &mut node.content {
                        if !matches!(geometry, Geometry::Path { .. }) {
                            *geometry = Geometry::Path {
                                path: flare_model::Path::from_bez(&geometry.outline()),
                            };
                        }
                        if let Geometry::Path { path } = geometry {
                            if let Some(sub) = path.subpaths.get_mut(s)
                                && i < sub.anchors.len()
                            {
                                sub.anchors.remove(i);
                            }
                            path.subpaths.retain(|p| p.anchors.len() > 1);
                            remaining = path.subpaths.len();
                        }
                    }
                });
                if remaining == 0 {
                    session.document.remove(id);
                    session.prune();
                }
                session.anchor = None;
                true
            });
            return;
        }
        self.edit("Delete", |s| {
            let mut removed = false;
            for id in std::mem::take(&mut s.selection) {
                removed |= s.document.remove(id).is_some();
            }
            s.prune();
            removed
        });
    }

    /// Copies of the selection placed just in front of the originals; they become selected.
    pub(crate) fn duplicate_selection(&mut self, by: Vec2) -> bool {
        let mut copies = Vec::new();
        for id in std::mem::take(&mut self.selection) {
            let Some(node) = self.document.node(id).cloned() else {
                continue;
            };
            let parent = self.document.parent_of(id);
            let index = self
                .document
                .children(parent)
                .iter()
                .position(|n| n.id == id);
            let copy = self.document.duplicate(&node);
            let new = copy.id;
            self.document
                .insert(parent, index.map(|i| i + 1), Arc::new(copy));
            copies.push(new);
        }
        translate(&mut self.document, &copies, by);
        self.selection = copies;
        !self.selection.is_empty()
    }

    pub(super) fn copy(&mut self) {
        let nodes: Vec<Node> = self
            .selection
            .iter()
            .filter_map(|&id| {
                let mut node = self.document.node(id)?.clone();
                node.transform = self.document.world_transform(id);
                Some(node)
            })
            .collect();
        if !nodes.is_empty() {
            self.clipboard = Clipboard {
                nodes,
                images: self.document.images.clone(),
            };
        }
    }

    /// What was copied, for pasting into another document.
    pub fn clipboard(&self) -> &Clipboard {
        &self.clipboard
    }

    /// Replaces what was copied.
    pub fn set_clipboard(&mut self, clipboard: Clipboard) {
        self.clipboard = clipboard;
    }

    pub(super) fn paste(&mut self) {
        let Clipboard { mut nodes, images } = self.clipboard.clone();
        // Pictures get numbers of their own in this document.
        let mut numbers = std::collections::BTreeMap::new();
        for (old, asset) in images {
            let found = self
                .document
                .images
                .iter()
                .find(|(_, a)| Arc::ptr_eq(a, &asset));
            let new = match found {
                Some((&id, _)) => id,
                None => {
                    let id = self.document.images.keys().next_back().map_or(1, |k| k + 1);
                    self.document.images.insert(id, asset);
                    id
                }
            };
            numbers.insert(old, new);
        }
        nodes.iter_mut().for_each(|n| renumber(n, &numbers));
        // Instances of symbols this document does not have come across as groups.
        let known: Vec<u32> = self.document.symbols().iter().map(|s| s.0).collect();
        for node in &mut nodes {
            if let Content::Instance { symbol, shown } = &node.content
                && (!known.contains(symbol) || self.document.would_loop(*symbol))
            {
                let (layers, transform) = (shown.0.clone(), node.transform);
                *node = self.document.break_apart(&layers, transform);
            }
        }
        self.place("Paste", nodes);
    }

    /// Adds nodes whose transforms are in document coordinates, and selects them.
    pub fn place_backdrop(&mut self, mut node: Node) {
        self.edit("Place scene", |s| {
            let Some(layer) = s.document.layers.first().map(|l| l.id) else {
                return false;
            };
            // One scene at a time: the one before would only hide under the new one.
            let old: Vec<_> = s
                .document
                .layers
                .iter()
                .flat_map(|l| l.children())
                .filter(|n| n.backdrop)
                .map(|n| n.id)
                .collect();
            for id in old {
                s.document.remove(id);
            }
            node.backdrop = true;
            s.selection = vec![node.id];
            s.scope = None;
            s.document
                .insert(Some(layer), Some(0), std::sync::Arc::new(node));
            true
        });
    }

    /// Puts objects on the drawing, selected.
    pub fn place(&mut self, label: &str, nodes: Vec<Node>) {
        self.edit(label, |s| {
            let parent = s.target();
            let to_world = s.document.world_transform(parent);
            if nodes.is_empty() || to_world.determinant().abs() < 1e-12 {
                return false;
            }
            s.selection.clear();
            for node in &nodes {
                let mut copy = s.document.duplicate(node);
                copy.transform = to_world.inverse() * copy.transform;
                s.selection.push(copy.id);
                s.document.insert(Some(parent), None, Arc::new(copy));
            }
            true
        });
    }

    /// The selection in back-to-front order.
    pub(crate) fn ordered(&self) -> Vec<NodeId> {
        let mut with_path: Vec<(Vec<usize>, NodeId)> = self
            .selection
            .iter()
            .filter_map(|&id| {
                let path = self.document.path_to(id)?;
                let mut parent = None;
                let mut indexes = Vec::new();
                for step in path {
                    indexes.push(
                        self.document
                            .children(parent)
                            .iter()
                            .position(|n| n.id == step)?,
                    );
                    parent = Some(step);
                }
                Some((indexes, id))
            })
            .collect();
        with_path.sort();
        with_path.into_iter().map(|(_, id)| id).collect()
    }

    pub(super) fn move_node(&mut self, id: NodeId, parent: Option<NodeId>, index: usize) -> bool {
        // A node cannot go inside itself, and only layers live at the top.
        if parent
            .is_some_and(|p| p == id || self.document.path_to(p).is_none_or(|t| t.contains(&id)))
        {
            return false;
        }
        let Some(node) = self.document.node(id) else {
            return false;
        };
        let above = parent.map_or(0, |p| self.document.path_to(p).map_or(0, |t| t.len()));
        if above + depth(node) > MAX_DEPTH {
            return false;
        }
        let is_layer = matches!(node.content, Content::Group { layer: true, .. });
        if parent.is_none() && !is_layer {
            return false;
        }
        if self.document.parent_of(id).is_none() && self.document.layers.len() <= 1 {
            return false;
        }
        let to_world = parent.map_or(Affine::IDENTITY, |p| self.document.world_transform(p));
        if to_world.determinant().abs() < 1e-12 {
            return false;
        }
        let world = self.document.world_transform(id);
        let old_parent = self.document.parent_of(id);
        let old_index = self
            .document
            .children(old_parent)
            .iter()
            .position(|n| n.id == id);
        let Some(node) = self.document.remove(id) else {
            return false;
        };
        let mut node = node.as_ref().clone();
        node.transform = to_world.inverse() * world;
        let index = match old_index {
            Some(old) if old_parent == parent && old < index => index - 1,
            _ => index,
        };
        self.document.insert(parent, Some(index), Arc::new(node))
    }

    /// The point at the middle of the canvas, where pasted and imported things go.
    pub fn middle(&self) -> Point {
        self.document.canvas().center()
    }
}
