//! Auto Shapes: shapes drawn from a few settings, which are changed by dragging handles on the
//! canvas. Every setting is a fraction, so a shape keeps its proportions when resized.

use kurbo::{BezPath, Ellipse, Point, Rect, RoundedRect, Shape as _};
use serde::{Deserialize, Serialize};
use std::f64::consts::{PI, TAU};

/// Which Auto Shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub enum AutoShape {
    #[default]
    Arrow,
    DoubleArrow,
    BentArrow,
    Callout,
    RoundCallout,
    Rounded,
    Beveled,
    Chamfer,
    Tab,
    Donut,
    Pie,
    LShape,
    SmartPolygon,
    Spiral,
    Connector,
    Measure,
}

impl AutoShape {
    /// Lines, which have nothing to fill.
    pub fn is_open(self) -> bool {
        matches!(
            self,
            AutoShape::Spiral | AutoShape::Connector | AutoShape::Measure
        )
    }

    /// The settings a new shape starts with.
    pub fn start(self) -> [f64; 4] {
        match self {
            AutoShape::Arrow => [0.35, 0.5, 0.0, 0.0],
            AutoShape::DoubleArrow => [0.25, 0.45, 0.0, 0.0],
            AutoShape::BentArrow => [0.25, 0.35, 0.0, 0.0],
            AutoShape::Callout | AutoShape::RoundCallout => [0.72, 0.15, 0.0, 0.0],
            AutoShape::Rounded | AutoShape::Chamfer => [0.2, 0.0, 0.0, 0.0],
            AutoShape::Beveled => [0.2, 0.0, 0.0, 0.0],
            AutoShape::Tab => [0.15, 0.2, 0.0, 0.0],
            AutoShape::Donut => [0.5, 0.0, 0.0, 0.0],
            AutoShape::Pie => [0.0, 0.75, 0.0, 0.0],
            AutoShape::LShape => [0.35, 0.35, 0.0, 0.0],
            AutoShape::SmartPolygon => [6.0, 0.0, 0.0, 0.0],
            AutoShape::Spiral => [3.0, 0.0, 0.0, 0.0],
            AutoShape::Connector => [0.5, 0.0, 0.0, 0.0],
            AutoShape::Measure => [0.5, 0.0, 0.0, 0.0],
        }
    }

    /// Keeps the settings within what makes a shape.
    pub fn usable(self, p: [f64; 4]) -> [f64; 4] {
        let start = self.start();
        let mut p: [f64; 4] =
            std::array::from_fn(|i| if p[i].is_finite() { p[i] } else { start[i] });
        match self {
            AutoShape::SmartPolygon => {
                p[0] = p[0].round().clamp(3.0, 60.0);
                p[1] = p[1].clamp(0.0, 0.95);
            }
            AutoShape::Spiral => {
                p[0] = p[0].clamp(0.5, 20.0);
                p[1] = p[1].clamp(0.0, 0.9);
            }
            AutoShape::DoubleArrow => {
                p[0] = p[0].clamp(0.0, 0.5);
                p[1] = p[1].clamp(0.0, 1.0);
            }
            AutoShape::Rounded | AutoShape::Beveled | AutoShape::Chamfer => {
                p[0] = p[0].clamp(0.0, 0.5);
            }
            _ => p = p.map(|v| v.clamp(0.0, 1.0)),
        }
        p
    }

    /// The outline within a box from the origin to `w`, `h`.
    pub fn outline(self, w: f64, h: f64, p: [f64; 4]) -> BezPath {
        let [a, b, c, _] = self.usable(p);
        let side = w.min(h);
        let polygon = |points: &[(f64, f64)]| {
            let mut path = BezPath::new();
            for (i, &q) in points.iter().enumerate() {
                if i == 0 {
                    path.move_to(q);
                } else {
                    path.line_to(q);
                }
            }
            path.close_path();
            path
        };
        let oval = |k: f64| Ellipse::new((w / 2.0, h / 2.0), (w / 2.0 * k, h / 2.0 * k), 0.0);
        match self {
            AutoShape::Arrow => {
                let (neck, edge) = (w * (1.0 - a), h * (1.0 - b) / 2.0);
                polygon(&[
                    (0.0, edge),
                    (neck, edge),
                    (neck, 0.0),
                    (w, h / 2.0),
                    (neck, h),
                    (neck, h - edge),
                    (0.0, h - edge),
                ])
            }
            AutoShape::DoubleArrow => {
                let (head, edge) = (w * a, h * (1.0 - b) / 2.0);
                polygon(&[
                    (0.0, h / 2.0),
                    (head, 0.0),
                    (head, edge),
                    (w - head, edge),
                    (w - head, 0.0),
                    (w, h / 2.0),
                    (w - head, h),
                    (w - head, h - edge),
                    (head, h - edge),
                    (head, h),
                ])
            }
            AutoShape::BentArrow => {
                // Up from the bottom left, then right to the head.
                let thick = side * a.max(0.02);
                let head = side * b;
                let wing = (head - thick / 2.0).max(0.0);
                let neck = (w - head).max(thick);
                let middle = wing + thick / 2.0;
                polygon(&[
                    (0.0, h),
                    (0.0, middle - thick / 2.0),
                    (neck, middle - thick / 2.0),
                    (neck, 0.0),
                    (w, middle),
                    (neck, middle * 2.0),
                    (neck, middle + thick / 2.0),
                    (thick, middle + thick / 2.0),
                    (thick, h),
                ])
            }
            AutoShape::Callout => {
                let body = h * a.max(0.05);
                polygon(&[
                    (0.0, 0.0),
                    (w, 0.0),
                    (w, body),
                    (w * 0.45, body),
                    (w * b, h),
                    (w * 0.25, body),
                    (0.0, body),
                ])
            }
            AutoShape::RoundCallout => {
                let body = h * a.max(0.05);
                let (cx, cy) = (w / 2.0, body / 2.0);
                let on = |angle: f64| {
                    Point::new(cx + angle.cos() * w / 2.0, cy + angle.sin() * body / 2.0)
                };
                // All of the oval but the stretch where the tail leaves it.
                let (from, to) = (PI * 0.72, PI * 0.56);
                let arc = kurbo::Arc::new(
                    (cx, cy),
                    (w / 2.0, body / 2.0),
                    from,
                    TAU - (from - to),
                    0.0,
                );
                let mut path = BezPath::new();
                path.move_to(on(from));
                arc.to_cubic_beziers(0.05, |a, b, c| path.curve_to(a, b, c));
                path.line_to((w * b, h));
                path.close_path();
                path
            }
            AutoShape::Rounded => {
                RoundedRect::from_rect(Rect::new(0.0, 0.0, w, h), side * a).to_path(0.05)
            }
            AutoShape::Beveled => {
                let k = side * a;
                polygon(&[
                    (k, 0.0),
                    (w - k, 0.0),
                    (w, k),
                    (w, h - k),
                    (w - k, h),
                    (k, h),
                    (0.0, h - k),
                    (0.0, k),
                ])
            }
            AutoShape::Chamfer => {
                // Corners scooped out by quarter circles.
                let k = side * a;
                let round = 0.552_284_75 * k;
                let mut path = BezPath::new();
                path.move_to((k, 0.0));
                path.line_to((w - k, 0.0));
                path.curve_to((w - k, round), (w - round, k), (w, k));
                path.line_to((w, h - k));
                path.curve_to((w - round, h - k), (w - k, h - round), (w - k, h));
                path.line_to((k, h));
                path.curve_to((k, h - round), (round, h - k), (0.0, h - k));
                path.line_to((0.0, k));
                path.curve_to((round, k), (k, round), (k, 0.0));
                path.close_path();
                path
            }
            AutoShape::Tab => {
                let slant = w * a.min(0.45);
                let r = (h * b).min((w - slant * 2.0).max(0.0) / 2.0);
                // How far along the slant the corner's rounding starts.
                let length = slant.hypot(h).max(1e-9);
                let (dx, dy) = (slant / length * r, h / length * r);
                let mut path = BezPath::new();
                path.move_to((0.0, h));
                path.line_to((slant - dx, dy));
                path.quad_to((slant, 0.0), (slant + r, 0.0));
                path.line_to((w - slant - r, 0.0));
                path.quad_to((w - slant, 0.0), (w - slant + dx, dy));
                path.line_to((w, h));
                path.close_path();
                path
            }
            AutoShape::Donut => {
                let mut path = oval(1.0).to_path(0.05);
                if a > 0.0 {
                    path.extend(oval(a.min(0.99)).to_path(0.05).reverse_subpaths().iter());
                }
                path
            }
            AutoShape::Pie => {
                let start = a * TAU;
                let mut sweep = (b - a).rem_euclid(1.0) * TAU;
                if sweep < 1e-9 {
                    sweep = TAU;
                }
                let center = Point::new(w / 2.0, h / 2.0);
                let at = |angle: f64, k: f64| {
                    center + kurbo::Vec2::new(angle.cos() * w / 2.0 * k, angle.sin() * h / 2.0 * k)
                };
                let inner = c.min(0.99);
                let arc = |path: &mut BezPath, from: f64, sweep: f64, k: f64| {
                    kurbo::Arc::new(center, (w / 2.0 * k, h / 2.0 * k), from, sweep, 0.0)
                        .to_cubic_beziers(0.05, |a, b, c| path.curve_to(a, b, c));
                };
                let mut path = BezPath::new();
                path.move_to(at(start, 1.0));
                arc(&mut path, start, sweep, 1.0);
                if inner > 0.0 {
                    path.line_to(at(start + sweep, inner));
                    arc(&mut path, start + sweep, -sweep, inner);
                } else if sweep < TAU - 1e-9 {
                    path.line_to(center);
                }
                path.close_path();
                path
            }
            AutoShape::LShape => {
                let (x, y) = (w * a.max(0.02), h * (1.0 - b.max(0.02)));
                polygon(&[(0.0, 0.0), (x, 0.0), (x, y), (w, y), (w, h), (0.0, h)])
            }
            AutoShape::SmartPolygon => {
                let sides = a as u32;
                let corners = |k: f64| -> Vec<(f64, f64)> {
                    (0..sides)
                        .map(|i| {
                            let angle = TAU * f64::from(i) / f64::from(sides) - PI / 2.0;
                            (
                                w / 2.0 * (1.0 + angle.cos() * k),
                                h / 2.0 * (1.0 + angle.sin() * k),
                            )
                        })
                        .collect()
                };
                let mut path = polygon(&corners(1.0));
                if b > 0.0 {
                    let mut hole = corners(b);
                    hole.reverse();
                    path.extend(polygon(&hole).iter());
                }
                path
            }
            AutoShape::Spiral => {
                let turns = a;
                let steps = (turns * 48.0).ceil() as u32;
                let mut path = BezPath::new();
                for i in 0..=steps {
                    let t = f64::from(i) / f64::from(steps);
                    let angle = t * turns * TAU - PI / 2.0;
                    let k = b + (1.0 - b) * t;
                    let q = (
                        w / 2.0 * (1.0 + angle.cos() * k),
                        h / 2.0 * (1.0 + angle.sin() * k),
                    );
                    if i == 0 {
                        path.move_to(q);
                    } else {
                        path.line_to(q);
                    }
                }
                path
            }
            AutoShape::Connector => {
                let x = w * a;
                let mut path = BezPath::new();
                path.move_to((0.0, 0.0));
                path.line_to((x, 0.0));
                path.line_to((x, h));
                path.line_to((w, h));
                path
            }
            AutoShape::Measure => {
                // A dimension line with a tick at each end.
                let y = h * a;
                let mut path = BezPath::new();
                path.move_to((0.0, 0.0));
                path.line_to((0.0, h));
                path.move_to((w, 0.0));
                path.line_to((w, h));
                path.move_to((0.0, y));
                path.line_to((w, y));
                path
            }
        }
    }

    /// Where the handles are.
    pub fn handles(self, w: f64, h: f64, p: [f64; 4]) -> Vec<Point> {
        let [a, b, c, _] = self.usable(p);
        let side = w.min(h);
        let at = |x: f64, y: f64| Point::new(x, y);
        let round = |angle: f64, k: f64| {
            at(
                w / 2.0 * (1.0 + angle.cos() * k),
                h / 2.0 * (1.0 + angle.sin() * k),
            )
        };
        match self {
            AutoShape::Arrow => vec![
                at(w * (1.0 - a), 0.0),
                at(w * (1.0 - a) / 2.0, h * (1.0 - b) / 2.0),
            ],
            AutoShape::DoubleArrow => vec![at(w * a, 0.0), at(w / 2.0, h * (1.0 - b) / 2.0)],
            AutoShape::BentArrow => vec![at(side * a, h), at((w - side * b).max(side * a), 0.0)],
            AutoShape::Callout | AutoShape::RoundCallout => {
                vec![at(w, h * a), at(w * b, h)]
            }
            AutoShape::Rounded | AutoShape::Beveled | AutoShape::Chamfer => vec![at(side * a, 0.0)],
            AutoShape::Tab => vec![at(w * a.min(0.45), h / 2.0), at(w / 2.0, h * b)],
            AutoShape::Donut => vec![round(0.0, a)],
            AutoShape::Pie => vec![round(a * TAU, 1.0), round(b * TAU, 1.0), round(PI, c)],
            AutoShape::LShape => vec![at(w * a, 0.0), at(w, h * (1.0 - b))],
            AutoShape::SmartPolygon => vec![round(-PI / 2.0, b)],
            AutoShape::Spiral => vec![round(PI / 2.0, b)],
            AutoShape::Connector => vec![at(w * a, h / 2.0)],
            AutoShape::Measure => vec![at(w / 2.0, h * a)],
        }
    }

    /// Moves a handle to a point and returns the new settings.
    pub fn drag(self, handle: usize, to: Point, w: f64, h: f64, p: [f64; 4]) -> [f64; 4] {
        let mut p = self.usable(p);
        let (w, h) = (w.max(1e-9), h.max(1e-9));
        let side = w.min(h);
        let (x, y) = (to.x / w, to.y / h);
        // From the middle of the box, as fractions of its half sides.
        let out = Point::new(x * 2.0 - 1.0, y * 2.0 - 1.0);
        let distance = out.to_vec2().hypot();
        let turn = (out.y.atan2(out.x) / TAU).rem_euclid(1.0);
        match (self, handle) {
            (AutoShape::Arrow, 0) => p[0] = 1.0 - x,
            (AutoShape::Arrow | AutoShape::DoubleArrow, 1) => p[1] = 1.0 - y * 2.0,
            (AutoShape::DoubleArrow, 0) => p[0] = x,
            (AutoShape::BentArrow, 0) => p[0] = to.x / side,
            (AutoShape::BentArrow, 1) => p[1] = (w - to.x) / side,
            (AutoShape::Callout | AutoShape::RoundCallout, 0) => p[0] = y,
            (AutoShape::Callout | AutoShape::RoundCallout, 1) => p[1] = x,
            (AutoShape::Rounded | AutoShape::Beveled | AutoShape::Chamfer, _) => {
                p[0] = to.x / side;
            }
            (AutoShape::Tab, 0) => p[0] = x.min(0.45),
            (AutoShape::Tab, 1) => p[1] = y,
            (AutoShape::Donut | AutoShape::SmartPolygon, _) => {
                p[if self == AutoShape::Donut { 0 } else { 1 }] = distance;
            }
            (AutoShape::Pie, 0) => p[0] = turn,
            (AutoShape::Pie, 1) => p[1] = turn,
            (AutoShape::Pie, 2) => p[2] = distance,
            (AutoShape::LShape, 0) => p[0] = x,
            (AutoShape::LShape, 1) => p[1] = 1.0 - y,
            (AutoShape::Spiral, _) => p[1] = distance,
            (AutoShape::Connector, _) => p[0] = x,
            (AutoShape::Measure, _) => p[0] = y,
            _ => {}
        }
        self.usable(p)
    }
}

/// Every Auto Shape, in the order they are offered.
pub const AUTO_SHAPES: [AutoShape; 16] = [
    AutoShape::Arrow,
    AutoShape::DoubleArrow,
    AutoShape::BentArrow,
    AutoShape::Callout,
    AutoShape::RoundCallout,
    AutoShape::Rounded,
    AutoShape::Beveled,
    AutoShape::Chamfer,
    AutoShape::Tab,
    AutoShape::Donut,
    AutoShape::Pie,
    AutoShape::LShape,
    AutoShape::SmartPolygon,
    AutoShape::Spiral,
    AutoShape::Connector,
    AutoShape::Measure,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_fits_its_box_and_its_handles_move_it() {
        for shape in AUTO_SHAPES {
            let p = shape.start();
            let outline = shape.outline(100.0, 60.0, p);
            let b = outline.bounding_box();
            let room = Rect::new(-0.5, -0.5, 100.5, 60.5);
            assert!(
                room.contains(b.origin()) && room.contains(Point::new(b.x1, b.y1)),
                "{shape:?} {b:?}"
            );
            for (i, handle) in shape.handles(100.0, 60.0, p).into_iter().enumerate() {
                // Where a handle is, it changes nothing much; elsewhere it does.
                let same = shape.drag(i, handle, 100.0, 60.0, p);
                for k in 0..4 {
                    assert!((same[k] - p[k]).abs() < 0.02, "{shape:?} {i} {same:?}");
                }
                let moved = shape.drag(i, Point::new(31.0, 17.0), 100.0, 60.0, p);
                assert_ne!(moved, p, "{shape:?} {i}");
            }
            let wild = shape.outline(100.0, 60.0, [f64::NAN, 1e9, -1e9, f64::INFINITY]);
            assert!(wild.is_finite(), "{shape:?}");
        }
    }
}
