//! Undo and redo. Each step keeps the whole document as it was; unchanged objects are shared
//! between versions, so a step costs little. There is no limit on the number of steps.

use flare_model::{Document, NodeId};

struct Step {
    label: String,
    document: Document,
    selection: Vec<NodeId>,
}

/// The changes made to one document.
#[derive(Default)]
pub struct History {
    done: Vec<Step>,
    undone: Vec<Step>,
}

impl History {
    /// Adds a step holding the state from before a change.
    pub(crate) fn push(&mut self, label: &str, document: Document, selection: Vec<NodeId>) {
        self.done.push(Step {
            label: label.into(),
            document,
            selection,
        });
        self.undone.clear();
    }

    /// Forgets the last step, for a change made of two.
    pub(crate) fn pop(&mut self) {
        self.done.pop();
    }

    /// Names of the changes, oldest first, and how many of them are applied.
    pub fn labels(&self) -> (Vec<String>, usize) {
        let names = self
            .done
            .iter()
            .chain(self.undone.iter().rev())
            .map(|s| s.label.clone());
        (names.collect(), self.done.len())
    }

    fn step(
        from: &mut Vec<Step>,
        to: &mut Vec<Step>,
        document: &mut Document,
        selection: &[NodeId],
    ) -> Option<Vec<NodeId>> {
        let step = from.pop()?;
        let current = std::mem::replace(document, step.document);
        to.push(Step {
            label: step.label,
            document: current,
            selection: selection.to_vec(),
        });
        Some(step.selection)
    }

    pub(crate) fn undo(
        &mut self,
        document: &mut Document,
        selection: &[NodeId],
    ) -> Option<Vec<NodeId>> {
        Self::step(&mut self.done, &mut self.undone, document, selection)
    }

    pub(crate) fn redo(
        &mut self,
        document: &mut Document,
        selection: &[NodeId],
    ) -> Option<Vec<NodeId>> {
        Self::step(&mut self.undone, &mut self.done, document, selection)
    }
}
