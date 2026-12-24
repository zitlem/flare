//! What is drawn over the document: outlines, handles and distances.

use super::*;

impl Session {
    /// The box or lasso being dragged out to select pixels, closed up.
    pub(crate) fn dragged_area(&self) -> Option<Vec<Point>> {
        match &self.drag {
            Some(Drag {
                kind: Kind::PixelBox { .. },
                start,
                now,
                ..
            }) => {
                let r = Rect::from_points(*start, *now);
                let mut outline = area_outline(r, self.tool == Tool::OvalMarquee);
                outline.extend(outline.first().copied());
                Some(outline)
            }
            Some(Drag {
                kind: Kind::Lasso { points, .. },
                ..
            }) => Some(points.clone()),
            _ if !self.polygon.is_empty() => Some(self.polygon.clone()),
            _ => None,
        }
    }

    /// Outlines and handles to draw over the document.
    pub fn marks(&self, zoom: f64) -> Vec<Mark> {
        let mut marks = Vec::new();
        for guide in &self.document.guides {
            marks.push(Mark::Guide {
                vertical: guide.vertical,
                position: guide.position,
            });
        }
        for &(vertical, position) in &self.snapped {
            marks.push(Mark::Guide { vertical, position });
        }
        if let Some(b) = self.scope.and_then(|g| self.document.world_bounds(g)) {
            marks.push(Mark::Marquee(b));
        }
        if self.tool == Tool::Slice {
            marks.extend(self.document.slices.iter().map(|s| Mark::Marquee(s.area)));
            if let Some(Drag {
                kind: Kind::Slice,
                start,
                now,
                ..
            }) = &self.drag
            {
                marks.push(Mark::Marquee(Rect::from_points(*start, *now)));
            }
        }
        // A cross where cloning copies from.
        if self.tool == Tool::Clone
            && let Some((source, by)) = self.clone_from
        {
            let at = match (&self.drag, by) {
                (Some(drag), Some(by)) => drag.now + by,
                _ => source,
            };
            let arm = 7.0 / zoom;
            for way in [Vec2::new(arm, 0.0), Vec2::new(0.0, arm)] {
                marks.push(Mark::Line(at - way, at + way));
            }
        }
        if let (Tool::Reshape, Some(drag)) = (self.tool, &self.drag) {
            let area = Circle::new(drag.now, self.settings.reshape_size / 2.0);
            marks.push(Mark::Outline(area.to_path(0.1)));
        }
        if let Some(Drag {
            kind: Kind::Knife,
            start,
            now,
            ..
        }) = &self.drag
        {
            marks.push(Mark::Line(*start, *now));
        }
        for m in self.measures() {
            marks.push(Mark::Line(m.from.into(), m.to.into()));
        }
        if let Some(Drag {
            kind: Kind::Marquee { .. },
            start,
            now,
            ..
        }) = &self.drag
        {
            marks.push(Mark::Marquee(Rect::from_points(*start, *now)));
        }
        for &id in &self.selection {
            if let Some(outline) = self.document.node(id).and_then(Node::outline) {
                marks.push(Mark::Outline(self.document.world_transform(id) * outline));
            }
        }
        // With several selected, each has its own box, with corners to resize it alone.
        if !matches!(
            self.tool,
            Tool::Points | Tool::Pen | Tool::Distort | Tool::Gradient
        ) {
            for (_, frame) in self.item_frames() {
                marks.push(Mark::Outline(frame.outline()));
                if self.tool == Tool::Select && self.item_has_handles(&frame, zoom) {
                    marks.extend(CORNERS.iter().map(|&c| Mark::Handle {
                        at: frame.at(c),
                        active: true,
                    }));
                }
            }
        }
        // Empty placeholders are shown on screen only, with a plus in the middle.
        fn empty(nodes: &[Arc<Node>], to_world: Affine, zoom: f64, marks: &mut Vec<Mark>) {
            for node in nodes.iter().filter(|n| n.visible) {
                let to = to_world * node.transform;
                match node.holder {
                    Some(holder) if node.children().is_empty() => {
                        if let Some(outline) = holder.outline() {
                            let middle = to * holder.area().center();
                            let arm = 8.0 / zoom;
                            marks.push(Mark::Outline(to * outline));
                            for by in [Vec2::new(arm, 0.0), Vec2::new(0.0, arm)] {
                                marks.push(Mark::Line(middle - by, middle + by));
                            }
                        }
                    }
                    Some(flare_model::Holder::Slot { .. }) => {}
                    _ => empty(node.children(), to, zoom, marks),
                }
            }
        }
        if let Some(Drag {
            kind: Kind::Move,
            moved: true,
            now,
            ..
        }) = &self.drag
            && let Some((_, area)) = self.drop_slot(*now)
        {
            marks.push(Mark::Marquee(area.inflate(3.0 / zoom, 3.0 / zoom)));
        }
        for layer in self.document.layers.iter().filter(|l| l.visible) {
            empty(layer.children(), layer.transform, zoom, &mut marks);
        }
        match self.tool {
            Tool::Points | Tool::Pen => {
                if let Some((_, path, to_world)) = self.path_target() {
                    for (s, sub) in path.subpaths.iter().enumerate() {
                        for (i, a) in sub.anchors.iter().enumerate() {
                            let active = self.anchor == Some((s, i));
                            let shown =
                                active || (self.pen.is_some() && i + 1 == sub.anchors.len());
                            if shown {
                                for handle in [a.handle_in, a.handle_out] {
                                    if handle != a.point {
                                        marks.push(Mark::Line(
                                            to_world * a.point,
                                            to_world * handle,
                                        ));
                                        marks.push(Mark::Knob {
                                            at: to_world * handle,
                                        });
                                    }
                                }
                            }
                            marks.push(Mark::Handle {
                                at: to_world * a.point,
                                active,
                            });
                        }
                    }
                }
            }
            Tool::Gradient => {
                if let Some((_, _, from, to)) = self.gradient_ends() {
                    marks.push(Mark::Line(from, to));
                    marks.push(Mark::Knob { at: from });
                    marks.push(Mark::Knob { at: to });
                    if let Some(side) = self.gradient_cross() {
                        marks.push(Mark::Line(from, side));
                        marks.push(Mark::Knob { at: side });
                    }
                }
            }
            Tool::Distort => {
                if let Some(d) = self.distortion() {
                    for (i, &corner) in d.corners.iter().enumerate() {
                        marks.push(Mark::Line(corner, d.corners[(i + 1) % 4]));
                        marks.push(Mark::Handle {
                            at: corner,
                            active: false,
                        });
                    }
                }
            }
            _ => {
                if let Some(frame) = self.frame() {
                    // The box around several is dashed, apart from the items' own.
                    if self.selection.len() > 1 {
                        marks.push(Mark::Marquee(frame.rect));
                    } else {
                        marks.push(Mark::Outline(frame.outline()));
                    }
                    for corner in CORNERS {
                        marks.push(Mark::Handle {
                            at: frame.at(corner),
                            active: self.tool == Tool::Crop,
                        });
                    }
                    if self.tool == Tool::Select {
                        let rotator = frame.rotator(zoom);
                        marks.push(Mark::Line(frame.at((0.5, 0.0)), rotator));
                        marks.push(Mark::Knob { at: rotator });
                        if let Some((_, handles)) = self.auto_handles() {
                            marks.extend(handles.into_iter().map(|at| Mark::Knob { at }));
                        }
                        if let Some((_, knob)) = self.radius_knob() {
                            marks.push(Mark::Knob { at: knob });
                        }
                    }
                }
            }
        }
        marks
    }

    /// While something is moved or resized: the gaps to the nearest object, or to the canvas
    /// edge, on each side.
    pub(crate) fn measures(&self) -> Vec<crate::Measure> {
        let moving = matches!(
            &self.drag,
            Some(Drag {
                kind: Kind::Move | Kind::Resize(_),
                moved: true,
                ..
            })
        );
        let Some(a) = moving.then(|| self.selection_bounds()).flatten() else {
            return Vec::new();
        };
        let others: Vec<Rect> = self
            .document
            .layers
            .iter()
            .filter(|l| l.visible)
            .flat_map(|l| l.children().iter().map(move |n| (n, l.transform)))
            .filter(|(n, _)| n.visible && !self.selection.contains(&n.id))
            .filter_map(|(n, t)| n.bounds(t))
            .collect();
        let canvas = self.document.canvas();
        let (cx, cy) = (a.center().x, a.center().y);
        // Objects count on a side when they overlap the selection across it.
        let beside = |o: &&Rect| o.y0 < a.y1 && o.y1 > a.y0;
        let above = |o: &&Rect| o.x0 < a.x1 && o.x1 > a.x0;
        let left = others
            .iter()
            .filter(beside)
            .map(|o| o.x1)
            .filter(|&x| x <= a.x0)
            .fold(canvas.x0, f64::max);
        let right = others
            .iter()
            .filter(beside)
            .map(|o| o.x0)
            .filter(|&x| x >= a.x1)
            .fold(canvas.x1, f64::min);
        let top = others
            .iter()
            .filter(above)
            .map(|o| o.y1)
            .filter(|&y| y <= a.y0)
            .fold(canvas.y0, f64::max);
        let bottom = others
            .iter()
            .filter(above)
            .map(|o| o.y0)
            .filter(|&y| y >= a.y1)
            .fold(canvas.y1, f64::min);
        [
            ((left, cy), (a.x0, cy)),
            ((a.x1, cy), (right, cy)),
            ((cx, top), (cx, a.y0)),
            ((cx, a.y1), (cx, bottom)),
        ]
        .into_iter()
        .filter_map(|(from, to)| {
            let value = (to.0 - from.0) + (to.1 - from.1);
            (value > 0.5).then_some(crate::Measure { from, to, value })
        })
        .collect()
    }
}
