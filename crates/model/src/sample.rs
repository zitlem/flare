//! A test scene to look at until the drawing tools exist (milestone 2).

use crate::{Color, Document, Fill, Object, Stroke};
use kurbo::{BezPath, Circle, Point, Rect, RoundedRect, Shape as _};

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

fn star(center: Point, r: f64) -> BezPath {
    let mut path = BezPath::new();
    for i in 0..10 {
        let a = std::f64::consts::PI * (f64::from(i) / 5.0 - 0.5);
        let radius = if i % 2 == 0 { r } else { r * 0.45 };
        let point = center + (a.cos() * radius, a.sin() * radius);
        if i == 0 {
            path.move_to(point);
        } else {
            path.line_to(point);
        }
    }
    path.close_path();
    path
}

fn blob(rng: &mut Rng, center: Point, r: f64) -> BezPath {
    let step = std::f64::consts::TAU / 6.0;
    let at = |i: f64, k: f64| center + ((i * step).cos() * r * k, (i * step).sin() * r * k);
    let mut path = BezPath::new();
    path.move_to(at(0.0, 1.0));
    for i in 0..6 {
        let i = f64::from(i);
        let (k1, k2) = (rng.range(0.4, 1.6), rng.range(0.4, 1.6));
        path.curve_to(at(i + 0.33, k1), at(i + 0.66, k2), at(i + 1.0, 1.0));
    }
    path.close_path();
    path
}

/// A white canvas with `count` mixed shapes.
pub fn scene(width: f64, height: f64, count: usize) -> Document {
    let mut document = Document::new(width, height);
    let canvas = document.canvas();
    let inner = canvas.inset(-canvas.width().min(canvas.height()) / 30.0);
    let mut rng = Rng(0x5_EEDF_1A2E);
    for i in 0..count {
        let c = Point::new(rng.range(inner.x0, inner.x1), rng.range(inner.y0, inner.y1));
        let r = rng.range(20.0, 110.0);
        let path = match i % 4 {
            0 => {
                let rect = Rect::new(c.x - r, c.y - r * 0.6, c.x + r, c.y + r * 0.6);
                RoundedRect::from_rect(rect, r * 0.2).to_path(0.05)
            }
            1 => Circle::new(c, r).to_path(0.05),
            2 => star(c, r),
            _ => blob(&mut rng, c, r),
        };
        let fill = if i % 5 == 0 {
            Fill::Linear(rng.color(255), rng.color(160))
        } else {
            Fill::Solid(rng.color(if i % 3 == 0 { 160 } else { 255 }))
        };
        let stroke = (i % 2 == 0).then(|| Stroke {
            color: rng.color(255),
            width: 3.0,
        });
        document.push(Object::new(path, Some(fill), stroke));
    }
    document
}
