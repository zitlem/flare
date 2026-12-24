//! The frame and the handles shown on what is selected.

use super::*;

impl Session {
    pub(crate) fn frame(&self) -> Option<Frame> {
        match self.selection[..] {
            [id] => {
                let node = self.document.node(id)?;
                Some(Frame {
                    rect: node.local_box()?,
                    to_world: self.document.world_transform(id),
                })
            }
            _ => Some(Frame {
                rect: self.selection_bounds()?,
                to_world: Affine::IDENTITY,
            }),
        }
    }

    /// The box of each item when several are selected, to show which they are.
    pub(super) fn item_frames(&self) -> Vec<(NodeId, Frame)> {
        if self.selection.len() < 2 {
            return Vec::new();
        }
        self.selection
            .iter()
            .filter_map(|&id| {
                let frame = Frame {
                    rect: self.document.node(id)?.local_box()?,
                    to_world: self.document.world_transform(id),
                };
                Some((id, frame))
            })
            .collect()
    }

    /// The corner of one item's own box at `p`. Small items and large selections have no
    /// handles, which would leave nowhere to take hold of them to move.
    pub(super) fn item_corner(&self, p: Point, zoom: f64) -> Option<(NodeId, Corner)> {
        self.item_frames()
            .into_iter()
            .rev()
            .filter(|(_, frame)| self.item_has_handles(frame, zoom))
            .find_map(|(id, frame)| {
                let corner = CORNERS
                    .iter()
                    .find(|&&c| frame.at(c).distance(p) * zoom <= GRAB)?;
                Some((id, *corner))
            })
    }

    pub(super) fn item_has_handles(&self, frame: &Frame, zoom: f64) -> bool {
        /// More than this and the handles cover the drawing.
        const MOST: usize = 30;
        /// Shortest side on screen.
        const LEAST: f64 = 24.0;
        let side = |a: (f64, f64), b: (f64, f64)| frame.at(a).distance(frame.at(b)) * zoom;
        self.selection.len() <= MOST
            && side((0.0, 0.0), (1.0, 0.0)) >= LEAST
            && side((0.0, 0.0), (0.0, 1.0)) >= LEAST
    }

    /// The selected path node, if exactly one shape is selected.
    pub(super) fn path_target(&self) -> Option<(NodeId, Path, Affine)> {
        let [id] = self.selection[..] else {
            return None;
        };
        let node = self.document.node(id)?;
        let Content::Shape { geometry, .. } = &node.content else {
            return None;
        };
        let path = match geometry {
            Geometry::Path { path } => path.clone(),
            other => Path::from_bez(&other.outline()),
        };
        Some((id, path, self.document.world_transform(id)))
    }

    /// Replaces a shape's geometry with a path, which drops settings such as corner radius.
    pub(super) fn set_path(&mut self, id: NodeId, new: Path) {
        self.document.update(id, |node| {
            if let Content::Shape { geometry, .. } = &mut node.content {
                *geometry = Geometry::Path { path: new };
            }
        });
    }

    pub(super) fn radius_knob(&self) -> Option<(NodeId, Point)> {
        let [id] = self.selection[..] else {
            return None;
        };
        let node = self.document.node(id)?;
        let Content::Shape {
            geometry:
                Geometry::Rect {
                    width,
                    height,
                    radius,
                },
            ..
        } = &node.content
        else {
            return None;
        };
        let inset = radius.clamp(0.0, width.min(*height) / 2.0);
        Some((
            id,
            self.document.world_transform(id) * Point::new(inset, inset),
        ))
    }

    /// The handles of the selected Auto Shape, in document coordinates.
    pub(super) fn auto_handles(&self) -> Option<(NodeId, Vec<Point>)> {
        let [id] = self.selection[..] else {
            return None;
        };
        let Content::Shape {
            geometry:
                Geometry::Auto {
                    shape,
                    width,
                    height,
                    p,
                },
            ..
        } = &self.document.node(id)?.content
        else {
            return None;
        };
        let to_world = self.document.world_transform(id);
        let handles = shape.handles(*width, *height, *p);
        Some((id, handles.into_iter().map(|h| to_world * h).collect()))
    }

    pub(super) fn gradient_ends(&self) -> Option<(NodeId, bool, Point, Point)> {
        let [id] = self.selection[..] else {
            return None;
        };
        let node = self.document.node(id)?;
        let style = node.style()?;
        let ends = |p: &Paint| match p {
            Paint::Linear { from, to, .. }
            | Paint::Radial { from, to, .. }
            | Paint::Shaped { from, to, .. } => Some((*from, *to)),
            Paint::Solid { .. } | Paint::Pattern { .. } => None,
        };
        let (stroke, (from, to)) = style
            .fill
            .as_ref()
            .and_then(ends)
            .map(|e| (false, e))
            .or_else(|| {
                style
                    .stroke
                    .as_ref()
                    .and_then(|s| ends(&s.paint))
                    .map(|e| (true, e))
            })?;
        let b = node.local_box()?;
        let place = |f: Point| {
            self.document.world_transform(id)
                * Point::new(b.x0 + f.x * b.width(), b.y0 + f.y * b.height())
        };
        Some((id, stroke, place(from), place(to)))
    }

    /// Where the second handle of a shaped gradient ends, square to the first.
    pub(super) fn gradient_cross(&self) -> Option<Point> {
        let (id, stroke, _, _) = self.gradient_ends()?;
        let node = self.document.node(id)?;
        let style = node.style()?;
        let paint = if stroke {
            style.stroke.as_ref().map(|s| &s.paint)
        } else {
            style.fill.as_ref()
        };
        let Some(Paint::Shaped {
            shape,
            from,
            to,
            cross,
            ..
        }) = paint
        else {
            return None;
        };
        if *shape == GradientShape::Contour {
            return None;
        }
        let b = node.local_box()?;
        let place = |f: &Point| Point::new(b.x0 + f.x * b.width(), b.y0 + f.y * b.height());
        let axis = place(to) - place(from);
        let end = place(from) + Vec2::new(-axis.y, axis.x) * *cross;
        Some(self.document.world_transform(id) * end)
    }
}
