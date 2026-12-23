//! Several pages in one file. The page being worked on lives in the document's own fields, so
//! everything that edits a document edits the current page; the others wait in `others`.

use crate::{Color, Content, Document, Guide, Node, Slice};
use kurbo::{Affine, Vec2};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// A page that is not being worked on.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Page {
    /// Name in the page list.
    pub name: String,
    /// Canvas width.
    pub width: f64,
    /// Canvas height.
    pub height: f64,
    /// Canvas color.
    pub background: Color,
    /// Layers, back to front.
    pub layers: Vec<Arc<Node>>,
    /// Ruler guides.
    pub guides: Vec<Guide>,
    /// Export slices.
    #[serde(default)]
    pub slices: Vec<Slice>,
    /// Shown beneath every other page.
    pub master: bool,
    /// The number of the symbol this page is the inside of.
    #[serde(default)]
    pub symbol: Option<u32>,
    /// The states not being worked on.
    #[serde(default)]
    pub states: Vec<crate::Frame>,
    /// Where the state in `layers` belongs among them.
    #[serde(default)]
    pub state: usize,
    /// How long that state shows, in milliseconds.
    #[serde(default = "crate::states::default_delay")]
    pub delay: u32,
}

impl Document {
    /// How many pages there are.
    pub fn page_count(&self) -> usize {
        self.others.len() + 1
    }

    /// The number of the current page, from 0.
    pub fn page_index(&self) -> usize {
        self.page.min(self.others.len())
    }

    /// Name, master flag and symbol flag of every page, in order.
    pub fn page_list(&self) -> Vec<(String, bool, bool)> {
        let mut list: Vec<_> = self
            .others
            .iter()
            .map(|p| (p.name.clone(), p.master, p.symbol.is_some()))
            .collect();
        list.insert(
            self.page_index(),
            (self.page_name.clone(), self.master, self.symbol.is_some()),
        );
        list
    }

    /// The current page as a value.
    fn current(&self) -> Page {
        Page {
            name: self.page_name.clone(),
            width: self.width,
            height: self.height,
            background: self.background,
            layers: self.layers.clone(),
            guides: self.guides.clone(),
            slices: self.slices.clone(),
            master: self.master,
            symbol: self.symbol,
            states: self.states.clone(),
            state: self.state,
            delay: self.delay,
        }
    }

    fn show(&mut self, page: Page) {
        self.page_name = page.name;
        self.width = page.width;
        self.height = page.height;
        self.background = page.background;
        self.layers = page.layers;
        self.guides = page.guides;
        self.slices = page.slices;
        self.master = page.master;
        self.symbol = page.symbol;
        self.states = page.states;
        self.state = page.state;
        self.delay = page.delay;
    }

    /// Gives the canvas a new size. `anchor` is the part of the drawing that stays put: 0 the
    /// left or top edge, 0.5 the middle, 1 the right or bottom. With `all_pages` the other
    /// pages take the size too, except the insides of symbols. Returns false if nothing changes.
    pub fn resize_canvas(
        &mut self,
        width: f64,
        height: f64,
        anchor: (f64, f64),
        all_pages: bool,
    ) -> bool {
        let size = (
            crate::usable_size(width).round(),
            crate::usable_size(height).round(),
        );
        let shift = |from: (f64, f64)| {
            Vec2::new(
                ((size.0 - from.0) * anchor.0.clamp(0.0, 1.0)).round(),
                ((size.1 - from.1) * anchor.1.clamp(0.0, 1.0)).round(),
            )
        };
        let mut changed = false;
        if size != (self.width, self.height) {
            self.move_content(shift((self.width, self.height)));
            (self.width, self.height) = size;
            changed = true;
        }
        if all_pages && self.symbol.is_none() {
            for page in &mut self.others {
                if page.symbol.is_some() || size == (page.width, page.height) {
                    continue;
                }
                let by = shift((page.width, page.height));
                let states = page.states.iter_mut().map(|f| &mut f.layers);
                for layers in std::iter::once(&mut page.layers).chain(states) {
                    move_layers(layers, by);
                }
                move_marks(&mut page.guides, &mut page.slices, by);
                (page.width, page.height) = size;
                changed = true;
            }
        }
        changed
    }

    /// Moves everything on the current page: every state, the guides and the slices.
    pub fn move_content(&mut self, by: Vec2) {
        let states = self.states.iter_mut().map(|f| &mut f.layers);
        for layers in std::iter::once(&mut self.layers).chain(states) {
            move_layers(layers, by);
        }
        move_marks(&mut self.guides, &mut self.slices, by);
    }

    /// Makes another page the current one. Returns false if nothing changes.
    pub fn go_to_page(&mut self, index: usize) -> bool {
        let now = self.page_index();
        if index == now || index >= self.page_count() {
            return false;
        }
        let current = self.current();
        self.others.insert(now, current);
        let next = self.others.remove(index);
        self.page = index;
        self.show(next);
        true
    }

    /// Adds an empty page of the same size after the current one and goes to it.
    pub fn add_page(&mut self) {
        let now = self.page_index();
        let current = self.current();
        let name = format!("Page {}", self.page_count() + 1);
        let layer = self.new_node("Layer 1", Content::layer(Vec::new()));
        self.others.insert(now, current);
        self.page = now + 1;
        self.page_name = name;
        self.layers = vec![Arc::new(layer)];
        self.guides.clear();
        self.slices.clear();
        self.master = false;
        self.symbol = None;
        self.single_state();
    }

    /// Drops all states but the current layers, as a new page has.
    fn single_state(&mut self) {
        self.states.clear();
        self.state = 0;
        self.delay = crate::states::default_delay();
    }

    /// Copies the current page, with new numbers for its objects.
    pub fn duplicate_page(&mut self) {
        let now = self.page_index();
        let current = self.current();
        let layers = current
            .layers
            .iter()
            .map(|l| Arc::new(self.duplicate(l)))
            .collect();
        self.others.insert(now, current);
        self.page = now + 1;
        self.page_name = format!("{} copy", self.page_name);
        self.layers = layers;
        // Only the state being looked at is copied.
        self.single_state();
        self.master = false;
        self.symbol = None;
    }

    /// Removes the current page, unless it is the only one.
    pub fn remove_page(&mut self) -> bool {
        if self.others.is_empty() {
            return false;
        }
        let index = self.page_index().min(self.others.len() - 1);
        let next = self.others.remove(index);
        self.page = index;
        self.show(next);
        true
    }

    /// Names the current page.
    pub fn rename_page(&mut self, name: String) {
        self.page_name = name;
    }

    /// Makes the current page the one shown beneath the others, or stops it being that.
    pub fn set_master(&mut self, master: bool) {
        self.others.iter_mut().for_each(|p| p.master = false);
        self.master = master;
    }

    /// Layers of the master page, when it is not the current one. Symbols stand alone.
    pub fn master_layers(&self) -> &[Arc<Node>] {
        if self.symbol.is_some() {
            return &[];
        }
        self.others
            .iter()
            .find(|p| p.master)
            .map_or(&[], |p| &p.layers)
    }

    /// The slices of every page.
    pub(crate) fn every_slices_mut(&mut self) -> impl Iterator<Item = &mut Slice> {
        self.slices
            .iter_mut()
            .chain(self.others.iter_mut().flat_map(|p| p.slices.iter_mut()))
    }

    /// The layers of every page.
    pub fn all_layers(&self) -> impl Iterator<Item = &Arc<Node>> {
        let pages = self.others.iter().flat_map(|p| {
            p.layers
                .iter()
                .chain(p.states.iter().flat_map(|f| &f.layers))
        });
        self.layers
            .iter()
            .chain(self.states.iter().flat_map(|f| &f.layers))
            .chain(pages)
    }

    /// This document with its first page current, as the file preview shows it.
    pub fn first_page(&self) -> Document {
        let mut copy = self.clone();
        copy.go_to_page(0);
        copy.go_to_state(0);
        copy
    }
}

fn move_layers(layers: &mut [Arc<Node>], by: Vec2) {
    if by != Vec2::ZERO {
        for layer in layers {
            let layer = Arc::make_mut(layer);
            layer.transform = Affine::translate(by) * layer.transform;
        }
    }
}

fn move_marks(guides: &mut [Guide], slices: &mut [Slice], by: Vec2) {
    for guide in guides {
        guide.position += if guide.vertical { by.x } else { by.y };
    }
    for slice in slices {
        slice.area = slice.area + by;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_added_switched_and_removed() {
        let mut d = Document::new(100.0, 50.0);
        d.set_master(true);
        let first = d.layers[0].id;
        d.add_page();
        d.width = 300.0;
        assert_eq!((d.page_count(), d.page_index()), (2, 1));
        assert_eq!(d.master_layers()[0].id, first);
        assert!(d.go_to_page(0));
        assert_eq!((d.width, d.layers[0].id), (100.0, first));
        assert!(
            d.master_layers().is_empty(),
            "the master is not drawn under itself"
        );
        d.duplicate_page();
        assert_eq!(
            d.page_list()
                .iter()
                .map(|p| p.0.as_str())
                .collect::<Vec<_>>(),
            ["Page 1", "Page 1 copy", "Page 2"]
        );
        assert_ne!(d.layers[0].id, first);
        assert!(d.remove_page());
        assert_eq!(d.page_name, "Page 2");
        assert_eq!(d.width, 300.0);
        assert!(d.remove_page());
        assert!(!d.remove_page());
    }
}
