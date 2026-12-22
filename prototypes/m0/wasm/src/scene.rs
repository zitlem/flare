//! The test scene: editable objects (path plus style), never flattened.

use kurbo::{BezPath, Circle, Point, Rect, RoundedRect, Shape as _};

pub const WORLD_W: f64 = 4000.0;
pub const WORLD_H: f64 = 3000.0;
pub const STROKE_WIDTH: f64 = 3.0;

pub enum Fill {
    Solid([u8; 4]),
    /// Linear gradient from the left to the right edge of the bounding box.
    Linear([u8; 4], [u8; 4]),
}

pub struct Shape {
    pub path: BezPath,
    pub bounds: Rect,
    pub fill: Fill,
    pub stroke: Option<[u8; 4]>,
}

/// Small deterministic generator so every run draws the same scene.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + self.next() * (hi - lo)
    }
    fn color(&mut self, alpha: u8) -> [u8; 4] {
        let c = |r: &mut Rng| r.range(30.0, 235.0) as u8;
        [c(self), c(self), c(self), alpha]
    }
}

fn star(center: Point, r: f64) -> BezPath {
    let mut p = BezPath::new();
    for i in 0..10 {
        let a = std::f64::consts::PI * (i as f64 / 5.0 - 0.5);
        let rad = if i % 2 == 0 { r } else { r * 0.45 };
        let pt = center + (a.cos() * rad, a.sin() * rad);
        if i == 0 { p.move_to(pt) } else { p.line_to(pt) }
    }
    p.close_path();
    p
}

fn blob(rng: &mut Rng, c: Point, r: f64) -> BezPath {
    let at = |a: f64, k: f64| c + (a.cos() * r * k, a.sin() * r * k);
    let step = std::f64::consts::TAU / 6.0;
    let mut p = BezPath::new();
    p.move_to(at(0.0, 1.0));
    for i in 0..6 {
        let a = i as f64 * step;
        let k1 = rng.range(0.4, 1.6);
        let k2 = rng.range(0.4, 1.6);
        let end = if i == 5 {
            at(0.0, 1.0)
        } else {
            at(a + step, 1.0)
        };
        p.curve_to(at(a + step * 0.33, k1), at(a + step * 0.66, k2), end);
    }
    p.close_path();
    p
}

pub fn build(count: usize) -> Vec<Shape> {
    let mut rng = Rng(0x5EED_F1A2E);
    (0..count)
        .map(|i| {
            let c = Point::new(
                rng.range(100.0, WORLD_W - 100.0),
                rng.range(100.0, WORLD_H - 100.0),
            );
            let r = rng.range(20.0, 110.0);
            let path = match i % 4 {
                0 => RoundedRect::new(c.x - r, c.y - r * 0.6, c.x + r, c.y + r * 0.6, r * 0.2)
                    .to_path(0.05),
                1 => Circle::new(c, r).to_path(0.05),
                2 => star(c, r),
                _ => blob(&mut rng, c, r),
            };
            let fill = if i % 5 == 0 {
                Fill::Linear(rng.color(255), rng.color(160))
            } else {
                let a = if i % 3 == 0 { 160 } else { 255 };
                Fill::Solid(rng.color(a))
            };
            let stroke = (i % 2 == 0).then(|| rng.color(255));
            let bounds = path
                .bounding_box()
                .inflate(STROKE_WIDTH * 2.0, STROKE_WIDTH * 2.0);
            Shape {
                path,
                bounds,
                fill,
                stroke,
            }
        })
        .collect()
}
