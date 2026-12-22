//! Dragging the four corners of a box independently. Vector objects become plain paths, which
//! stay editable.

use crate::Session;
use flare_model::kurbo::{Affine, BezPath, Point, Rect, Shape as _};
use flare_model::{Content, Document, Geometry, Node, NodeId, Path};

/// The distortion in progress: corners can be moved one after another, each time measured
/// from the objects as they were before the first.
#[derive(Debug, Clone)]
pub(crate) struct Distortion {
    /// The document revision and selection this belongs to.
    revision: u64,
    selection: Vec<NodeId>,
    pub(crate) source: Document,
    area: Rect,
    /// Where the corners are now: top left, top right, bottom right, bottom left.
    pub(crate) corners: [Point; 4],
}

/// The projective map taking the corners of `area` to `to`, if `to` is convex and not flat.
fn mapping(area: Rect, to: [Point; 4]) -> Option<impl Fn(Point) -> Point> {
    let turn = |i: usize| {
        let (a, b, c) = (to[i], to[(i + 1) % 4], to[(i + 2) % 4]);
        (b - a).cross(c - b)
    };
    let turns = [turn(0), turn(1), turn(2), turn(3)];
    if !(turns.iter().all(|&t| t > 1e-6) || turns.iter().all(|&t| t < -1e-6)) {
        return None;
    }
    let [p0, p1, p2, p3] = to;
    let (d1, d2) = (p1 - p2, p3 - p2);
    let sum = (p0 - p1) + (p2 - p3);
    let det = d1.cross(d2);
    let g = sum.cross(d2) / det;
    let h = d1.cross(sum) / det;
    let x = (p1 - p0) + p1.to_vec2() * g;
    let y = (p3 - p0) + p3.to_vec2() * h;
    Some(move |p: Point| {
        let u = (p.x - area.x0) / area.width();
        let v = (p.y - area.y0) / area.height();
        // Points outside the box can reach the horizon; keep them short of it.
        let w = (g * u + h * v + 1.0).max(0.05);
        Point::new(
            (x.x * u + y.x * v + p0.x) / w,
            (x.y * u + y.y * v + p0.y) / w,
        )
    })
}

/// The vector objects in these nodes, looking inside groups.
fn vectors(document: &Document, ids: &[NodeId]) -> Vec<NodeId> {
    fn walk(node: &Node, out: &mut Vec<NodeId>) {
        match &node.content {
            Content::Shape { .. } | Content::Boolean { .. } => out.push(node.id),
            Content::Group { children, .. } => children.iter().for_each(|c| walk(c, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for &id in ids {
        if let Some(node) = document.node(id) {
            walk(node, &mut out);
        }
    }
    out
}

/// A node's outline in document coordinates.
fn placed(document: &Document, id: NodeId) -> Option<BezPath> {
    let outline = document.node(id)?.outline()?;
    Some(document.world_transform(id) * outline)
}

/// Splits each curve in four, so that mapping its control points stays close to mapping the
/// curve itself. Straight lines stay straight and need no splitting.
fn finer(path: &BezPath) -> BezPath {
    let mut out = BezPath::new();
    for segment in path.segments() {
        use flare_model::kurbo::{ParamCurve as _, PathSeg};
        if out.elements().is_empty() {
            out.move_to(segment.start());
        }
        match segment {
            PathSeg::Line(line) => out.line_to(line.p1),
            _ => {
                let curve = segment.to_cubic();
                for i in 0..4 {
                    let part = curve.subsegment(f64::from(i) / 4.0..f64::from(i + 1) / 4.0);
                    out.curve_to(part.p1, part.p2, part.p3);
                }
            }
        }
    }
    out
}

/// Outlines ready to map, one path for each contour.
fn mapped(path: &BezPath, map: impl Fn(Point) -> Point, back: Affine) -> Path {
    use flare_model::kurbo::PathEl;
    let mut out = BezPath::new();
    let mut contour = BezPath::new();
    let flush = |contour: &mut BezPath, out: &mut BezPath| {
        if contour.elements().is_empty() {
            return;
        }
        let closed = matches!(contour.elements().last(), Some(PathEl::ClosePath));
        for element in finer(contour).elements() {
            let m = |p| back * map(p);
            out.push(match *element {
                PathEl::MoveTo(a) => PathEl::MoveTo(m(a)),
                PathEl::LineTo(a) => PathEl::LineTo(m(a)),
                PathEl::QuadTo(a, b) => PathEl::QuadTo(m(a), m(b)),
                PathEl::CurveTo(a, b, c) => PathEl::CurveTo(m(a), m(b), m(c)),
                PathEl::ClosePath => PathEl::ClosePath,
            });
        }
        if closed {
            out.close_path();
        }
        *contour = BezPath::new();
    };
    for element in path.elements() {
        if matches!(element, PathEl::MoveTo(_)) {
            flush(&mut contour, &mut out);
        }
        contour.push(*element);
    }
    flush(&mut contour, &mut out);
    Path::from_bez(&out)
}

impl Session {
    /// The distortion for what is selected, continued if nothing else has changed since.
    pub(crate) fn distortion(&self) -> Option<Distortion> {
        if let Some(d) = &self.distorting
            && d.revision == self.revision
            && d.selection == self.selection
        {
            return Some(d.clone());
        }
        let area = vectors(&self.document, &self.selection)
            .into_iter()
            .filter_map(|id| placed(&self.document, id))
            .map(|p| p.bounding_box())
            .reduce(|a, b| a.union(b))
            .filter(|a| a.width() > 1e-6 && a.height() > 1e-6)?;
        Some(Distortion {
            revision: self.revision,
            selection: self.selection.clone(),
            source: self.document.clone(),
            area,
            corners: [
                area.origin(),
                Point::new(area.x1, area.y0),
                Point::new(area.x1, area.y1),
                Point::new(area.x0, area.y1),
            ],
        })
    }

    /// Rebuilds the document with the corners at `corners`. False if they make no sense.
    pub(crate) fn apply_distortion(&mut self, from: &Distortion, corners: [Point; 4]) -> bool {
        let Some(map) = mapping(from.area, corners) else {
            return false;
        };
        let mut document = from.source.clone();
        for id in vectors(&from.source, &from.selection) {
            let (Some(path), Some(node)) = (placed(&from.source, id), from.source.node(id)) else {
                continue;
            };
            let to_world = from.source.world_transform(id);
            let Some(style) = node.style().cloned() else {
                continue;
            };
            if to_world.determinant().abs() < 1e-12 {
                continue;
            }
            let geometry = Geometry::Path {
                path: mapped(&path, &map, to_world.inverse()),
            };
            document.update(id, |n| n.content = Content::shape(geometry, style));
        }
        self.document = document;
        self.distorting = Some(Distortion {
            corners,
            ..from.clone()
        });
        true
    }

    /// Keeps the corners for the next drag, after the last one was recorded.
    pub(crate) fn keep_distortion(&mut self) {
        if let Some(d) = &mut self.distorting {
            d.revision = self.revision;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_land_where_asked_and_bad_shapes_are_refused() {
        let area = Rect::new(0.0, 0.0, 10.0, 20.0);
        let to = [
            Point::new(1.0, 2.0),
            Point::new(30.0, 0.0),
            Point::new(25.0, 40.0),
            Point::new(-3.0, 30.0),
        ];
        let map = mapping(area, to).unwrap();
        for (from, expected) in [(0.0, 0.0), (10.0, 0.0), (10.0, 20.0), (0.0, 20.0)]
            .into_iter()
            .zip(to)
        {
            assert!(map(from.into()).distance(expected) < 1e-9);
        }
        let crossed = [to[0], to[2], to[1], to[3]];
        assert!(mapping(area, crossed).is_none());
    }
}
