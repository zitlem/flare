//! Shapes, kept as their settings rather than as drawn outlines, so they stay editable.

use kurbo::{BezPath, PathEl, Point, Rect, RoundedRect, Shape as _, Size};
use serde::{Deserialize, Serialize};

/// A point on a path with its two curve handles. A handle equal to the point is retracted.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Anchor {
    /// The point itself.
    pub point: Point,
    /// Handle of the segment arriving here.
    pub handle_in: Point,
    /// Handle of the segment leaving here.
    pub handle_out: Point,
    /// Moving one handle keeps the other in line with it.
    pub smooth: bool,
}

impl Anchor {
    /// A sharp point without handles.
    pub fn corner(point: Point) -> Self {
        Anchor {
            point,
            handle_in: point,
            handle_out: point,
            smooth: false,
        }
    }

    fn map(&mut self, f: impl Fn(Point) -> Point) {
        self.point = f(self.point);
        self.handle_in = f(self.handle_in);
        self.handle_out = f(self.handle_out);
    }
}

/// One connected run of anchors.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SubPath {
    /// The points in order.
    pub anchors: Vec<Anchor>,
    /// The last point joins the first.
    pub closed: bool,
}

/// An editable path.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Path {
    /// The separate runs.
    pub subpaths: Vec<SubPath>,
}

impl Path {
    /// One run of anchors.
    pub fn single(anchors: Vec<Anchor>, closed: bool) -> Self {
        Path {
            subpaths: vec![SubPath { anchors, closed }],
        }
    }

    /// Converts any outline into anchors and handles.
    pub fn from_bez(bez: &BezPath) -> Self {
        let mut subpaths = Vec::new();
        let mut run = SubPath::default();
        let finish = |run: &mut SubPath, subpaths: &mut Vec<SubPath>| {
            if !run.anchors.is_empty() {
                subpaths.push(std::mem::take(run));
            }
        };
        for element in bez.elements() {
            match *element {
                PathEl::MoveTo(p) => {
                    finish(&mut run, &mut subpaths);
                    run.anchors.push(Anchor::corner(p));
                }
                PathEl::LineTo(p) => run.anchors.push(Anchor::corner(p)),
                PathEl::QuadTo(c, p) => {
                    let mut end = Anchor::corner(p);
                    if let Some(last) = run.anchors.last_mut() {
                        last.handle_out = last.point + (c - last.point) * (2.0 / 3.0);
                        end.handle_in = p + (c - p) * (2.0 / 3.0);
                    }
                    run.anchors.push(end);
                }
                PathEl::CurveTo(a, b, p) => {
                    if let Some(last) = run.anchors.last_mut() {
                        last.handle_out = a;
                    }
                    run.anchors.push(Anchor {
                        handle_in: b,
                        ..Anchor::corner(p)
                    });
                }
                PathEl::ClosePath => {
                    run.closed = true;
                    // A closing segment that returns to the start is the same anchor.
                    if run.anchors.len() > 1 {
                        let (first, last) = (run.anchors[0], run.anchors[run.anchors.len() - 1]);
                        if first.point.distance(last.point) < 1e-6 {
                            run.anchors[0].handle_in = last.handle_in;
                            run.anchors.pop();
                        }
                    }
                    finish(&mut run, &mut subpaths);
                }
            }
        }
        finish(&mut run, &mut subpaths);
        for sub in &mut subpaths {
            for a in &mut sub.anchors {
                let (i, o) = (a.handle_in - a.point, a.handle_out - a.point);
                a.smooth = i.hypot() > 1e-6
                    && o.hypot() > 1e-6
                    && i.cross(o).abs() < 1e-3 * i.hypot() * o.hypot()
                    && i.dot(o) < 0.0;
            }
        }
        Path { subpaths }
    }

    /// The outline to draw.
    pub fn to_bez(&self) -> BezPath {
        let mut bez = BezPath::new();
        for sub in &self.subpaths {
            let Some(first) = sub.anchors.first() else {
                continue;
            };
            bez.move_to(first.point);
            let segment = |bez: &mut BezPath, a: &Anchor, b: &Anchor| {
                if a.handle_out == a.point && b.handle_in == b.point {
                    bez.line_to(b.point);
                } else {
                    bez.curve_to(a.handle_out, b.handle_in, b.point);
                }
            };
            for pair in sub.anchors.windows(2) {
                segment(&mut bez, &pair[0], &pair[1]);
            }
            if sub.closed && sub.anchors.len() > 1 {
                segment(&mut bez, &sub.anchors[sub.anchors.len() - 1], first);
                bez.close_path();
            }
        }
        bez
    }

    /// Moves every point and handle.
    pub fn map(&mut self, f: impl Fn(Point) -> Point) {
        for sub in &mut self.subpaths {
            for a in &mut sub.anchors {
                a.map(&f);
            }
        }
    }
}

/// What an object's outline is made of. All kinds but `Path` fit the box from the origin to
/// their width and height.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Geometry {
    /// A rectangle whose corner radius can be changed at any time.
    Rect {
        /// Width.
        width: f64,
        /// Height.
        height: f64,
        /// Corner radius.
        radius: f64,
    },
    /// An ellipse.
    Ellipse {
        /// Width.
        width: f64,
        /// Height.
        height: f64,
    },
    /// A regular polygon.
    Polygon {
        /// Width.
        width: f64,
        /// Height.
        height: f64,
        /// Number of sides, 3 or more.
        sides: u32,
    },
    /// A star.
    Star {
        /// Width.
        width: f64,
        /// Height.
        height: f64,
        /// Number of points, 3 or more.
        points: u32,
        /// Inner radius as a fraction of the outer one.
        inner: f64,
    },
    /// An Auto Shape, with its handle settings.
    Auto {
        /// Which one.
        shape: crate::AutoShape,
        /// Width.
        width: f64,
        /// Height.
        height: f64,
        /// Its settings.
        p: [f64; 4],
    },
    /// A free path, including lines and brush strokes.
    Path {
        /// Its anchors.
        path: Path,
    },
}

const TOLERANCE: f64 = 0.05;

/// Four curves, so that editing the points of an ellipse starts from four anchors.
fn ellipse(width: f64, height: f64) -> BezPath {
    let (rx, ry) = (width / 2.0, height / 2.0);
    let k = 4.0 / 3.0 * (std::f64::consts::SQRT_2 - 1.0);
    let mut bez = BezPath::new();
    bez.move_to((width, ry));
    bez.curve_to((width, ry + ry * k), (rx + rx * k, height), (rx, height));
    bez.curve_to((rx - rx * k, height), (0.0, ry + ry * k), (0.0, ry));
    bez.curve_to((0.0, ry - ry * k), (rx - rx * k, 0.0), (rx, 0.0));
    bez.curve_to((rx + rx * k, 0.0), (width, ry - ry * k), (width, ry));
    bez.close_path();
    bez
}

fn ring(width: f64, height: f64, count: u32, radius: impl Fn(u32) -> f64) -> BezPath {
    let count = count.clamp(3, 720);
    let mut bez = BezPath::new();
    for i in 0..count {
        let a =
            std::f64::consts::TAU * f64::from(i) / f64::from(count) - std::f64::consts::FRAC_PI_2;
        let r = radius(i);
        let p = Point::new(
            width / 2.0 * (1.0 + a.cos() * r),
            height / 2.0 * (1.0 + a.sin() * r),
        );
        if i == 0 {
            bez.move_to(p);
        } else {
            bez.line_to(p);
        }
    }
    bez.close_path();
    bez
}

impl Geometry {
    /// The outline to draw.
    pub fn outline(&self) -> BezPath {
        match *self {
            Geometry::Rect {
                width,
                height,
                radius,
            } => {
                let rect = Rect::new(0.0, 0.0, width, height);
                if radius > 0.0 {
                    RoundedRect::from_rect(rect, radius.min(width / 2.0).min(height / 2.0))
                        .to_path(TOLERANCE)
                } else {
                    rect.to_path(TOLERANCE)
                }
            }
            Geometry::Ellipse { width, height } => ellipse(width, height),
            Geometry::Polygon {
                width,
                height,
                sides,
            } => ring(width, height, sides, |_| 1.0),
            Geometry::Star {
                width,
                height,
                points,
                inner,
            } => ring(width, height, points.clamp(3, 360) * 2, |i| {
                if i % 2 == 0 {
                    1.0
                } else {
                    inner.clamp(0.01, 1.0)
                }
            }),
            Geometry::Auto {
                shape,
                width,
                height,
                p,
            } => shape.outline(width, height, p),
            Geometry::Path { ref path } => path.to_bez(),
        }
    }

    /// The box the geometry fills, in its own coordinates.
    pub fn local_box(&self) -> Rect {
        match *self {
            Geometry::Rect { width, height, .. }
            | Geometry::Ellipse { width, height }
            | Geometry::Polygon { width, height, .. }
            | Geometry::Star { width, height, .. }
            | Geometry::Auto { width, height, .. } => Rect::new(0.0, 0.0, width, height),
            Geometry::Path { ref path } => path.to_bez().bounding_box(),
        }
    }

    /// Stretches the outline about the node's origin, corner radius included.
    pub fn scale(&mut self, kx: f64, ky: f64) {
        match self {
            Geometry::Rect {
                width,
                height,
                radius,
            } => {
                *width *= kx;
                *height *= ky;
                *radius *= (kx * ky).sqrt();
            }
            Geometry::Ellipse { width, height }
            | Geometry::Polygon { width, height, .. }
            | Geometry::Star { width, height, .. }
            | Geometry::Auto { width, height, .. } => {
                *width *= kx;
                *height *= ky;
            }
            Geometry::Path { path } => path.map(|p| Point::new(p.x * kx, p.y * ky)),
        }
    }

    /// Gives the box a new size, keeping its top left corner. Corner radius stays as it is.
    pub fn resize(&mut self, size: Size) {
        let old = self.local_box();
        let new = Size::new(size.width.max(0.0), size.height.max(0.0));
        match self {
            Geometry::Rect { width, height, .. }
            | Geometry::Ellipse { width, height }
            | Geometry::Polygon { width, height, .. }
            | Geometry::Star { width, height, .. }
            | Geometry::Auto { width, height, .. } => {
                *width = new.width.max(0.01);
                *height = new.height.max(0.01);
            }
            Geometry::Path { path } => {
                // A flat side (a straight line) cannot be stretched.
                let factor = |new: f64, old: f64| if old > 1e-9 { new / old } else { 1.0 };
                let (kx, ky) = (
                    factor(new.width, old.width()),
                    factor(new.height, old.height()),
                );
                path.map(|p| {
                    Point::new(old.x0 + (p.x - old.x0) * kx, old.y0 + (p.y - old.y0) * ky)
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outlines_turn_into_anchors_and_back() {
        let circle = Geometry::Ellipse {
            width: 10.0,
            height: 10.0,
        }
        .outline();
        let path = Path::from_bez(&circle);
        assert_eq!(path.subpaths[0].anchors.len(), 4);
        assert!(path.subpaths[0].closed);
        assert!(path.subpaths[0].anchors.iter().all(|a| a.smooth));
        assert!((path.to_bez().bounding_box().width() - 10.0).abs() < 1e-6);
    }

    #[test]
    fn resizing_keeps_the_radius_and_the_corner() {
        let mut g = Geometry::Rect {
            width: 10.0,
            height: 10.0,
            radius: 3.0,
        };
        g.resize(Size::new(40.0, 20.0));
        assert_eq!(
            g,
            Geometry::Rect {
                width: 40.0,
                height: 20.0,
                radius: 3.0
            }
        );
        let line = vec![
            Anchor::corner(Point::new(1.0, 5.0)),
            Anchor::corner(Point::new(11.0, 5.0)),
        ];
        let mut g = Geometry::Path {
            path: Path::single(line, false),
        };
        g.resize(Size::new(20.0, 9.0));
        assert_eq!(g.local_box(), Rect::new(1.0, 5.0, 21.0, 5.0));
    }
}
