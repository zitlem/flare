//! Turning lines and text into other kinds of object.

use super::*;
use flare_model::kurbo::Shape as _;

impl Session {
    pub(super) fn attach_text(&mut self) {
        self.edit("Text on path", |s| {
            let is_text = |id: &NodeId| {
                matches!(
                    s.document.node(*id).map(|n| &n.content),
                    Some(Content::Text { .. })
                )
            };
            let (texts, others): (Vec<NodeId>, Vec<NodeId>) =
                s.selection.iter().partition(|id| is_text(id));
            let ([text], [shape]) = (&texts[..], &others[..]) else {
                return false;
            };
            let (text, shape) = (*text, *shape);
            let to_text = s.document.world_transform(text);
            if to_text.determinant().abs() < 1e-12 {
                return false;
            }
            let Some(outline) = s.document.node(shape).and_then(Node::outline) else {
                return false;
            };
            let mut path = flare_model::Path::from_bez(&outline);
            let into = to_text.inverse() * s.document.world_transform(shape);
            path.map(|p| into * p);
            s.document.remove(shape);
            s.selection = vec![text];
            s.document.update(text, |n| {
                if let Content::Text { text, .. } = &mut n.content {
                    text.along = Some(path);
                }
            })
        });
    }

    pub(super) fn detach_text(&mut self) {
        self.edit("Detach from path", |s| {
            let [id] = s.selection[..] else {
                return false;
            };
            let Some(node) = s.document.node(id) else {
                return false;
            };
            let Content::Text { text, .. } = &node.content else {
                return false;
            };
            let Some(path) = text.along.clone() else {
                return false;
            };
            let (transform, stroke) = (node.transform, s.settings.line.clone());
            let content = Content::shape(
                Geometry::Path { path },
                Style {
                    fill: None,
                    stroke: Some(stroke),
                },
            );
            let mut shape = s.document.new_node("Path", content);
            shape.transform = transform;
            let parent = s.document.parent_of(id);
            s.document.update(id, |n| {
                if let Content::Text { text, .. } = &mut n.content {
                    text.along = None;
                }
            });
            s.selection = vec![id, shape.id];
            s.document.insert(parent, None, Arc::new(shape))
        });
    }

    pub(super) fn has_area(&self, id: NodeId) -> bool {
        self.document
            .node(id)
            .is_some_and(|node| match &node.content {
                Content::Shape { .. } | Content::Boolean { .. } => true,
                Content::Group { children, .. } => children.iter().any(|c| self.has_area(c.id)),
                _ => false,
            })
    }

    /// Makes every shape white with a black outline, on a white page. Lines drawn thick, such
    /// as an arm, become outlined shapes; small dark details such as eyes stay filled.
    /// Pictures and symbols are left as they are.
    pub(super) fn coloring_page(&mut self, width: f64) {
        let width = width.clamp(0.5, 50.0);
        self.edit("Colouring page", |s| {
            let small = s.document.width * s.document.height * 0.0006;
            let mut layers = std::mem::take(&mut s.document.layers);
            layers
                .iter_mut()
                .for_each(|layer| uncolor(layer, width, small));
            s.document.layers = layers;
            s.document.background = Color::WHITE;
            s.selection.clear();
            true
        });
    }

    /// Replaces each selected line with a filled shape that looks the same.
    pub(super) fn outline_stroke(&mut self) {
        self.edit("Outline stroke", |s| {
            let mut changed = false;
            for id in std::mem::take(&mut s.selection) {
                s.selection.push(id);
                let Some(node) = s.document.node(id).cloned() else {
                    continue;
                };
                let (Some(style), Some(outline)) = (node.style(), node.outline()) else {
                    continue;
                };
                let Some(stroke) = style.stroke.clone().filter(|s| s.width > 0.0) else {
                    continue;
                };
                let mut line = flare_render::line_path(&outline, &stroke);
                line.extend(
                    flare_render::arrowheads(&outline, &stroke)
                        .elements()
                        .iter()
                        .copied(),
                );
                let geometry = Geometry::Path {
                    path: flare_model::Path::from_bez(&line),
                };
                let painted = Style {
                    fill: Some(stroke.paint.clone()),
                    stroke: None,
                };
                let mut shape = s
                    .document
                    .new_node("Outline", Content::shape(geometry, painted));
                shape.transform = node.transform;
                let parent = s.document.parent_of(id);
                let index = s
                    .document
                    .children(parent)
                    .iter()
                    .position(|n| n.id == id)
                    .unwrap_or(0);
                if style.fill.is_some() {
                    // Keep the filled shape, without its line, under the new outline.
                    s.document.update(id, |n| {
                        if let Some(style) = n.style_mut() {
                            style.stroke = None;
                        }
                    });
                    s.selection.push(shape.id);
                    s.document.insert(parent, Some(index + 1), Arc::new(shape));
                } else {
                    shape.opacity = node.opacity;
                    shape.blend = node.blend;
                    shape.effects = node.effects.clone();
                    s.selection.pop();
                    s.selection.push(shape.id);
                    s.document.remove(id);
                    s.document.insert(parent, Some(index), Arc::new(shape));
                }
                changed = true;
            }
            changed
        });
    }

    /// Turns selected shapes, combined shapes and text into plain editable paths.
    pub fn convert_to_paths(&mut self, text: &mut dyn flare_render::Outlines) {
        self.edit("Convert to path", |s| {
            let mut changed = false;
            for id in with_descendants(&s.document, &s.selection) {
                let Some(node) = s.document.node(id) else {
                    continue;
                };
                // Text in several colors becomes a group with a path for each.
                if let Content::Text { text: spec, style } = &node.content {
                    let (colors, style) = (text.colored(spec), style.clone());
                    if colors.len() > 1 {
                        let parts = colors
                            .into_iter()
                            .filter(|(_, o)| !o.elements().is_empty())
                            .map(|(color, outline)| {
                                let mut style = style.clone();
                                if let Some(color) = color {
                                    style.fill = Some(flare_model::Paint::solid(color));
                                }
                                let path = flare_model::Path::from_bez(&outline);
                                let content = Content::shape(Geometry::Path { path }, style);
                                std::sync::Arc::new(s.document.new_node("Letters", content))
                            })
                            .collect();
                        changed |= s.document.update(id, |n| {
                            n.content = Content::Group {
                                children: parts,
                                layer: false,
                            }
                        });
                        continue;
                    }
                }
                let Some(node) = s.document.node(id) else {
                    continue;
                };
                let found = match &node.content {
                    Content::Shape {
                        geometry: Geometry::Path { .. },
                        ..
                    } => None,
                    Content::Shape { style, .. } | Content::Boolean { style, .. } => {
                        node.outline().map(|o| (o, style.clone()))
                    }
                    Content::Text { text: spec, style } => {
                        Some((text.outline(spec), style.clone()))
                            .filter(|(o, _)| !o.elements().is_empty())
                    }
                    _ => None,
                };
                if let Some((outline, style)) = found {
                    let geometry = Geometry::Path {
                        path: flare_model::Path::from_bez(&outline),
                    };
                    changed |= s
                        .document
                        .update(id, |n| n.content = Content::shape(geometry, style));
                }
            }
            changed
        });
    }
}

/// The narrowest line treated as a shape to be coloured in.
const THICK: f64 = 12.0;

fn uncolor(node: &mut Arc<Node>, width: f64, small: f64) {
    let node = Arc::make_mut(node);
    node.opacity = 1.0;
    node.blend = Default::default();
    node.effects.clear();
    let outline = node.outline();
    let black = Paint::solid(Color::BLACK);
    let white = Paint::solid(Color::WHITE);
    let edge = || Some(Stroke::new(black.clone(), width));
    match &mut node.content {
        Content::Group { children, .. } => {
            children.iter_mut().for_each(|c| uncolor(c, width, small));
        }
        Content::Shape { geometry, style } => {
            let line = style.stroke.clone().filter(|s| s.width > 0.0);
            match (&style.fill, line) {
                (Some(fill), _) => {
                    let area = outline.map_or(0.0, |o| o.bounding_box().area());
                    let dark = matches!(fill, Paint::Solid { color }
                        if color.0[..3].iter().map(|&c| u32::from(c)).sum::<u32>() < 270);
                    *style = if dark && area < small {
                        Style {
                            fill: Some(black),
                            stroke: None,
                        }
                    } else {
                        Style {
                            fill: Some(white),
                            stroke: edge(),
                        }
                    };
                }
                (None, Some(stroke)) if stroke.width >= THICK => {
                    let path = flare_render::line_path(&geometry.outline(), &stroke);
                    *geometry = Geometry::Path {
                        path: flare_model::Path::from_bez(&path),
                    };
                    *style = Style {
                        fill: Some(white),
                        stroke: edge(),
                    };
                }
                (None, Some(mut stroke)) => {
                    stroke.paint = black;
                    stroke.width = stroke.width.min(width);
                    style.stroke = Some(stroke);
                }
                (None, None) => {}
            }
        }
        Content::Boolean { style, .. } => {
            *style = Style {
                fill: Some(white),
                stroke: edge(),
            };
        }
        // Large lettering can be coloured in; small would not be readable.
        Content::Text { text, style } => {
            text.runs.iter_mut().for_each(|run| run.style.color = None);
            *style = if text.size >= 60.0 {
                Style {
                    fill: Some(white),
                    stroke: edge(),
                }
            } else {
                Style {
                    fill: Some(black),
                    stroke: None,
                }
            };
        }
        _ => {}
    }
}
