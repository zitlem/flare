//! States: the frames of an animation. Each has its own layers. As with pages, the one being
//! worked on lives in the document's own `layers`, and the others wait in `states`.

use crate::{Document, Node};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Most states a page can have.
pub const MAX_STATES: usize = 200;

/// A state that is not being worked on.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Frame {
    /// Layers, back to front.
    pub layers: Vec<Arc<Node>>,
    /// How long it shows, in milliseconds.
    pub delay: u32,
}

/// The delay of a new state.
pub fn default_delay() -> u32 {
    200
}

impl Document {
    /// How many states the current page has.
    pub fn state_count(&self) -> usize {
        self.states.len() + 1
    }

    /// The number of the current state, from 0.
    pub fn state_index(&self) -> usize {
        self.state.min(self.states.len())
    }

    /// Makes another state the current one. Returns false if nothing changes.
    pub fn go_to_state(&mut self, index: usize) -> bool {
        let now = self.state_index();
        if index == now || index >= self.state_count() {
            return false;
        }
        let current = Frame {
            layers: std::mem::take(&mut self.layers),
            delay: self.delay,
        };
        self.states.insert(now, current);
        let next = self.states.remove(index);
        self.state = index;
        self.layers = next.layers;
        self.delay = next.delay;
        true
    }

    /// Copies the current state, with new numbers for its objects, and goes to the copy.
    pub fn add_state(&mut self) -> bool {
        if self.state_count() >= MAX_STATES {
            return false;
        }
        let now = self.state_index();
        let layers = self.layers.clone();
        let copy = layers.iter().map(|l| Arc::new(self.duplicate(l))).collect();
        self.states.insert(
            now,
            Frame {
                layers,
                delay: self.delay,
            },
        );
        self.layers = copy;
        self.state = now + 1;
        true
    }

    /// Removes the current state, unless it is the only one.
    pub fn remove_state(&mut self) -> bool {
        if self.states.is_empty() {
            return false;
        }
        let index = self.state_index().min(self.states.len() - 1);
        let next = self.states.remove(index);
        self.layers = next.layers;
        self.delay = next.delay;
        self.state = index;
        true
    }

    /// Moves a state to another place in the order, and stays on the one being worked on.
    pub fn move_state(&mut self, from: usize, to: usize) -> bool {
        let count = self.state_count();
        if from == to || from >= count || to >= count {
            return false;
        }
        let now = self.state_index();
        // Take every state out, so the current one is moved like the others.
        let mut all = std::mem::take(&mut self.states);
        all.insert(
            now,
            Frame {
                layers: std::mem::take(&mut self.layers),
                delay: self.delay,
            },
        );
        let moved = all.remove(from);
        all.insert(to, moved);
        let at = if now == from {
            to
        } else {
            let after = if now > from { now - 1 } else { now };
            if after >= to { after + 1 } else { after }
        };
        let current = all.remove(at);
        (self.layers, self.delay, self.state, self.states) =
            (current.layers, current.delay, at, all);
        true
    }

    /// Gives every state of the page the same time on screen.
    pub fn set_all_delays(&mut self, ms: u32) -> bool {
        let changed = self.delay != ms || self.states.iter().any(|f| f.delay != ms);
        self.delay = ms;
        self.states.iter_mut().for_each(|f| f.delay = ms);
        changed
    }

    /// How long each state shows, in order.
    pub fn delays(&self) -> Vec<u32> {
        let mut out: Vec<u32> = self.states.iter().map(|f| f.delay).collect();
        out.insert(self.state_index(), self.delay);
        out
    }

    /// The layers of the state before this one, for seeing it through.
    pub fn previous_state(&self) -> &[Arc<Node>] {
        self.state_index()
            .checked_sub(1)
            .and_then(|i| self.states.get(i))
            .map_or(&[], |f| &f.layers)
    }

    /// Every set of layers in the file: each state of each page.
    pub fn every_layers_mut(&mut self) -> impl Iterator<Item = &mut Vec<Arc<Node>>> {
        let pages = self.others.iter_mut().flat_map(|p| {
            std::iter::once(&mut p.layers).chain(p.states.iter_mut().map(|f| &mut f.layers))
        });
        std::iter::once(&mut self.layers)
            .chain(self.states.iter_mut().map(|f| &mut f.layers))
            .chain(pages)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_move_and_the_one_worked_on_stays_current() {
        let mut d = Document::new(10.0, 10.0);
        for delay in [100, 200, 300] {
            if delay > 100 {
                d.add_state();
            }
            d.delay = delay;
        }
        d.go_to_state(1);
        let current = d.layers[0].id;
        assert!(d.move_state(0, 2));
        assert_eq!(d.delays(), vec![200, 300, 100]);
        assert_eq!((d.state_index(), d.layers[0].id), (0, current));
        assert!(d.move_state(0, 2));
        assert_eq!((d.state_index(), d.delays()), (2, vec![300, 100, 200]));
        assert!(d.move_state(1, 0));
        assert_eq!((d.state_index(), d.layers[0].id), (2, current));
        assert!(!d.move_state(0, 9));
        assert!(d.set_all_delays(50));
        assert_eq!(d.delays(), vec![50, 50, 50]);
    }

    #[test]
    fn states_are_copied_switched_and_kept_with_their_page() {
        let mut d = Document::new(10.0, 10.0);
        let first = d.layers[0].id;
        assert!(d.add_state());
        let second = d.layers[0].id;
        assert_ne!(first, second);
        d.delay = 500;
        assert_eq!((d.state_count(), d.state_index()), (2, 1));
        assert_eq!(d.previous_state()[0].id, first);
        assert!(d.go_to_state(0));
        assert_eq!((d.layers[0].id, d.delay), (first, default_delay()));
        d.add_page();
        assert_eq!(d.state_count(), 1);
        assert!(d.go_to_page(0));
        assert_eq!(d.state_count(), 2);
        assert_eq!(d.every_layers_mut().count(), 3);
        assert!(d.go_to_state(1) && d.remove_state());
        assert_eq!((d.state_count(), d.layers[0].id), (1, first));
        assert!(!d.remove_state());
    }
}
