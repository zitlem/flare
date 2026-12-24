//! Letting go, giving up and double clicks.

use super::*;

impl Session {
    /// The pointer was released.
    pub fn pointer_up(&mut self, p: Point, mods: Modifiers, zoom: f64) {
        self.pointer_move(p, mods, zoom);
        let Some(drag) = self.drag.take() else {
            return;
        };
        self.snapped.clear();
        let label = match drag.kind {
            Kind::Marquee { .. } => return,
            Kind::Knife => {
                self.knife(drag.start, p);
                return;
            }
            Kind::Slice => {
                if drag.moved {
                    let (a, b) = (drag.start, p);
                    self.run(crate::Command::AddSlice {
                        x0: a.x,
                        y0: a.y,
                        x1: b.x,
                        y1: b.y,
                    });
                }
                return;
            }
            Kind::PixelBox { id } => {
                let r = Rect::from_points(drag.start, p);
                let corners = area_outline(r, self.tool == Tool::OvalMarquee);
                if drag.moved {
                    self.select_area(id, &corners, mods.shift);
                } else {
                    self.pixels = None;
                }
                return;
            }
            Kind::Lasso { id, points } => {
                if points.len() > 2 {
                    self.select_area(id, &points, mods.shift);
                } else {
                    self.pixels = None;
                }
                return;
            }
            Kind::Reshape { .. } => "Reshape",
            Kind::Distort { .. } => "Distort",
            Kind::Paint => {
                self.stroke = None;
                self.end_erasing();
                "Paint"
            }
            Kind::Move if drag.moved => "Move",
            Kind::Move => {
                if self.document.layers == drag.before.layers {
                    return;
                }
                "Change path"
            }
            Kind::Resize(_) | Kind::ResizeOne { .. } => "Resize",
            Kind::Rotate => "Rotate",
            Kind::Radius { .. } => "Corner radius",
            Kind::AutoHandle { .. } => "Shape handle",
            Kind::Crop { .. } => "Crop",
            Kind::Anchor { .. } => "Move point",
            Kind::Handle { .. } => "Curve handle",
            Kind::GradientEnd { .. } => "Gradient",
            Kind::PenHandle { .. } => "Add point",
            Kind::Guide { index } => {
                // Dragged off the canvas, a guide is removed.
                if let Some(g) = self.document.guides.get(index) {
                    let limit = if g.vertical {
                        self.document.width
                    } else {
                        self.document.height
                    };
                    if g.position < 0.0 || g.position > limit {
                        self.document.guides.remove(index);
                    }
                }
                "Guide"
            }
            Kind::Create { id } => {
                let text = matches!(
                    self.document.node(id).map(|n| &n.content),
                    Some(Content::Text { .. })
                );
                if text {
                    // The words are typed next; the step is recorded when they arrive.
                    if !drag.moved {
                        self.document.update(id, |n| {
                            if let Content::Text { text, .. } = &mut n.content {
                                text.width = None;
                            }
                        });
                    }
                    self.edit_text = Some(id);
                    return;
                } else if !drag.moved {
                    // A click without a drag draws nothing.
                    self.document = drag.before;
                    self.selection = drag.selection;
                    return;
                }
                "Draw"
            }
            Kind::Freehand { id, ref points } => {
                if points.len() < 2 {
                    self.document = drag.before;
                    self.selection = drag.selection;
                    return;
                }
                self.set_path(id, paths::fit(points, 1.5 / zoom));
                "Draw"
            }
        };
        if self.document.layers != drag.before.layers || self.document.guides != drag.before.guides
        {
            let label = match self.tool {
                Tool::Eraser => "Erase",
                Tool::Clone if self.settings.heal => "Heal",
                Tool::Clone => "Clone",
                Tool::Retouch => "Retouch",
                _ => label,
            };
            let mark = self.mark();
            self.commit(label, drag.before, drag.selection);
            self.keep_distortion();
            if matches!(drag.kind, Kind::Move) {
                self.drop_into_slots(p);
                self.join_steps(label, mark);
            }
        }
    }

    /// Abandons a drag, restoring the document.
    pub fn cancel(&mut self) {
        if let Some(drag) = self.drag.take() {
            self.document = drag.before;
            self.selection = drag.selection;
        }
        self.snapped.clear();
        self.stroke = None;
        self.end_erasing();
    }

    /// A double click: enter a group, edit text or points, or finish a path.
    pub fn double_click(&mut self, p: Point, zoom: f64) {
        match self.tool {
            Tool::PolygonLasso => self.close_polygon(false),
            Tool::Pen => {
                self.finish_pen();
            }
            Tool::Points => {
                if let Some((id, path, to_world)) = self.path_target() {
                    let found = path.subpaths.iter().enumerate().find_map(|(s, sub)| {
                        let at = sub
                            .anchors
                            .iter()
                            .position(|a| (to_world * a.point).distance(p) * zoom <= GRAB);
                        at.map(|i| (s, i))
                    });
                    if let Some((s, i)) = found {
                        self.edit("Convert point", |session| {
                            let mut path = path;
                            paths::toggle_smooth(&mut path, s, i);
                            session.set_path(id, path);
                            true
                        });
                    }
                }
            }
            _ => {
                let Some(id) = self.hit(p, GRAB / zoom / 2.0) else {
                    self.leave_group();
                    return;
                };
                match self.document.node(id).map(|n| &n.content) {
                    Some(Content::Instance { symbol, .. }) => {
                        // Open the symbol's page to edit every instance at once.
                        let symbol = *symbol;
                        self.open_symbol(symbol);
                    }
                    Some(Content::Group { .. } | Content::Boolean { .. }) => {
                        self.scope = Some(id);
                        self.selection = self.hit(p, GRAB / zoom / 2.0).into_iter().collect();
                    }
                    Some(Content::Text { .. }) => {
                        self.selection = vec![id];
                        self.edit_text = Some(id);
                    }
                    Some(Content::Shape { .. }) => {
                        self.set_tool(Tool::Points);
                        self.selection = vec![id];
                    }
                    _ => {}
                }
            }
        }
    }

    pub(super) fn open_symbol(&mut self, symbol: u32) {
        let pages = self.document.page_count();
        let now = self.document.page_index();
        for index in (0..pages).filter(|&i| i != now) {
            if self.document.go_to_page(index) {
                if self.document.symbol == Some(symbol) {
                    self.leave_page();
                    return;
                }
                self.document.go_to_page(now);
            }
        }
    }

    /// Steps out of the group being edited.
    pub(crate) fn leave_group(&mut self) {
        if let Some(group) = self.scope {
            self.scope = self
                .document
                .parent_of(group)
                .filter(|&p| self.document.parent_of(p).is_some());
            self.selection = vec![group];
        }
    }
}
