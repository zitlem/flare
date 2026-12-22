//! A test scene of mixed shapes.

use crate::{Color, Content, Document, Geometry, GradientStop, Paint, Path, Stroke, Style};
use kurbo::{Affine, BezPath, Point};
use std::sync::Arc;

/// Small deterministic generator, so the scene is the same every time.
struct Rng(u64);

impl Rng {
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        lo + (self.0 >> 11) as f64 / (1u64 << 53) as f64 * (hi - lo)
    }

    fn color(&mut self, alpha: u8) -> Color {
        let mut part = || self.range(30.0, 235.0) as u8;
        Color([part(), part(), part(), alpha])
    }
}

fn blob(rng: &mut Rng, r: f64) -> Path {
    let step = std::f64::consts::TAU / 6.0;
    let at =
        |i: f64, k: f64| Point::new(r + (i * step).cos() * r * k, r + (i * step).sin() * r * k);
    let mut bez = BezPath::new();
    bez.move_to(at(0.0, 1.0));
    for i in 0..6 {
        let i = f64::from(i);
        let (k1, k2) = (rng.range(0.4, 1.6), rng.range(0.4, 1.6));
        bez.curve_to(at(i + 0.33, k1), at(i + 0.66, k2), at(i + 1.0, 1.0));
    }
    bez.close_path();
    Path::from_bez(&bez)
}

/// A white canvas with `count` shapes.
pub fn scene(width: f64, height: f64, count: usize) -> Document {
    let mut document = Document::new(width, height);
    let canvas = document.canvas();
    let inner = canvas.inset(-canvas.width().min(canvas.height()) / 30.0);
    let layer = document.layers[0].id;
    let mut rng = Rng(0x5_EEDF_1A2E);
    let mut nodes = Vec::with_capacity(count);
    for i in 0..count {
        let c = Point::new(rng.range(inner.x0, inner.x1), rng.range(inner.y0, inner.y1));
        let r = rng.range(20.0, 110.0);
        let (name, geometry) = match i % 4 {
            0 => (
                "Rectangle",
                Geometry::Rect {
                    width: r * 2.0,
                    height: r * 1.2,
                    radius: r * 0.2,
                },
            ),
            1 => (
                "Ellipse",
                Geometry::Ellipse {
                    width: r * 2.0,
                    height: r * 2.0,
                },
            ),
            2 => (
                "Star",
                Geometry::Star {
                    width: r * 2.0,
                    height: r * 2.0,
                    points: 5,
                    inner: 0.45,
                },
            ),
            _ => (
                "Path",
                Geometry::Path {
                    path: blob(&mut rng, r),
                },
            ),
        };
        let fill = if i % 5 == 0 {
            Paint::Linear {
                from: Point::new(0.0, 0.5),
                to: Point::new(1.0, 0.5),
                stops: vec![
                    GradientStop {
                        offset: 0.0,
                        color: rng.color(255),
                    },
                    GradientStop {
                        offset: 1.0,
                        color: rng.color(160),
                    },
                ],
            }
        } else {
            Paint::solid(rng.color(if i % 3 == 0 { 160 } else { 255 }))
        };
        let stroke = (i % 2 == 0).then(|| Stroke {
            paint: Paint::solid(rng.color(255)),
            width: 3.0,
        });
        let style = Style {
            fill: Some(fill),
            stroke,
        };
        let mut node = document.new_node(name, Content::shape(geometry, style));
        node.transform = Affine::translate((c.x - r, c.y - r));
        nodes.push(Arc::new(node));
    }
    if let Some(list) = document.children_mut(Some(layer)) {
        *list = nodes;
    }
    document
}
