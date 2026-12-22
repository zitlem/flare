//! Cutting shapes with a straight stroke and joining paths.

use crate::Session;
use flare_model::kurbo::{
    Affine, BezPath, Line, ParamCurve as _, PathSeg, Point, Shape as _, Vec2,
};
use flare_model::{Anchor, BoolOp, Content, Geometry, Node, NodeId, Path, SubPath, combine_paths};
use std::sync::Arc;

/// The half of the plane on one side of the line through `a` and `b`, large enough to cover
/// `reach` around them.
fn half_plane(a: Point, b: Point, reach: f64) -> BezPath {
    let along = (b - a) / (b - a).hypot();
    let across = Vec2::new(-along.y, along.x);
    let mut path = BezPath::new();
    path.move_to(a - along * reach);
    path.line_to(b + along * reach);
    path.line_to(b + along * reach + across * reach);
    path.line_to(a - along * reach + across * reach);
    path.close_path();
    path
}

/// The separate outlines of a path, each with the holes that belong to it.
fn pieces(path: &BezPath) -> Vec<BezPath> {
    let mut runs: Vec<BezPath> = Vec::new();
    for &element in path.elements() {
        if matches!(element, flare_model::kurbo::PathEl::MoveTo(_)) {
            runs.push(BezPath::new());
        }
        if let Some(run) = runs.last_mut() {
            run.push(element);
        }
    }
    // Largest first, so a hole finds its outline.
    runs.sort_by(|a, b| b.area().abs().total_cmp(&a.area().abs()));
    let mut out: Vec<BezPath> = Vec::new();
    for run in runs {
        let Some(start) = run.segments().next().map(|s| s.start()) else {
            continue;
        };
        let owner = out.iter_mut().find(|outer| {
            outer.winding(start) != 0 && outer.area().signum() != run.area().signum()
        });
        match owner {
            Some(outer) => outer.extend(run.elements().iter().copied()),
            None => out.push(run),
        }
    }
    out
}

/// Splits an open path where the cut crosses it. `None` if it does not.
fn cut_open(path: &Path, cut: Line) -> Option<Vec<Path>> {
    let mut path = path.clone();
    let mut cuts = Vec::new();
    for (s, sub) in path.subpaths.iter().enumerate() {
        let segments: Vec<PathSeg> = Path {
            subpaths: vec![sub.clone()],
        }
        .to_bez()
        .segments()
        .collect();
        for (i, segment) in segments.iter().enumerate() {
            for hit in segment.intersect_line(cut) {
                if hit.segment_t > 0.001 && hit.segment_t < 0.999 {
                    cuts.push((s, i, hit.segment_t));
                }
            }
        }
    }
    if cuts.is_empty() {
        return None;
    }
    // From the far end, so that earlier positions stay valid.
    cuts.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)).then(b.2.total_cmp(&a.2)));
    let mut out = Vec::new();
    for s in (0..path.subpaths.len()).rev() {
        let mut last: Option<(usize, f64)> = None;
        for &(_, i, t) in cuts.iter().filter(|c| c.0 == s) {
            // A second cut in the same segment is measured along what is left of it.
            let t = match last {
                Some((j, u)) if j == i => t / u,
                _ => t,
            };
            let at = crate::paths::split(&mut path, s, i, t)?;
            let sub = &mut path.subpaths[s];
            let tail: Vec<Anchor> = sub.anchors.split_off(at);
            sub.anchors.push(tail[0]);
            out.push(Path::single(tail, false));
            last = Some((i, t));
        }
        out.push(Path {
            subpaths: vec![path.subpaths[s].clone()],
        });
    }
    out.reverse();
    Some(out)
}

impl Session {
    /// Cuts what a straight stroke crosses: the selection, or everything if nothing is selected.
    pub(crate) fn knife(&mut self, a: Point, b: Point) {
        if a.distance(b) < 1.0 {
            return;
        }
        let targets: Vec<NodeId> = if self.selection.is_empty() {
            self.document
                .layers
                .iter()
                .filter(|l| l.visible && !l.locked)
                .flat_map(|l| l.children())
                .filter(|n| n.visible && !n.locked)
                .map(|n| n.id)
                .collect()
        } else {
            self.selection.clone()
        };
        self.edit("Cut", |s| {
            let mut made = Vec::new();
            for id in targets {
                made.extend(s.cut_node(id, a, b));
            }
            if made.is_empty() {
                return false;
            }
            s.selection = made;
            s.prune();
            true
        });
    }

    fn cut_node(&mut self, id: NodeId, a: Point, b: Point) -> Vec<NodeId> {
        let Some(node) = self.document.node(id).cloned() else {
            return Vec::new();
        };
        let (Some(style), Some(outline)) = (node.style().cloned(), node.outline()) else {
            return Vec::new();
        };
        let to_world = self.document.world_transform(id);
        if to_world.determinant().abs() < 1e-12 {
            return Vec::new();
        }
        let back = to_world.inverse();
        let cut = Line::new(back * a, back * b);
        let open = match &node.content {
            Content::Shape {
                geometry: Geometry::Path { path },
                ..
            } => path.subpaths.iter().any(|s| !s.closed).then_some(path),
            _ => None,
        };
        let parts: Vec<Path> = if let Some(path) = open {
            cut_open(path, cut).unwrap_or_default()
        } else {
            // Only a stroke that goes right across a filled shape cuts it.
            let crossings: usize = outline
                .segments()
                .map(|s| s.intersect_line(cut).len())
                .sum();
            let inside = |p: Point| outline.winding(p) != 0;
            if crossings < 2 || inside(cut.p0) || inside(cut.p1) {
                return Vec::new();
            }
            let bounds = outline.bounding_box().union_pt(cut.p0).union_pt(cut.p1);
            let side = half_plane(
                cut.p0,
                cut.p1,
                (bounds.width() + bounds.height()) * 2.0 + 10.0,
            );
            let both =
                [BoolOp::Intersect, BoolOp::Subtract].map(|op| combine_paths(&outline, &side, op));
            both.iter()
                .flat_map(pieces)
                .map(|p| Path::from_bez(&p))
                .collect()
        };
        if parts.len() < 2 {
            return Vec::new();
        }
        let parent = self.document.parent_of(id);
        let index = self
            .document
            .children(parent)
            .iter()
            .position(|n| n.id == id)
            .unwrap_or(0);
        self.document.remove(id);
        parts
            .into_iter()
            .enumerate()
            .map(|(k, path)| {
                let mut piece: Node = node.clone();
                piece.id = self.document.take_id();
                piece.content = Content::shape(Geometry::Path { path }, style.clone());
                let new = piece.id;
                self.document
                    .insert(parent, Some(index + k), Arc::new(piece));
                new
            })
            .collect()
    }

    /// Joins the selected open paths end to end, nearest ends first; a single open path is closed.
    pub(crate) fn join(&mut self) {
        self.edit("Join", |s| {
            let mut runs: Vec<Vec<Anchor>> = Vec::new();
            let mut used = Vec::new();
            for id in s.ordered() {
                let to_world = s.document.world_transform(id);
                let Some(Content::Shape {
                    geometry: Geometry::Path { path },
                    ..
                }) = s.document.node(id).map(|n| &n.content)
                else {
                    continue;
                };
                if path.subpaths.iter().any(|p| p.closed) {
                    continue;
                }
                let mut path = path.clone();
                path.map(|p| to_world * p);
                runs.extend(path.subpaths.into_iter().map(|p| p.anchors));
                used.push(id);
            }
            let (Some(&keep), false) = (used.first(), runs.is_empty()) else {
                return false;
            };
            let closing = runs.len() == 1;
            let mut joined = runs.remove(0);
            let flip = |run: &mut Vec<Anchor>| {
                run.reverse();
                run.iter_mut()
                    .for_each(|a| std::mem::swap(&mut a.handle_in, &mut a.handle_out));
            };
            while !runs.is_empty() {
                // Which run has an end nearest to one of ours, and which ends those are.
                let ends = |r: &[Anchor]| [r[0].point, r[r.len() - 1].point];
                let ours = ends(&joined);
                let best = runs
                    .iter()
                    .enumerate()
                    .flat_map(|(i, r)| {
                        let theirs = ends(r);
                        [(0, 0), (0, 1), (1, 0), (1, 1)]
                            .map(|(m, t)| (ours[m].distance(theirs[t]), i, m, t))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                let Some((distance, i, mine, theirs)) = best else {
                    break;
                };
                let mut run = runs.remove(i);
                if mine == 0 {
                    flip(&mut joined);
                }
                if theirs == 1 {
                    flip(&mut run);
                }
                if distance < 0.5 {
                    // The two ends become one point.
                    let first = run.remove(0);
                    if let Some(last) = joined.last_mut() {
                        last.handle_out = last.point + (first.handle_out - first.point);
                        last.smooth = false;
                    }
                }
                joined.append(&mut run);
            }
            let mut closed = false;
            if closing && joined.len() > 2 {
                closed = true;
            }
            let back = s.document.world_transform(keep).inverse();
            let mut path = Path {
                subpaths: vec![SubPath {
                    anchors: joined,
                    closed,
                }],
            };
            path.map(|p| back * p);
            s.document.update(keep, |n| {
                if let Content::Shape { geometry, .. } = &mut n.content {
                    *geometry = Geometry::Path { path };
                }
            });
            for &id in &used[1..] {
                s.document.remove(id);
            }
            s.selection = vec![keep];
            true
        });
    }

    /// Slants the selection about its middle by angles in degrees.
    pub(crate) fn skew(&mut self, x: f64, y: f64) {
        self.edit("Skew", |s| {
            let Some(middle) = s.selection_bounds().map(|b| b.center()) else {
                return false;
            };
            let tan = |d: f64| d.clamp(-80.0, 80.0).to_radians().tan();
            let by = Affine::translate(middle.to_vec2())
                * Affine::skew(tan(x), tan(y))
                * Affine::translate(-middle.to_vec2());
            for id in s.selection.clone() {
                crate::transform::apply_world(&mut s.document, id, by);
            }
            x != 0.0 || y != 0.0
        });
    }
}
