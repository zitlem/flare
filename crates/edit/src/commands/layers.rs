//! What the layer list does: reordering, copying, merging and moving between layers.

use crate::Session;
use crate::commands::Arrange;
use crate::transform::lift;
use flare_model::{Content, Node, NodeId};
use std::sync::Arc;

fn is_layer(node: &Node) -> bool {
    matches!(node.content, Content::Group { layer: true, .. })
}

impl Session {
    pub(super) fn arrange_node(&mut self, id: NodeId, to: Arrange) -> bool {
        let parent = self.document.parent_of(id);
        let Some(list) = self.document.children_mut(parent) else {
            return false;
        };
        let Some(at) = list.iter().position(|n| n.id == id) else {
            return false;
        };
        let last = list.len() - 1;
        let new = match to {
            Arrange::Front => last,
            Arrange::Back => 0,
            Arrange::Forward => (at + 1).min(last),
            Arrange::Backward => at.saturating_sub(1),
        };
        if new == at {
            return false;
        }
        let node = list.remove(at);
        list.insert(new, node);
        true
    }

    pub(super) fn duplicate_node(&mut self, id: NodeId) {
        self.edit("Duplicate", |s| {
            let Some(node) = s.document.node(id).cloned() else {
                return false;
            };
            let parent = s.document.parent_of(id);
            let Some(at) = s.document.children(parent).iter().position(|n| n.id == id) else {
                return false;
            };
            let mut copy = s.document.duplicate(&node);
            if is_layer(&copy) {
                copy.name = format!("{} 2", copy.name);
                s.layer = copy.id;
                s.selection.clear();
            } else {
                s.selection = vec![copy.id];
            }
            s.document.insert(parent, Some(at + 1), Arc::new(copy));
            true
        });
    }

    pub(super) fn merge_down(&mut self, id: NodeId) {
        self.edit("Merge down", |s| {
            let parent = s.document.parent_of(id);
            let list = s.document.children(parent);
            let Some(at) = list.iter().position(|n| n.id == id) else {
                return false;
            };
            let (Some(node), Some(below)) =
                (list.get(at), at.checked_sub(1).and_then(|b| list.get(b)))
            else {
                return false;
            };
            if !is_layer(node) || !is_layer(below) || below.locked {
                return false;
            }
            let (node, below) = (node.clone(), below.id);
            let lifted: Vec<_> = node.children().iter().map(|c| lift(&node, c)).collect();
            s.document.remove(id);
            for child in lifted {
                s.document.insert(Some(below), None, child);
            }
            s.layer = below;
            s.selection.clear();
            true
        });
    }

    pub(super) fn move_to_layer(&mut self, layer: NodeId) {
        self.edit("Move to layer", |s| {
            if !s.document.node(layer).is_some_and(is_layer) {
                return false;
            }
            let mut moved = false;
            for id in s.ordered() {
                if s.document.parent_of(id) == Some(layer) {
                    continue;
                }
                let count = s.document.children(Some(layer)).len();
                moved |= s.move_node(id, Some(layer), count);
            }
            if moved {
                s.scope = None;
                s.layer = layer;
            }
            moved
        });
    }

    pub(super) fn show_only(&mut self, id: NodeId) {
        self.edit("Show only", |s| {
            let parent = s.document.parent_of(id);
            let beside: Vec<(NodeId, bool)> = s
                .document
                .children(parent)
                .iter()
                .map(|n| (n.id, n.visible))
                .collect();
            if !beside.iter().any(|b| b.0 == id) {
                return false;
            }
            let alone = beside.iter().all(|&(n, visible)| visible == (n == id));
            for (n, _) in &beside {
                s.document
                    .update(*n, |node| node.visible = alone || *n == id);
            }
            true
        });
    }
}
