//! Recoloring what is selected.

use super::*;
use flare_model::kurbo::Shape as _;
use flare_model::{Original, families, same_family, shade};

/// A shape inside the selection: where it is, and its paint colors.
struct Part {
    id: NodeId,
    area: Rect,
    colors: Vec<Color>,
}

fn paint_colors(paint: &Paint, into: &mut Vec<Color>) {
    match paint {
        Paint::Solid { color } => into.push(*color),
        Paint::Linear { stops, .. } | Paint::Radial { stops, .. } | Paint::Shaped { stops, .. } => {
            into.extend(stops.iter().map(|s| s.color))
        }
        Paint::Pattern { .. } => {}
    }
}

fn change(paint: &mut Paint, each: &mut impl FnMut(&mut Color)) {
    match paint {
        Paint::Solid { color } => each(color),
        Paint::Linear { stops, .. } | Paint::Radial { stops, .. } | Paint::Shaped { stops, .. } => {
            stops.iter_mut().for_each(|s| each(&mut s.color))
        }
        Paint::Pattern { .. } => {}
    }
}

/// Remembers how a node looked, the first time it is changed.
fn remember(node: &mut Node) {
    if node.original.is_none()
        && let Some(style) = node.style()
    {
        node.original = Some(Box::new(Original {
            style: style.clone(),
            visible: node.visible,
            opacity: node.opacity,
        }));
    }
}

impl Session {
    fn parts(&self) -> Vec<Part> {
        with_descendants(&self.document, &self.selection)
            .into_iter()
            .filter_map(|id| {
                let node = self.document.node(id)?;
                let style = node.style()?;
                if !node.visible {
                    return None;
                }
                let mut colors = Vec::new();
                style.fill.iter().for_each(|p| paint_colors(p, &mut colors));
                if let Some(stroke) = &style.stroke {
                    paint_colors(&stroke.paint, &mut colors);
                }
                let area = self.document.world_bounds(id)?;
                (!colors.is_empty()).then_some(Part { id, area, colors })
            })
            .collect()
    }

    fn weighted(parts: &[Part]) -> Vec<(Color, f64)> {
        parts
            .iter()
            .flat_map(|part| {
                let weight = (part.area.area() + 1.0) / part.colors.len() as f64;
                part.colors.iter().map(move |&c| (c, weight))
            })
            .collect()
    }

    /// The parent colors of what is selected, the most used first.
    pub fn colors(&self) -> Vec<Color> {
        families(&Self::weighted(&self.parts()))
    }

    /// Changes the shades of `parent` in the shapes `ids` to the same shades of `to`.
    fn repaint(&mut self, ids: &[NodeId], parent: Color, parents: &[Color], to: Color) -> bool {
        let mut changed = false;
        for &id in ids {
            self.document.update(id, |node| {
                remember(node);
                let Some(style) = node.style_mut() else {
                    return;
                };
                let mut each = |color: &mut Color| {
                    // A shade belongs to the first parent it matches, as when they were found.
                    if parents.iter().find(|p| same_family(**p, *color)) == Some(&parent) {
                        let new = shade(*color, parent, to);
                        changed |= new != *color;
                        *color = new;
                    }
                };
                if let Some(fill) = &mut style.fill {
                    change(fill, &mut each);
                }
                if let Some(stroke) = &mut style.stroke {
                    change(&mut stroke.paint, &mut each);
                }
            });
        }
        changed
    }

    pub(super) fn recolor(&mut self, parent: Color, to: Color) {
        self.edit("Recolor", |s| {
            let parts = s.parts();
            let parents = families(&Self::weighted(&parts));
            let ids: Vec<NodeId> = parts.iter().map(|p| p.id).collect();
            s.repaint(&ids, parent, &parents, to)
        });
    }

    /// Colors the one item at a point: the shape on top there, and the shapes of its color
    /// that touch it.
    pub(super) fn recolor_at(&mut self, at: Point, to: Color) {
        self.edit("Color item", |s| {
            let parts = s.parts();
            let parents = families(&Self::weighted(&parts));
            let Some(first) = parts.iter().rposition(|part| {
                let inside = s
                    .document
                    .node(part.id)
                    .and_then(Node::outline)
                    .map(|o| (s.document.world_transform(part.id) * o).contains(at));
                inside.unwrap_or_else(|| part.area.contains(at))
            }) else {
                return false;
            };
            let parent_of = |c: Color| parents.iter().copied().find(|p| same_family(*p, c));
            let Some(parent) = parent_of(parts[first].colors[0]) else {
                return false;
            };
            let mut item = vec![first];
            // White paper is colored one shape at a time, or a whole page would turn.
            if parts[first].colors[0] != Color::WHITE {
                let alike: Vec<usize> = (0..parts.len())
                    .filter(|&i| {
                        parts[i]
                            .colors
                            .iter()
                            .any(|&c| parent_of(c) == Some(parent))
                    })
                    .collect();
                let mut next = 0;
                while next < item.len() {
                    let area = parts[item[next]].area;
                    for &i in &alike {
                        let other = parts[i].area;
                        let touches = area.x0 <= other.x1
                            && other.x0 <= area.x1
                            && area.y0 <= other.y1
                            && other.y0 <= area.y1;
                        if touches && !item.contains(&i) {
                            item.push(i);
                        }
                    }
                    next += 1;
                }
            }
            let ids: Vec<NodeId> = item.iter().map(|&i| parts[i].id).collect();
            s.repaint(&ids, parent, &parents, to)
        });
    }

    /// Black outlines on white, for coloring in. Shading and fine texture are hidden, not
    /// removed, so that resetting brings everything back.
    pub(super) fn remove_colors(&mut self) {
        self.edit("Remove colors", |s| {
            let Some(area) = s.selection_bounds() else {
                return false;
            };
            let small = area.area() * 0.001;
            let width = (area.width().hypot(area.height()) * 0.004).max(1.0);
            let parts = s.parts();
            for part in &parts {
                s.document.update(part.id, |node| {
                    remember(node);
                    let solid = part.colors.iter().all(|c| c.0[3] >= 200);
                    let dark = part
                        .colors
                        .iter()
                        .all(|c| c.0[..3].iter().map(|&v| u32::from(v)).sum::<u32>() < 240);
                    let tiny = part.area.area() < small;
                    let soft = node.opacity < 0.85 || !solid;
                    let Some(style) = node.style() else {
                        return;
                    };
                    let hair = style.fill.is_none()
                        && style.stroke.as_ref().is_some_and(|l| l.width < width);
                    if soft || (tiny && !dark) || hair && !dark {
                        node.visible = false;
                        return;
                    }
                    node.opacity = 1.0;
                    let Some(style) = node.style_mut() else {
                        return;
                    };
                    let black = Paint::solid(Color::BLACK);
                    let filled = style.fill.is_some();
                    *style = if filled && dark && tiny {
                        Style {
                            fill: Some(black),
                            stroke: None,
                        }
                    } else if filled {
                        Style {
                            fill: Some(Paint::solid(Color::WHITE)),
                            stroke: Some(Stroke::new(black, width)),
                        }
                    } else {
                        Style {
                            fill: None,
                            stroke: Some(Stroke::new(black, width)),
                        }
                    };
                });
            }
            !parts.is_empty()
        });
    }

    /// Puts back the colors the selection had before any of the above.
    pub(super) fn reset_colors(&mut self) {
        self.edit("Reset colors", |s| {
            let mut changed = false;
            for id in with_descendants(&s.document, &s.selection) {
                s.document.update(id, |node| {
                    let Some(original) = node.original.take() else {
                        return;
                    };
                    node.visible = original.visible;
                    node.opacity = original.opacity;
                    if let Some(style) = node.style_mut() {
                        *style = original.style;
                    }
                    changed = true;
                });
            }
            changed
        });
    }
}
