//! Making and changing paths: fitting freehand strokes and splitting segments.

use flare_model::kurbo::{
    Affine, CubicBez, ParamCurve as _, ParamCurveArclen as _, ParamCurveNearest as _, Point,
};
use flare_model::{Anchor, Path, SubPath};

fn distance_to_segment(p: Point, a: Point, b: Point) -> f64 {
    let ab = b - a;
    let t = if ab.hypot2() > 0.0 {
        ((p - a).dot(ab) / ab.hypot2()).clamp(0.0, 1.0)
    } else {
        0.0
    };
    p.distance(a + ab * t)
}

/// Keeps only the points needed to stay within `tolerance` of the drawn line.
fn reduce(points: &[Point], tolerance: f64) -> Vec<Point> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut spans = vec![(0, points.len() - 1)];
    while let Some((first, last)) = spans.pop() {
        let farthest = (first + 1..last)
            .map(|i| {
                (
                    i,
                    distance_to_segment(points[i], points[first], points[last]),
                )
            })
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, d)) = farthest
            && d > tolerance
        {
            keep[i] = true;
            spans.push((first, i));
            spans.push((i, last));
        }
    }
    points
        .iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(*p))
        .collect()
}

/// Turns a freehand stroke into a smooth path with few, editable anchors.
pub(crate) fn fit(points: &[Point], tolerance: f64) -> Path {
    let mut points = reduce(points, tolerance);
    let closed =
        points.len() > 3 && points[0].distance(points[points.len() - 1]) <= tolerance * 3.0;
    if closed {
        points.pop();
    }
    let n = points.len();
    let mut anchors: Vec<Anchor> = points.iter().map(|&p| Anchor::corner(p)).collect();
    for i in 0..n {
        if !closed && (i == 0 || i == n - 1) {
            continue;
        }
        let (before, here, after) = (points[(i + n - 1) % n], points[i], points[(i + 1) % n]);
        let (a, b) = (here - before, after - here);
        // A sharp turn stays a corner.
        if a.hypot() < 1e-9 || b.hypot() < 1e-9 || a.dot(b) / (a.hypot() * b.hypot()) < 0.35 {
            continue;
        }
        let along = (after - before) / (after - before).hypot();
        anchors[i].handle_in = here - along * (a.hypot() / 3.0);
        anchors[i].handle_out = here + along * (b.hypot() / 3.0);
        anchors[i].smooth = true;
    }
    Path::single(anchors, closed)
}

fn segment(sub: &SubPath, i: usize) -> CubicBez {
    let (a, b) = (sub.anchors[i], sub.anchors[(i + 1) % sub.anchors.len()]);
    CubicBez::new(a.point, a.handle_out, b.handle_in, b.point)
}

/// The segment nearest a point: subpath, segment, position along it and distance.
pub(crate) fn nearest_segment(path: &Path, p: Point) -> Option<(usize, usize, f64, f64)> {
    let mut best: Option<(usize, usize, f64, f64)> = None;
    for (s, sub) in path.subpaths.iter().enumerate() {
        let count = sub.anchors.len().saturating_sub(usize::from(!sub.closed));
        for i in 0..count {
            let near = segment(sub, i).nearest(p, 1e-6);
            let d = near.distance_sq.sqrt();
            if best.is_none_or(|b| d < b.3) {
                best = Some((s, i, near.t, d));
            }
        }
    }
    best
}

/// Adds an anchor partway along a segment without changing the outline. Returns its index.
pub(crate) fn split(path: &mut Path, s: usize, i: usize, t: f64) -> Option<usize> {
    let sub = path.subpaths.get_mut(s)?;
    let n = sub.anchors.len();
    if i >= n {
        return None;
    }
    let curve = segment(sub, i);
    let straight = curve.p1 == curve.p0 && curve.p2 == curve.p3;
    let mut middle = Anchor::corner(curve.eval(t));
    if straight {
        middle = Anchor::corner(curve.p0.lerp(curve.p3, t));
    } else {
        let (first, second) = (curve.subsegment(0.0..t), curve.subsegment(t..1.0));
        sub.anchors[i].handle_out = first.p1;
        sub.anchors[(i + 1) % n].handle_in = second.p2;
        middle.handle_in = first.p2;
        middle.handle_out = second.p1;
        middle.smooth = true;
    }
    sub.anchors.insert(i + 1, middle);
    Some(i + 1)
}

/// Adds anchors, without changing the outline, so that every segment passing within
/// `radius` of `at` is no longer than half of it.
pub(crate) fn refine(path: &mut Path, to_world: Affine, at: Point, radius: f64) {
    const MOST: usize = 400;
    let limit = (radius / 2.0).max(1.0);
    for s in 0..path.subpaths.len() {
        let mut i = 0;
        let mut added = 0;
        loop {
            let sub = &path.subpaths[s];
            let count = sub.anchors.len().saturating_sub(usize::from(!sub.closed));
            if i >= count {
                break;
            }
            let curve = to_world * segment(sub, i);
            let near = curve.nearest(at, 0.1).distance_sq <= radius * radius;
            if near && added < MOST && curve.arclen(0.1) > limit {
                split(path, s, i, 0.5);
                added += 1;
            } else {
                i += 1;
            }
        }
    }
}

/// Switches an anchor between a sharp corner and a smooth curve.
pub(crate) fn toggle_smooth(path: &mut Path, s: usize, i: usize) {
    let Some(sub) = path.subpaths.get_mut(s) else {
        return;
    };
    let n = sub.anchors.len();
    if i >= n {
        return;
    }
    let point = sub.anchors[i].point;
    let has_handles = sub.anchors[i].handle_in != point || sub.anchors[i].handle_out != point;
    if has_handles {
        sub.anchors[i] = Anchor::corner(point);
        return;
    }
    let before = if i > 0 || sub.closed {
        sub.anchors[(i + n - 1) % n].point
    } else {
        point
    };
    let after = if i + 1 < n || sub.closed {
        sub.anchors[(i + 1) % n].point
    } else {
        point
    };
    let along = after - before;
    if along.hypot() < 1e-9 {
        return;
    }
    let along = along / along.hypot();
    sub.anchors[i].handle_in = point - along * (point.distance(before) / 3.0);
    sub.anchors[i].handle_out = point + along * (point.distance(after) / 3.0);
    sub.anchors[i].smooth = true;
}
