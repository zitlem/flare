//! Things defined once and used many times: symbols and saved styles.

use crate::{Blend, Color, Content, Document, Effect, Node, Page, Style};
use kurbo::Affine;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// The layers an instance shows. They are filled in from the symbol, never saved with the
/// instance, and do not take part in comparing nodes.
#[derive(Debug, Clone, Default)]
pub struct Shown(pub Arc<Vec<Arc<Node>>>);

impl PartialEq for Shown {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

/// A look saved under a name, to give to many objects.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedStyle {
    /// Number within the document.
    pub id: u32,
    /// Name in the list.
    pub name: String,
    /// Fill and stroke.
    pub style: Style,
    /// Live effects.
    pub effects: Vec<Effect>,
    /// Blend mode.
    pub blend: Blend,
    /// Opacity.
    pub opacity: f64,
}

impl SavedStyle {
    fn give_to(&self, node: &mut Node) {
        if let Some(style) = node.style_mut() {
            *style = self.style.clone();
        }
        node.effects = self.effects.clone();
        node.blend = self.blend;
        node.opacity = self.opacity;
        node.style_id = Some(self.id);
    }
}

/// Symbols may hold symbols, but only this deep.
const NESTING: usize = 4;

/// Changes every node in a list and below it, copying only what is changed.
fn each(
    nodes: &mut [Arc<Node>],
    wanted: &dyn Fn(&Node) -> bool,
    change: &dyn Fn(&mut Node),
) -> bool {
    let mut changed = false;
    for node in nodes {
        if wanted(node) {
            change(Arc::make_mut(node));
            changed = true;
        }
        if node.children().iter().any(|c| any(c, wanted)) {
            let node = Arc::make_mut(node);
            node.invalidate();
            if let Some(children) = node.children_mut() {
                changed |= each(children, wanted, change);
            }
        }
    }
    changed
}

fn any(node: &Node, wanted: &dyn Fn(&Node) -> bool) -> bool {
    wanted(node) || node.children().iter().any(|c| any(c, wanted))
}

/// The layers of state `index`, where the one being worked on is kept apart from the others.
fn pick<'a>(
    layers: &'a [Arc<Node>],
    states: &'a [crate::Frame],
    current: usize,
    index: usize,
) -> Option<&'a [Arc<Node>]> {
    if index == current {
        return Some(layers);
    }
    let at = index - usize::from(index > current);
    states.get(at).map(|f| f.layers.as_slice())
}

impl Document {
    /// The layers of one state of a symbol, as they are stored.
    fn symbol_layers_at(&self, symbol: u32, index: usize) -> Option<&[Arc<Node>]> {
        if self.symbol == Some(symbol) {
            return pick(&self.layers, &self.states, self.state_index(), index);
        }
        let page = self.others.iter().find(|p| p.symbol == Some(symbol))?;
        let current = page.state.min(page.states.len());
        pick(&page.layers, &page.states, current, index)
    }

    /// An instance shows its symbol's first state.
    fn symbol_layers(&self, symbol: u32) -> Option<&[Arc<Node>]> {
        self.symbol_layers_at(symbol, 0)
    }

    /// What one state of a symbol shows, with the instances inside it filled in. `None` if it
    /// has no such state.
    pub fn symbol_state(&self, symbol: u32, index: usize) -> Option<Vec<Arc<Node>>> {
        let mut layers = self.symbol_layers_at(symbol, index)?.to_vec();
        self.fill(&mut layers, 1);
        Some(layers)
    }

    /// Gives a symbol its button states, Over and Down, as copies of its first.
    pub fn add_button_states(&mut self, symbol: u32) {
        let Some(at) = self.others.iter().position(|p| p.symbol == Some(symbol)) else {
            return;
        };
        let first = self.others[at].layers.clone();
        while self.others[at].states.len() < 2 {
            let copy = first.iter().map(|l| Arc::new(self.duplicate(l))).collect();
            self.others[at].states.push(crate::Frame {
                layers: copy,
                delay: crate::states::default_delay(),
            });
        }
    }

    /// Numbers and names of the symbols, in page order.
    pub fn symbols(&self) -> Vec<(u32, String)> {
        let mut list: Vec<(usize, u32, String)> = self
            .others
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let at = if i >= self.page_index() { i + 1 } else { i };
                Some((at, p.symbol?, p.name.clone()))
            })
            .collect();
        if let Some(symbol) = self.symbol {
            list.push((self.page_index(), symbol, self.page_name.clone()));
        }
        list.sort();
        list.into_iter().map(|(_, s, name)| (s, name)).collect()
    }

    /// A new symbol page holding `nodes`, which are placed within `width` by `height`. The
    /// current page stays the same. Returns the symbol's number.
    pub fn add_symbol(
        &mut self,
        name: &str,
        width: f64,
        height: f64,
        nodes: Vec<Arc<Node>>,
    ) -> u32 {
        let number = self.symbols().iter().map(|s| s.0).max().unwrap_or(0) + 1;
        let layer = self.new_node("Layer 1", Content::layer(nodes));
        self.others.push(Page {
            name: name.into(),
            width: crate::usable_size(width),
            height: crate::usable_size(height),
            background: Color::CLEAR,
            layers: vec![Arc::new(layer)],
            guides: Vec::new(),
            slices: Vec::new(),
            master: false,
            symbol: Some(number),
            states: Vec::new(),
            state: 0,
            delay: crate::states::default_delay(),
        });
        number
    }

    /// An instance of a symbol, ready to insert.
    pub fn instance(&mut self, symbol: u32) -> Option<Node> {
        let name = self.symbols().into_iter().find(|s| s.0 == symbol)?.1;
        let shown = Shown(Arc::new(self.resolved(symbol, 0)));
        Some(self.new_node(&name, Content::Instance { symbol, shown }))
    }

    /// A symbol's layers with the instances inside them filled in.
    fn resolved(&self, symbol: u32, depth: usize) -> Vec<Arc<Node>> {
        let mut layers = self
            .symbol_layers(symbol)
            .map_or_else(Vec::new, <[_]>::to_vec);
        self.fill(&mut layers, depth + 1);
        layers
    }

    fn fill(&self, nodes: &mut [Arc<Node>], depth: usize) {
        let is_instance = |n: &Node| matches!(n.content, Content::Instance { .. });
        each(nodes, &is_instance, &|node| {
            if let Content::Instance { symbol, shown } = &mut node.content {
                let layers = if depth >= NESTING {
                    Vec::new()
                } else {
                    self.resolved(*symbol, depth)
                };
                *shown = Shown(Arc::new(layers));
            }
        });
    }

    /// Gives a bitmap object its pixels, wherever in the document it is.
    pub fn set_bitmap(&mut self, id: crate::NodeId, pixels: crate::Raster) {
        let wanted = |n: &Node| n.id == id;
        let give = |n: &mut Node| {
            if let Content::Bitmap {
                width,
                height,
                pixels: own,
            } = &mut n.content
            {
                (*width, *height) = (pixels.width(), pixels.height());
                *own = pixels.clone();
            }
        };
        for layers in self.every_layers_mut() {
            each(layers, &wanted, &give);
        }
    }

    /// Gives a node's mask its pixels, after loading them from a file.
    pub fn set_mask(&mut self, id: crate::NodeId, pixels: crate::Raster) {
        let wanted = |n: &Node| n.id == id;
        let give = |n: &mut Node| {
            if let Some(mask) = &mut n.mask
                && (mask.pixels.width(), mask.pixels.height()) == (pixels.width(), pixels.height())
            {
                mask.pixels = pixels.clone();
            }
        };
        for layers in self.every_layers_mut() {
            each(layers, &wanted, &give);
        }
    }

    /// Gives a node's paint layer its pixels, after loading them from a file.
    pub fn set_paint(&mut self, id: crate::NodeId, pixels: crate::Raster) {
        let wanted = |n: &Node| n.id == id;
        let give = |n: &mut Node| {
            if let Some(paint) = &mut n.paint
                && (paint.width, paint.height) == (pixels.width(), pixels.height())
            {
                paint.pixels = pixels.clone();
            }
        };
        for layers in self.every_layers_mut() {
            each(layers, &wanted, &give);
        }
    }

    /// Brings every instance up to date with its symbol.
    pub fn relink(&mut self) {
        if self.symbols().is_empty() {
            return;
        }
        // Filling reads the symbols' own layers, so work on a copy of each set.
        let mut filled: Vec<Vec<Arc<Node>>> = self.every_layers_mut().map(|l| l.clone()).collect();
        for layers in &mut filled {
            self.fill(layers, 0);
        }
        for (layers, new) in self.every_layers_mut().zip(filled) {
            *layers = new;
        }
    }

    /// True if showing `symbol` on the current page would make a symbol contain itself.
    pub fn would_loop(&self, symbol: u32) -> bool {
        let Some(current) = self.symbol else {
            return false;
        };
        let uses =
            |n: &Node| matches!(n.content, Content::Instance { symbol: s, .. } if s == current);
        symbol == current || self.resolved(symbol, 0).iter().any(|l| any(l, &uses))
    }

    /// Copies of a symbol's layers as ordinary groups, placed by `transform`.
    pub fn break_apart(&mut self, layers: &[Arc<Node>], transform: Affine) -> Node {
        let children = layers
            .iter()
            .map(|l| {
                let mut copy = self.duplicate(l);
                if let Content::Group { layer, .. } = &mut copy.content {
                    *layer = false;
                }
                Arc::new(copy)
            })
            .collect();
        let mut group = self.new_node(
            "Group",
            Content::Group {
                children,
                layer: false,
            },
        );
        group.transform = transform;
        group
    }

    /// Saves the look of a node under a name and links the node to it.
    pub fn save_style(&mut self, name: &str, from: &Node) -> u32 {
        let id = self.styles.iter().map(|s| s.id).max().unwrap_or(0) + 1;
        self.styles.push(SavedStyle {
            id,
            name: name.into(),
            style: from.style().cloned().unwrap_or_default(),
            effects: from.effects.clone(),
            blend: from.blend,
            opacity: from.opacity,
        });
        id
    }

    /// Gives a node a saved style.
    pub fn apply_style(&mut self, id: u32, node: crate::NodeId) -> bool {
        let Some(style) = self.styles.iter().find(|s| s.id == id).cloned() else {
            return false;
        };
        self.update(node, |n| style.give_to(n))
    }

    /// Redefines a saved style from a node; every object using it, on every page, follows.
    pub fn redefine_style(&mut self, id: u32, from: &Node) -> bool {
        let Some(saved) = self.styles.iter_mut().find(|s| s.id == id) else {
            return false;
        };
        saved.style = from.style().cloned().unwrap_or_default();
        saved.effects = from.effects.clone();
        saved.blend = from.blend;
        saved.opacity = from.opacity;
        let saved = saved.clone();
        let linked = |n: &Node| n.style_id == Some(id);
        let give = |n: &mut Node| saved.give_to(n);
        for layers in self.every_layers_mut() {
            each(layers, &linked, &give);
        }
        true
    }

    /// Removes a saved style. Objects keep their look.
    pub fn delete_style(&mut self, id: u32) -> bool {
        let before = self.styles.len();
        self.styles.retain(|s| s.id != id);
        self.styles.len() != before
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Geometry, Paint};
    use kurbo::Rect;

    fn square(d: &mut Document, side: f64) -> Node {
        let geometry = Geometry::Rect {
            width: side,
            height: side,
            radius: 0.0,
        };
        let style = Style {
            fill: Some(Paint::solid(Color::BLACK)),
            stroke: None,
        };
        d.new_node("s", Content::shape(geometry, style))
    }

    #[test]
    fn instances_follow_their_symbol_and_cannot_loop() {
        let mut d = Document::new(100.0, 100.0);
        let shape = square(&mut d, 10.0);
        let shape_id = shape.id;
        let symbol = d.add_symbol("Dot", 10.0, 10.0, vec![Arc::new(shape)]);
        let instance = d.instance(symbol).unwrap();
        let id = instance.id;
        let layer = d.layers[0].id;
        d.insert(Some(layer), None, Arc::new(instance));
        assert_eq!(d.world_bounds(id), Some(Rect::new(0.0, 0.0, 10.0, 10.0)));
        // Edit the symbol on its own page.
        assert!(d.go_to_page(1));
        assert!(d.would_loop(symbol));
        d.update(shape_id, |n| n.transform = Affine::translate((5.0, 0.0)));
        d.go_to_page(0);
        d.relink();
        assert_eq!(d.world_bounds(id), Some(Rect::new(5.0, 0.0, 15.0, 10.0)));
    }

    #[test]
    fn redefining_a_style_updates_what_uses_it() {
        let mut d = Document::new(100.0, 100.0);
        let (mut a, b) = (square(&mut d, 1.0), square(&mut d, 2.0));
        let style = d.save_style("Card", &a);
        let (a_id, b_id) = (a.id, b.id);
        a.style_id = None;
        let layer = d.layers[0].id;
        d.insert(Some(layer), None, Arc::new(a));
        d.insert(Some(layer), None, Arc::new(b));
        assert!(d.apply_style(style, a_id));
        let mut faded = d.node(b_id).unwrap().clone();
        faded.opacity = 0.5;
        assert!(d.redefine_style(style, &faded));
        assert_eq!(d.node(a_id).unwrap().opacity, 0.5);
        assert_eq!(d.node(b_id).unwrap().opacity, 1.0, "not linked");
    }
}
