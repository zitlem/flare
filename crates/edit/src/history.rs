//! Undo and redo. Each step keeps the whole document as it was; unchanged objects are shared
//! between versions, so a step costs little. There is no limit on the number of steps.

use flare_model::{Document, NodeId};

struct Step {
    label: String,
    /// The command that made the step, as JSON, if one did.
    script: Option<String>,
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
            script: None,
            document,
            selection,
        });
        self.undone.clear();
    }

    /// How many changes are applied.
    pub(crate) fn len(&self) -> usize {
        self.done.len()
    }

    /// Records what made the last step.
    pub(crate) fn script_last(&mut self, script: String) {
        if let Some(step) = self.done.last_mut() {
            step.script = Some(script);
        }
    }

    /// The commands behind the last `count` applied steps, oldest first; `None` for a step no
    /// command made.
    pub(crate) fn scripts(&self, count: usize) -> Vec<(String, Option<String>)> {
        let from = self.done.len().saturating_sub(count);
        self.done[from..]
            .iter()
            .map(|s| (s.label.clone(), s.script.clone()))
            .collect()
    }

    /// Makes every step after `mark` into one, and returns whether there was any.
    pub(crate) fn join(&mut self, label: &str, mark: usize) -> bool {
        if self.done.len() <= mark {
            return false;
        }
        self.done.truncate(mark + 1);
        if let Some(step) = self.done.last_mut() {
            step.label = label.into();
            step.script = None;
        }
        true
    }

    pub(crate) fn forget_undone(&mut self) {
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
            script: step.script,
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
