//! What moving the pointer does.

use super::*;

/// Visible, unlocked nodes whose boxes meet an area.
pub(super) fn touched(nodes: &[Arc<Node>], area: Rect, parent: Affine) -> Vec<NodeId> {
    nodes
        .iter()
        .filter(|n| n.visible && !n.locked)
        .filter(|n| n.bounds(parent).is_some_and(|b| b.overlaps(area)))
        .map(|n| n.id)
        .collect()
}

impl Session {
    /// The pointer moved while pressed.
    pub fn pointer_move(&mut self, p: Point, mods: Modifiers, zoom: f64) {
        let Some(mut drag) = self.drag.take() else {
            return;
        };
        if !drag.moved && drag.start.distance(p) * zoom < SLOP {
            self.drag = Some(drag);
            return;
        }
        drag.moved = true;
        drag.now = p;
        self.apply_drag(&mut drag, p, mods, zoom);
        self.drag = Some(drag);
    }

    pub(super) fn apply_drag(&mut self, drag: &mut Drag, p: Point, mods: Modifiers, zoom: f64) {
        let start = drag.start;
        match &mut drag.kind {
            Kind::Move => {
                self.document = drag.before.clone();
                // Alt-drag copies were made after `before` was stored.
                if self
                    .selection
                    .iter()
                    .any(|&id| self.document.node(id).is_none())
                {
                    self.selection = drag.selection.clone();
                    self.duplicate_selection(Vec2::ZERO);
                } else if mods.alt {
                    // Pressed after the drag began: what moves from here on is a copy.
                    self.duplicate_selection(Vec2::ZERO);
                }
                let mut by = p - start;
                if mods.shift {
                    if by.x.abs() > by.y.abs() {
                        by.y = 0.0;
                    } else {
                        by.x = 0.0;
                    }
                }
                if let Some(bounds) = self.selection_bounds() {
                    let targets = Targets::collect(&self.document, &self.selection);
                    by += self.snap_move(&targets, bounds + by, zoom);
                }
                translate(&mut self.document, &self.selection.clone(), by);
            }
            Kind::ResizeOne { id, corner } => {
                let (id, corner) = (*id, *corner);
                let all = std::mem::replace(&mut self.selection, vec![id]);
                self.resize_by(corner, p, mods, zoom);
                self.selection = all;
            }
            Kind::Resize(corner) => {
                let corner = *corner;
                self.document = drag.before.clone();
                self.resize_by(corner, p, mods, zoom);
            }
            Kind::Rotate => {
                self.document = drag.before.clone();
                let Some(bounds) = self.frame().map(|f| f.at((0.5, 0.5))) else {
                    return;
                };
                let angle = |q: Point| (q - bounds).atan2();
                let mut by = angle(p) - angle(start);
                if mods.shift {
                    let step = std::f64::consts::PI / 12.0;
                    by = (by / step).round() * step;
                }
                for id in self.selection.clone() {
                    apply_world(&mut self.document, id, Affine::rotate_about(by, bounds));
                }
            }
            Kind::Marquee { keep } => {
                let area = Rect::from_points(start, p);
                let inside: Vec<NodeId> = match self.scope {
                    Some(group) => {
                        let to_world = self.document.world_transform(group);
                        touched(self.document.children(Some(group)), area, to_world)
                    }
                    None => self
                        .document
                        .layers
                        .iter()
                        .filter(|l| l.visible && !l.locked)
                        .flat_map(|l| touched(l.children(), area, l.transform))
                        .collect(),
                };
                self.selection = keep.clone();
                self.selection
                    .extend(inside.into_iter().filter(|id| !keep.contains(id)));
            }
            Kind::Create { id } => {
                let id = *id;
                self.shape_to(id, start, p, mods, zoom);
            }
            Kind::Freehand { id, points } => {
                if points.last().is_none_or(|l| l.distance(p) * zoom >= 1.5) {
                    points.push(p);
                }
                let mut bez = BezPath::new();
                bez.move_to(points[0]);
                points[1..].iter().for_each(|&q| bez.line_to(q));
                let path = Path::from_bez(&bez);
                let id = *id;
                self.set_path(id, path);
            }
            Kind::PenHandle { id } => {
                let id = *id;
                let Some((mut path, to_world)) = self.pen_path(id) else {
                    return;
                };
                let local = to_world.inverse() * p;
                if let Some(a) = path.subpaths.first_mut().and_then(|s| s.anchors.last_mut()) {
                    a.handle_out = local;
                    a.handle_in = a.point - (local - a.point);
                    a.smooth = true;
                }
                self.set_path(id, path);
            }
            Kind::Anchor { id, at } | Kind::Handle { id, at, .. } => {
                let (id, (s, i)) = (*id, *at);
                let out = match drag.kind {
                    Kind::Handle { out, .. } => Some(out),
                    _ => None,
                };
                let Some((_, mut path, to_world)) = self.path_target() else {
                    return;
                };
                if to_world.determinant().abs() < 1e-12 {
                    return;
                }
                let local = to_world.inverse() * p;
                if let Some(a) = path
                    .subpaths
                    .get_mut(s)
                    .and_then(|sp| sp.anchors.get_mut(i))
                {
                    match out {
                        None => {
                            let by = local - a.point;
                            a.point += by;
                            a.handle_in += by;
                            a.handle_out += by;
                        }
                        Some(out) => {
                            let (this, other) = if out {
                                (&mut a.handle_out, &mut a.handle_in)
                            } else {
                                (&mut a.handle_in, &mut a.handle_out)
                            };
                            *this = local;
                            if mods.alt {
                                a.smooth = false;
                            } else if a.smooth {
                                let length = (*other - a.point).hypot();
                                let dir = a.point - local;
                                if dir.hypot() > 1e-9 {
                                    *other = a.point + dir / dir.hypot() * length;
                                }
                            }
                        }
                    }
                }
                self.set_path(id, path);
            }
            Kind::GradientEnd { id, stroke, end } => {
                let (id, stroke, end) = (*id, *stroke, *end);
                let to_world = self.document.world_transform(id);
                if to_world.determinant().abs() < 1e-12 {
                    return;
                }
                let local = to_world.inverse() * p;
                self.document.update(id, |node| {
                    let Some(b) = node.local_box() else {
                        return;
                    };
                    let f = Point::new(
                        (local.x - b.x0) / b.width().max(1e-9),
                        (local.y - b.y0) / b.height().max(1e-9),
                    );
                    let Some(style) = node.style_mut() else {
                        return;
                    };
                    let paint = if stroke {
                        style.stroke.as_mut().map(|s| &mut s.paint)
                    } else {
                        style.fill.as_mut()
                    };
                    match paint {
                        Some(
                            Paint::Linear { from, to, .. }
                            | Paint::Radial { from, to, .. }
                            | Paint::Shaped { from, to, .. },
                        ) if end < 2 => *(if end == 1 { to } else { from }) = f,
                        Some(Paint::Shaped {
                            from, to, cross, ..
                        }) => {
                            let place = |f: &Point| {
                                Point::new(b.x0 + f.x * b.width(), b.y0 + f.y * b.height())
                            };
                            let axis = place(to) - place(from);
                            let square = Vec2::new(-axis.y, axis.x);
                            let out = (local - place(from)).dot(square);
                            *cross = (out.abs() / axis.hypot2().max(1e-9)).clamp(0.05, 20.0);
                        }
                        _ => {}
                    }
                });
            }
            Kind::AutoHandle { id, index } => {
                let (id, index) = (*id, *index);
                let to_world = self.document.world_transform(id);
                if to_world.determinant().abs() < 1e-12 {
                    return;
                }
                let local = to_world.inverse() * p;
                self.document.update(id, |node| {
                    if let Content::Shape {
                        geometry:
                            Geometry::Auto {
                                shape,
                                width,
                                height,
                                p,
                            },
                        ..
                    } = &mut node.content
                    {
                        *p = shape.drag(index, local, *width, *height, *p);
                    }
                });
            }
            Kind::Radius { id } => {
                let id = *id;
                let to_world = self.document.world_transform(id);
                if to_world.determinant().abs() < 1e-12 {
                    return;
                }
                let local = to_world.inverse() * p;
                self.document.update(id, |node| {
                    if let Content::Shape {
                        geometry:
                            Geometry::Rect {
                                width,
                                height,
                                radius,
                            },
                        ..
                    } = &mut node.content
                    {
                        *radius = local
                            .x
                            .min(local.y)
                            .clamp(0.0, width.min(*height) / 2.0)
                            .round();
                    }
                });
            }
            Kind::Crop { id, corner } => {
                let (id, corner) = (*id, *corner);
                self.document = drag.before.clone();
                self.crop_to(id, corner, p);
            }
            // The cut happens on release; until then only its line shows.
            Kind::Knife | Kind::PixelBox { .. } | Kind::Slice => {}
            Kind::Paint => self.extend_stroke(p),
            Kind::Distort { from, corner } => {
                let mut corners = from.corners;
                corners[*corner] += p - start;
                // Crossed or flat corners are refused, which leaves the objects as they were.
                self.apply_distortion(from, corners);
            }
            Kind::Reshape { id, path } => {
                self.document = drag.before.clone();
                self.reshape(*id, path, start, p - start);
            }
            Kind::Lasso { points, .. } => {
                if points.last().is_none_or(|l| l.distance(p) * zoom >= 2.0) {
                    points.push(p);
                }
            }
            Kind::Guide { index } => {
                if let Some(g) = self.document.guides.get_mut(*index) {
                    g.position = (if g.vertical { p.x } else { p.y }).round();
                }
            }
        }
    }

    pub(super) fn resize_by(&mut self, corner: Corner, p: Point, mods: Modifiers, zoom: f64) {
        let Some(frame) = self.frame() else {
            return;
        };
        if frame.to_world.determinant().abs() < 1e-12 {
            return;
        }
        let targets = Targets::collect(&self.document, &self.selection);
        let p = self.snap_point(&targets, p, zoom);
        let r = frame.rect;
        let local = frame.to_world.inverse() * p;
        // The opposite handle, or the middle, stays where it is.
        let fixed = |f: f64, lo: f64, size: f64| {
            if mods.alt {
                lo + size / 2.0
            } else {
                lo + size * (1.0 - f)
            }
        };
        let anchor = Point::new(
            fixed(corner.0, r.x0, r.width()),
            fixed(corner.1, r.y0, r.height()),
        );
        let handle = Point::new(r.x0 + r.width() * corner.0, r.y0 + r.height() * corner.1);
        let factor = |f: f64, to: f64, from: f64, base: f64| {
            if f == 0.5 || (from - base).abs() < 1e-9 {
                1.0
            } else {
                (to - base) / (from - base)
            }
        };
        let mut kx = factor(corner.0, local.x, handle.x, anchor.x);
        let mut ky = factor(corner.1, local.y, handle.y, anchor.y);
        if mods.shift || mods.locked {
            let k = if corner.0 == 0.5 {
                ky.abs()
            } else if corner.1 == 0.5 {
                kx.abs()
            } else {
                kx.abs().max(ky.abs())
            };
            kx = k * if kx < 0.0 { -1.0 } else { 1.0 };
            ky = k * if ky < 0.0 { -1.0 } else { 1.0 };
        }
        let scaled = |q: Point| {
            Point::new(
                anchor.x + (q.x - anchor.x) * kx,
                anchor.y + (q.y - anchor.y) * ky,
            )
        };
        match self.selection[..] {
            [id] => {
                let new = (scaled(r.origin()), scaled(Point::new(r.x1, r.y1)));
                self.document.update(id, |node| resize_local(node, r, new));
                self.settle_holder(id);
            }
            _ => {
                let by = Affine::translate(anchor.to_vec2())
                    * Affine::scale_non_uniform(kx, ky)
                    * Affine::translate(-anchor.to_vec2());
                for id in self.selection.clone() {
                    apply_world(&mut self.document, id, by);
                }
            }
        }
    }

    /// Drags an edge of a picture: the window onto the original changes, the picture stays put.
    pub(super) fn crop_to(&mut self, id: NodeId, corner: Corner, p: Point) {
        let to_world = self.document.world_transform(id);
        let Some(Content::Image { image }) = self.document.node(id).map(|n| n.content.clone())
        else {
            return;
        };
        let Some(asset) = self.document.images.get(&image.image).cloned() else {
            return;
        };
        if to_world.determinant().abs() < 1e-12 {
            return;
        }
        let local = to_world.inverse() * p;
        // Canvas units per original pixel.
        let kx = image.width / image.crop.width().max(1e-9);
        let ky = image.height / image.crop.height().max(1e-9);
        let full = Rect::new(
            -image.crop.x0 * kx,
            -image.crop.y0 * ky,
            (f64::from(asset.width) - image.crop.x0) * kx,
            (f64::from(asset.height) - image.crop.y0) * ky,
        );
        let mut shown = Rect::new(0.0, 0.0, image.width, image.height);
        let x = local.x.clamp(full.x0, full.x1);
        let y = local.y.clamp(full.y0, full.y1);
        if corner.0 == 0.0 {
            shown.x0 = x.min(shown.x1 - kx);
        } else if corner.0 == 1.0 {
            shown.x1 = x.max(shown.x0 + kx);
        }
        if corner.1 == 0.0 {
            shown.y0 = y.min(shown.y1 - ky);
        } else if corner.1 == 1.0 {
            shown.y1 = y.max(shown.y0 + ky);
        }
        self.document.update(id, |node| {
            if let Content::Image { image } = &mut node.content {
                image.crop = Rect::new(
                    image.crop.x0 + shown.x0 / kx,
                    image.crop.y0 + shown.y0 / ky,
                    image.crop.x0 + shown.x1 / kx,
                    image.crop.y0 + shown.y1 / ky,
                );
                image.width = shown.width();
                image.height = shown.height();
                node.transform *= Affine::translate(shown.origin().to_vec2());
            }
        });
    }

    /// Sizes the shape or line being drawn.
    pub(super) fn shape_to(
        &mut self,
        id: NodeId,
        start: Point,
        p: Point,
        mods: Modifiers,
        zoom: f64,
    ) {
        let targets = Targets::collect(&self.document, &[id]);
        let start = self.snap_point(&targets, start, zoom);
        let mut end = self.snap_point(&targets, p, zoom);
        let Some(node) = self.document.node(id) else {
            return;
        };
        if let Content::Shape {
            geometry: Geometry::Path { .. },
            ..
        } = node.content
        {
            if mods.shift {
                let v = end - start;
                let step = std::f64::consts::FRAC_PI_4;
                let angle = (v.atan2() / step).round() * step;
                end = start + Vec2::from_angle(angle) * v.hypot();
            }
            let from = if mods.alt {
                start - (end - start)
            } else {
                start
            };
            self.set_path(
                id,
                Path::single(vec![Anchor::corner(from), Anchor::corner(end)], false),
            );
            return;
        }
        let text = matches!(node.content, Content::Text { .. });
        let mut v = end - start;
        if mods.shift && !text {
            let side = v.x.abs().max(v.y.abs());
            v = Vec2::new(side.copysign(v.x), side.copysign(v.y));
        }
        let from = if mods.alt { start - v } else { start };
        let area = Rect::from_points(from, start + v);
        let parent = self.document.parent_transform(id);
        if parent.determinant().abs() < 1e-12 {
            return;
        }
        self.document.update(id, |node| {
            node.transform = parent.inverse() * Affine::translate(area.origin().to_vec2());
            match &mut node.content {
                Content::Shape { geometry, .. } => geometry.resize(area.size()),
                Content::Text { text, .. } => text.width = Some(area.width().max(text.size)),
                _ => {}
            }
        });
    }
}
