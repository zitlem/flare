//! What pressing the pointer starts.

use super::*;

impl Session {
    /// The pointer was pressed at document point `p`. `zoom` is screen pixels per document pixel.
    pub fn pointer_down(&mut self, p: Point, mods: Modifiers, zoom: f64) {
        self.cancel();
        let near = |a: Point| a.distance(p) * zoom <= GRAB;
        let kind = match self.tool {
            Tool::Select => self.press_select(p, mods, zoom),
            Tool::Points => self.press_points(p, zoom),
            Tool::Gradient => match self.gradient_ends() {
                Some((id, stroke, from, to))
                    if near(to) || near(from) || self.gradient_cross().is_some_and(near) =>
                {
                    Some(Kind::GradientEnd {
                        id,
                        stroke,
                        end: if near(to) {
                            1
                        } else if near(from) {
                            0
                        } else {
                            2
                        },
                    })
                }
                _ => {
                    self.selection = self.hit(p, GRAB / zoom / 2.0).into_iter().collect();
                    None
                }
            },
            Tool::Crop => self.press_crop(p, zoom),
            Tool::Text => match self.hit(p, 2.0 / zoom) {
                Some(id)
                    if matches!(
                        self.document.node(id).map(|n| &n.content),
                        Some(Content::Text { .. })
                    ) =>
                {
                    self.selection = vec![id];
                    self.edit_text = Some(id);
                    None
                }
                _ => Some(self.press_create(p, zoom)),
            },
            Tool::Pen => self.press_pen(p, zoom),
            Tool::Knife => Some(Kind::Knife),
            Tool::Distort => self.press_distort(p, zoom),
            Tool::Reshape => self.press_reshape(p, zoom),
            Tool::Slice => Some(Kind::Slice),
            Tool::Paint | Tool::Eraser | Tool::Retouch => self.press_paint(p),
            // Option picks where to copy from.
            Tool::Clone if mods.alt => {
                self.clone_from = Some((p, None));
                None
            }
            Tool::Clone if self.clone_from.is_some() => self.press_paint(p),
            Tool::Clone => None,
            Tool::Bucket => {
                if let Some(id) = self.paint_target(p, false) {
                    self.edit("Fill", |s| {
                        s.bucket(id, p);
                        true
                    });
                }
                None
            }
            Tool::Wand => {
                if let Some(id) = self.select_target(p) {
                    self.wand(id, p, mods.shift);
                }
                None
            }
            Tool::Marquee | Tool::OvalMarquee => {
                self.select_target(p).map(|id| Kind::PixelBox { id })
            }
            Tool::PolygonLasso => {
                self.polygon_click(p, mods, zoom);
                None
            }
            Tool::Lasso => self.select_target(p).map(|id| Kind::Lasso {
                id,
                points: vec![p],
            }),
            _ => Some(self.press_create(p, zoom)),
        };
        if let Some(kind) = kind {
            // `before` for a new object was stored by the press itself.
            let (before, selection) = self.drag.take().map_or_else(
                || (self.document.clone(), self.selection.clone()),
                |d| (d.before, d.selection),
            );
            self.drag = Some(Drag {
                kind,
                start: p,
                now: p,
                before,
                selection,
                moved: false,
            });
        }
    }

    /// Remembers the document before a press that changes it at once.
    pub(super) fn keep_before(&mut self) {
        self.drag = Some(Drag {
            kind: Kind::Move,
            start: Point::ZERO,
            now: Point::ZERO,
            before: self.document.clone(),
            selection: self.selection.clone(),
            moved: false,
        });
    }

    pub(super) fn press_select(&mut self, p: Point, mods: Modifiers, zoom: f64) -> Option<Kind> {
        let near = |a: Point| a.distance(p) * zoom <= GRAB;
        // An Auto Shape's handles win over the resize handles.
        if let Some((id, handles)) = self.auto_handles()
            && let Some(index) = handles.iter().position(|&h| near(h))
        {
            return Some(Kind::AutoHandle { id, index });
        }
        if let Some(frame) = self.frame() {
            if let Some((id, knob)) = self.radius_knob() {
                // The knob sits on the corner when the radius is zero; the resize handle wins.
                if near(knob) && !near(frame.at((0.0, 0.0))) {
                    return Some(Kind::Radius { id });
                }
            }
            if near(frame.rotator(zoom)) {
                return Some(Kind::Rotate);
            }
            if let Some(&corner) = CORNERS.iter().find(|&&c| near(frame.at(c))) {
                return Some(Kind::Resize(corner));
            }
        }
        if let Some((id, corner)) = self.item_corner(p, zoom) {
            return Some(Kind::ResizeOne { id, corner });
        }
        match self.hit(p, GRAB / zoom / 2.0) {
            Some(id) => {
                if mods.shift {
                    if let Some(at) = self.selection.iter().position(|&s| s == id) {
                        self.selection.remove(at);
                        return None;
                    }
                    self.selection.push(id);
                } else if !self.selection.contains(&id) {
                    self.selection = vec![id];
                }
                if mods.alt {
                    self.keep_before();
                    self.duplicate_selection(Vec2::ZERO);
                }
                Some(Kind::Move)
            }
            None => {
                if let Some(index) = self.guide_at(p, zoom) {
                    return Some(Kind::Guide { index });
                }
                let keep = if mods.shift {
                    self.selection.clone()
                } else {
                    Vec::new()
                };
                self.selection = keep.clone();
                Some(Kind::Marquee { keep })
            }
        }
    }

    pub(super) fn guide_at(&self, p: Point, zoom: f64) -> Option<usize> {
        self.document.guides.iter().position(|g| {
            let along = if g.vertical { p.x } else { p.y };
            (along - g.position).abs() * zoom <= 4.0
        })
    }

    pub(super) fn press_points(&mut self, p: Point, zoom: f64) -> Option<Kind> {
        let near = |a: Point| a.distance(p) * zoom <= GRAB;
        if let Some((id, path, to_world)) = self.path_target() {
            // Handles of the selected anchor come first: they can sit close to it.
            if let Some((s, i)) = self.anchor
                && let Some(a) = path.subpaths.get(s).and_then(|sp| sp.anchors.get(i))
            {
                for (handle, out) in [(a.handle_out, true), (a.handle_in, false)] {
                    if handle != a.point && near(to_world * handle) {
                        return Some(Kind::Handle {
                            id,
                            at: (s, i),
                            out,
                        });
                    }
                }
            }
            for (s, sub) in path.subpaths.iter().enumerate() {
                if let Some(i) = sub.anchors.iter().position(|a| near(to_world * a.point)) {
                    self.anchor = Some((s, i));
                    return Some(Kind::Anchor { id, at: (s, i) });
                }
            }
            if to_world.determinant().abs() > 1e-12 {
                let local = to_world.inverse() * p;
                let reach = GRAB / zoom / to_world.determinant().abs().sqrt();
                if let Some((s, i, t, d)) = paths::nearest_segment(&path, local)
                    && d <= reach
                {
                    let mut path = path;
                    if let Some(added) = paths::split(&mut path, s, i, t) {
                        self.keep_before();
                        self.set_path(id, path);
                        self.anchor = Some((s, added));
                        return Some(Kind::Anchor { id, at: (s, added) });
                    }
                }
            }
        }
        self.anchor = None;
        self.selection = self.hit(p, GRAB / zoom / 2.0).into_iter().collect();
        None
    }

    pub(super) fn press_paint(&mut self, p: Point) -> Option<Kind> {
        self.keep_before();
        let erase = self.tool == Tool::Eraser;
        let Some(id) = self.paint_target(p, self.tool == Tool::Paint) else {
            self.drag = None;
            return None;
        };
        // Erasing from a placed picture hides it with a mask, leaving the picture itself.
        if erase && self.raster(id).is_none() && self.is_picture(id) {
            self.erase_mask(id);
        }
        self.begin_stroke(id, p, erase);
        Some(Kind::Paint)
    }

    /// A corner of the polygon lasso; a click on the first one closes it.
    pub(super) fn polygon_click(&mut self, p: Point, mods: Modifiers, zoom: f64) {
        let closes = self.polygon.len() > 2
            && self
                .polygon
                .first()
                .is_some_and(|f| f.distance(p) * zoom <= GRAB);
        if closes {
            self.close_polygon(mods.shift);
            return;
        }
        if self.polygon.is_empty() {
            if self.select_target(p).is_none() {
                return;
            }
        } else if self
            .polygon
            .last()
            .is_some_and(|l| l.distance(p) * zoom < 1.0)
        {
            return;
        }
        self.polygon.push(p);
    }

    pub(crate) fn close_polygon(&mut self, add: bool) {
        let points = std::mem::take(&mut self.polygon);
        if let [id] = self.selection[..]
            && points.len() > 2
        {
            self.select_area(id, &points, add);
        }
    }

    pub(super) fn press_crop(&mut self, p: Point, zoom: f64) -> Option<Kind> {
        let near = |a: Point| a.distance(p) * zoom <= GRAB * 1.5;
        if let [id] = self.selection[..]
            && matches!(
                self.document.node(id).map(|n| &n.content),
                Some(Content::Image { .. })
            )
        {
            let frame = self.frame()?;
            if let Some(&corner) = CORNERS.iter().find(|&&c| near(frame.at(c))) {
                return Some(Kind::Crop { id, corner });
            }
        }
        self.selection = self.hit(p, 0.0).into_iter().collect();
        None
    }

    /// Adds a new node to the active layer or group, placed at a document point.
    pub(super) fn add_at(&mut self, name: &str, content: Content, at: Point) -> NodeId {
        let parent = self.target();
        let to_world = self.document.world_transform(parent);
        let mut node = self.document.new_node(name, content);
        if to_world.determinant().abs() > 1e-12 {
            node.transform = to_world.inverse() * Affine::translate(at.to_vec2());
        }
        let id = node.id;
        self.document.insert(Some(parent), None, Arc::new(node));
        id
    }

    pub(super) fn press_create(&mut self, p: Point, zoom: f64) -> Kind {
        self.keep_before();
        let targets = Targets::collect(&self.document, &[]);
        let p = match self.tool {
            Tool::Pencil | Tool::Brush => p,
            _ => self.snap_point(&targets, p, zoom),
        };
        let set = &self.settings;
        let shape = |geometry| Content::shape(geometry, set.style.clone());
        let line = |stroke| {
            Content::shape(
                Geometry::Path {
                    path: Path::default(),
                },
                Style {
                    fill: None,
                    stroke: Some(stroke),
                },
            )
        };
        let (name, content) = match self.tool {
            Tool::Ellipse => (
                "Ellipse",
                shape(Geometry::Ellipse {
                    width: 0.0,
                    height: 0.0,
                }),
            ),
            Tool::Polygon => (
                "Polygon",
                shape(Geometry::Polygon {
                    width: 0.0,
                    height: 0.0,
                    sides: set.sides,
                }),
            ),
            Tool::Star => (
                "Star",
                shape(Geometry::Star {
                    width: 0.0,
                    height: 0.0,
                    points: set.points,
                    inner: set.inner,
                }),
            ),
            Tool::AutoShape => {
                let geometry = Geometry::Auto {
                    shape: set.auto,
                    width: 0.0,
                    height: 0.0,
                    p: set.auto.start(),
                };
                let content = if set.auto.is_open() {
                    Content::shape(
                        geometry,
                        Style {
                            fill: None,
                            stroke: Some(set.line.clone()),
                        },
                    )
                } else {
                    shape(geometry)
                };
                ("Auto shape", content)
            }
            Tool::Line => ("Line", line(set.line.clone())),
            Tool::Pencil => ("Path", line(set.line.clone())),
            Tool::Brush => ("Brush stroke", line(set.brush.clone())),
            Tool::Text => {
                let text = TextSpec {
                    text: String::new(),
                    font: set.font.clone(),
                    weight: 400,
                    italic: false,
                    size: set.text_size,
                    line_height: 1.2,
                    spacing: 0.0,
                    align: TextAlign::Left,
                    underline: false,
                    width: None,
                    along: None,
                    runs: Vec::new(),
                    measured: (0.0, 0.0),
                    options: Default::default(),
                };
                let fill = set
                    .style
                    .fill
                    .clone()
                    .or_else(|| Some(Paint::solid(flare_model::Color::BLACK)));
                (
                    "Text",
                    Content::Text {
                        text,
                        style: Style { fill, stroke: None },
                    },
                )
            }
            _ => (
                "Rectangle",
                shape(Geometry::Rect {
                    width: 0.0,
                    height: 0.0,
                    radius: set.radius,
                }),
            ),
        };
        let freehand = matches!(self.tool, Tool::Pencil | Tool::Brush | Tool::Line);
        // Paths keep document coordinates inside; shapes are placed by their transform.
        let id = self.add_at(name, content, if freehand { Point::ZERO } else { p });
        self.selection = vec![id];
        match self.tool {
            Tool::Pencil | Tool::Brush => Kind::Freehand {
                id,
                points: vec![p],
            },
            _ => Kind::Create { id },
        }
    }

    /// Picks the path to reshape: the selected one, or the one under the pointer. A shape
    /// becomes a path first.
    pub(super) fn press_reshape(&mut self, p: Point, zoom: f64) -> Option<Kind> {
        let radius = self.settings.reshape_size / 2.0;
        let shape = |s: &Session, id: NodeId| match &s.document.node(id)?.content {
            Content::Shape { .. } => Some(id),
            _ => None,
        };
        let id = match self.selection[..] {
            [id] if shape(self, id).is_some() && self.document.is_editable(id) => id,
            _ => shape(self, self.hit(p, radius.max(GRAB / zoom))?)?,
        };
        self.selection = vec![id];
        let node = self.document.node(id)?;
        let Content::Shape { geometry, .. } = &node.content else {
            return None;
        };
        let mut path = match geometry {
            Geometry::Path { path } => path.clone(),
            other => Path::from_bez(&other.outline()),
        };
        let to_world = self.document.world_transform(id);
        crate::paths::refine(&mut path, to_world, p, radius);
        self.keep_before();
        Some(Kind::Reshape { id, path })
    }

    /// Moves the points near `at` along with the pointer, those nearest the most.
    pub(super) fn reshape(&mut self, id: NodeId, path: &Path, at: Point, by: Vec2) {
        let to_world = self.document.world_transform(id);
        if to_world.determinant().abs() < 1e-12 {
            return;
        }
        let to_local = to_world.inverse();
        let radius = self.settings.reshape_size / 2.0;
        let mut path = path.clone();
        path.map(|q| {
            let world = to_world * q;
            let near = (1.0 - (world.distance(at) / radius).powi(2)).max(0.0);
            to_local * (world + by * (near * near))
        });
        self.document.update(id, |n| {
            if let Content::Shape { geometry, .. } = &mut n.content {
                *geometry = Geometry::Path { path };
            }
        });
    }

    /// Takes hold of a corner; elsewhere, picks what to distort.
    pub(super) fn press_distort(&mut self, p: Point, zoom: f64) -> Option<Kind> {
        if let Some(from) = self.distortion()
            && let Some(corner) = from
                .corners
                .iter()
                .position(|c| c.distance(p) * zoom <= GRAB)
        {
            self.keep_before();
            return Some(Kind::Distort {
                from: Box::new(from),
                corner,
            });
        }
        self.selection = self.hit(p, GRAB / zoom).into_iter().collect();
        None
    }

    pub(super) fn press_pen(&mut self, p: Point, zoom: f64) -> Option<Kind> {
        if let Some(id) = self.pen.filter(|&id| self.document.node(id).is_some()) {
            let (mut path, to_world) = self.pen_path(id)?;
            let local = to_world.inverse() * p;
            let sub = path.subpaths.first_mut()?;
            if sub.anchors.len() > 1 && (to_world * sub.anchors[0].point).distance(p) * zoom <= GRAB
            {
                self.keep_before();
                sub.closed = true;
                self.set_path(id, path);
                self.document.update(id, |n| {
                    if let Some(style) = n.style_mut()
                        && style.fill.is_none()
                    {
                        style.fill = self.settings.style.fill.clone();
                    }
                });
                self.pen = None;
                return Some(Kind::Move);
            }
            self.keep_before();
            sub.anchors.push(Anchor::corner(local));
            self.set_path(id, path);
            return Some(Kind::PenHandle { id });
        }
        self.keep_before();
        let content = Content::shape(
            Geometry::Path {
                path: Path::single(vec![Anchor::corner(p)], false),
            },
            Style {
                fill: None,
                stroke: Some(self.settings.line.clone()),
            },
        );
        let id = self.add_at("Path", content, Point::ZERO);
        self.selection = vec![id];
        self.pen = Some(id);
        Some(Kind::PenHandle { id })
    }

    pub(super) fn pen_path(&self, id: NodeId) -> Option<(Path, Affine)> {
        let node = self.document.node(id)?;
        match &node.content {
            Content::Shape {
                geometry: Geometry::Path { path },
                ..
            } => Some((path.clone(), self.document.world_transform(id))),
            _ => None,
        }
    }

    /// Ends the path the pen is drawing; a single point is thrown away.
    pub(crate) fn finish_pen(&mut self) {
        let Some(id) = self.pen.take() else {
            return;
        };
        if self
            .pen_path(id)
            .is_some_and(|(p, _)| p.subpaths.first().is_none_or(|s| s.anchors.len() < 2))
        {
            self.document.remove(id);
            self.selection.clear();
        }
    }
}
