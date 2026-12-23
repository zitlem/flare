//! Effects worked out on an object's own pixels. The object is drawn alone, changed here in the
//! order its effects are listed, and put back.

use flare_model::kurbo::{Point, Vec2};
use flare_model::{Blend, Color, Effect, StrokeAlign, TEXTURE_SIDE, Texture, Tones};

/// Straight (not premultiplied) colors from 0 to 1.
pub(crate) struct Canvas {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<[f32; 4]>,
}

/// Blurs one channel in place: three box blurs come close to a Gaussian of this spread.
fn blur_plane(plane: &mut [f32], width: usize, height: usize, sigma: f64) {
    if !(sigma > 0.05 && width > 0 && height > 0) {
        return;
    }
    let sigma = sigma.min(250.0);
    let radius = ((sigma * sigma * 4.0 + 1.0).sqrt() / 2.0 - 0.5)
        .round()
        .max(1.0) as usize;
    let mut line = Vec::new();
    let mut pass = |plane: &mut [f32], count: usize, length: usize, step: usize, next: usize| {
        for n in 0..count {
            let start = n * next;
            line.clear();
            line.extend((0..length).map(|i| plane[start + i * step]));
            let window = (radius * 2 + 1) as f32;
            // Outside the picture there is nothing.
            let at = |i: isize| {
                usize::try_from(i)
                    .ok()
                    .and_then(|i| line.get(i))
                    .copied()
                    .unwrap_or(0.0)
            };
            let r = radius as isize;
            let mut sum: f32 = (-r..=r).map(at).sum();
            for i in 0..length {
                plane[start + i * step] = sum / window;
                sum += at(i as isize + r + 1) - at(i as isize - r);
            }
        }
    };
    for _ in 0..3 {
        pass(plane, height, width, 1, width);
        pass(plane, width, height, width, 1);
    }
}

/// The value of a plane at a place between pixels; nothing outside.
fn sample(plane: &[f32], width: usize, height: usize, x: f64, y: f64) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = ((x - x0) as f32, (y - y0) as f32);
    let at = |x: f64, y: f64| {
        if x >= 0.0 && y >= 0.0 && x < width as f64 && y < height as f64 {
            plane[y as usize * width + x as usize]
        } else {
            0.0
        }
    };
    let top = at(x0, y0) * (1.0 - fx) + at(x0 + 1.0, y0) * fx;
    let bottom = at(x0, y0 + 1.0) * (1.0 - fx) + at(x0 + 1.0, y0 + 1.0) * fx;
    top * (1.0 - fy) + bottom * fy
}

fn over(top: [f32; 4], under: [f32; 4]) -> [f32; 4] {
    let a = top[3] + under[3] * (1.0 - top[3]);
    if a <= 0.0 {
        return [0.0; 4];
    }
    let mix = |k: usize| (top[k] * top[3] + under[k] * under[3] * (1.0 - top[3])) / a;
    [mix(0), mix(1), mix(2), a]
}

fn parts(color: Color) -> [f32; 4] {
    color.0.map(|c| f32::from(c) / 255.0)
}

fn luma(p: [f32; 4]) -> f32 {
    0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2]
}

/// Hue (0 to 1), saturation and lightness.
fn to_hsl([r, g, b, _]: [f32; 4]) -> [f32; 3] {
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let l = (most + least) / 2.0;
    let d = most - least;
    if d <= 0.0 {
        return [0.0, 0.0, l];
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-6);
    let h = if most == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if most == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h / 6.0, s.min(1.0), l]
}

fn from_hsl([h, s, l]: [f32; 3], a: f32) -> [f32; 4] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let h = h.rem_euclid(1.0) * 6.0;
    let x = c * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    [r + m, g + m, b + m, a]
}

fn finite(v: f64, low: f64, high: f64) -> f64 {
    if v.is_finite() {
        v.clamp(low, high)
    } else {
        0.0
    }
}

fn level_table(tones: &Tones) -> [f32; 256] {
    let low = finite(tones.low, 0.0, 255.0);
    let high = finite(tones.high, 0.0, 255.0).max(low + 1.0);
    let gamma = if tones.gamma.is_finite() {
        tones.gamma.clamp(0.05, 20.0)
    } else {
        1.0
    };
    let (out_low, out_high) = (
        finite(tones.out_low, 0.0, 255.0),
        finite(tones.out_high, 0.0, 255.0),
    );
    std::array::from_fn(|i| {
        let t = ((i as f64 - low) / (high - low)).clamp(0.0, 1.0);
        ((out_low + t.powf(1.0 / gamma) * (out_high - out_low)) / 255.0) as f32
    })
}

/// A smooth curve through the points that never overshoots between them.
fn curve_table(points: &[[u8; 2]]) -> [f32; 256] {
    let mut p: Vec<(f64, f64)> = points
        .iter()
        .take(32)
        .map(|q| (f64::from(q[0]), f64::from(q[1])))
        .collect();
    p.sort_by(|a, b| a.0.total_cmp(&b.0));
    p.dedup_by(|a, b| a.0 == b.0);
    if p.len() < 2 {
        return std::array::from_fn(|i| i as f32 / 255.0);
    }
    let slope: Vec<f64> = p
        .windows(2)
        .map(|w| (w[1].1 - w[0].1) / (w[1].0 - w[0].0))
        .collect();
    let tangent: Vec<f64> = (0..p.len())
        .map(|i| {
            let before = i.checked_sub(1).and_then(|j| slope.get(j)).copied();
            match (before, slope.get(i).copied()) {
                (Some(a), Some(b)) if a * b > 0.0 => 2.0 * a * b / (a + b),
                (Some(_), Some(_)) => 0.0,
                (a, b) => a.or(b).unwrap_or(0.0),
            }
        })
        .collect();
    std::array::from_fn(|i| {
        let x = i as f64;
        let n = p.iter().position(|q| q.0 >= x);
        let y = match n {
            Some(0) => p[0].1,
            None => p[p.len() - 1].1,
            Some(n) => {
                let (a, b) = (p[n - 1], p[n]);
                let h = b.0 - a.0;
                let t = (x - a.0) / h;
                let (t2, t3) = (t * t, t * t * t);
                a.1 * (2.0 * t3 - 3.0 * t2 + 1.0)
                    + h * tangent[n - 1] * (t3 - 2.0 * t2 + t)
                    + b.1 * (-2.0 * t3 + 3.0 * t2)
                    + h * tangent[n] * (t3 - t2)
            }
        };
        (y.clamp(0.0, 255.0) / 255.0) as f32
    })
}

fn noise(x: usize, y: usize, salt: u32) -> f32 {
    let mut v = (x as u32).wrapping_mul(0x9e37_79b1)
        ^ (y as u32).wrapping_mul(0x85eb_ca77)
        ^ salt.wrapping_mul(0x27d4_eb2f);
    v ^= v >> 15;
    v = v.wrapping_mul(0x2c1b_3c6d);
    v ^= v >> 13;
    (v & 0xffff) as f32 / 65535.0
}

/// An overlay's color against the object's.
fn mix(blend: Blend, b: f32, s: f32) -> f32 {
    match blend {
        Blend::Multiply => b * s,
        Blend::Screen => b + s - b * s,
        Blend::Darken => b.min(s),
        Blend::Lighten => b.max(s),
        Blend::Difference => (b - s).abs(),
        Blend::Overlay if b <= 0.5 => 2.0 * b * s,
        Blend::Overlay => 1.0 - 2.0 * (1.0 - b) * (1.0 - s),
        Blend::Additive => (b + s).min(1.0),
        _ => s,
    }
}

impl Canvas {
    /// The plane spread outward by a distance: each place takes the most found within it.
    fn grown(&self, plane: &[f32], by: f64) -> Vec<f32> {
        let by = by.min(64.0);
        if by < 0.5 {
            return plane.to_vec();
        }
        let r = by.ceil() as isize;
        // The offsets of a disc.
        let disc: Vec<(isize, isize, f32)> = (-r..=r)
            .flat_map(|y| (-r..=r).map(move |x| (x, y)))
            .filter_map(|(x, y)| {
                let near = (by + 0.5 - (x as f64).hypot(y as f64)).clamp(0.0, 1.0);
                (near > 0.0).then_some((x, y, near as f32))
            })
            .collect();
        let (w, h) = (self.width, self.height);
        let mut out = plane.to_vec();
        for (i, &v) in plane.iter().enumerate() {
            let (x, y) = (i % w, i / w);
            // Only places with something less around them can spread.
            let edge = v > 0.0
                && (x == 0
                    || y == 0
                    || x + 1 == w
                    || y + 1 == h
                    || plane[i - 1] < v
                    || plane[i + 1] < v
                    || plane[i - w] < v
                    || plane[i + w] < v);
            if !edge {
                continue;
            }
            for &(dx, dy, near) in &disc {
                if let (Some(x), Some(y)) = (x.checked_add_signed(dx), y.checked_add_signed(dy))
                    && x < w
                    && y < h
                {
                    let to = &mut out[y * w + x];
                    *to = to.max(v * near);
                }
            }
        }
        out
    }

    fn alpha(&self) -> Vec<f32> {
        self.pixels.iter().map(|p| p[3]).collect()
    }

    fn blurred(&self, plane: &mut [f32], sigma: f64) {
        blur_plane(plane, self.width, self.height, sigma);
    }

    /// Changes each visible pixel's color.
    fn recolor(&mut self, mut change: impl FnMut([f32; 4]) -> [f32; 4]) {
        for p in &mut self.pixels {
            if p[3] > 0.0 {
                let a = p[3];
                let mut out = change(*p).map(|v| v.clamp(0.0, 1.0));
                out[3] = a;
                *p = out;
            }
        }
    }

    fn tables(&mut self, all: [f32; 256], each: [[f32; 256]; 3]) {
        let index = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as usize;
        self.recolor(|p| {
            let map = |k: usize| all[index(each[k][index(p[k])])];
            [map(0), map(1), map(2), p[3]]
        });
    }

    /// Paints `color` where `cover` says, behind what is there.
    fn under(&mut self, cover: &[f32], color: [f32; 4]) {
        for (p, &c) in self.pixels.iter_mut().zip(cover) {
            let paint = [color[0], color[1], color[2], color[3] * c.clamp(0.0, 1.0)];
            *p = over(*p, paint);
        }
    }

    /// Paints `color` where `cover` says, only on what is there.
    fn atop(&mut self, cover: &[f32], color: [f32; 4]) {
        for (p, &c) in self.pixels.iter_mut().zip(cover) {
            let t = color[3] * c.clamp(0.0, 1.0);
            for k in 0..3 {
                p[k] += (color[k] - p[k]) * t;
            }
        }
    }

    /// The plane moved by an offset.
    fn shifted(&self, plane: &[f32], by: Vec2, outside: f32) -> Vec<f32> {
        (0..plane.len())
            .map(|i| {
                let (x, y) = (
                    (i % self.width) as f64 - by.x,
                    (i / self.width) as f64 - by.y,
                );
                let inside = x >= 0.0
                    && y >= 0.0
                    && x <= self.width as f64 - 1.0
                    && y <= self.height as f64 - 1.0;
                if outside == 0.0 || inside {
                    sample(plane, self.width, self.height, x, y)
                } else {
                    outside
                }
            })
            .collect()
    }

    /// How much each place of a soft edge faces the light: positive toward, negative away.
    fn facing(&self, soft: &[f32], light: Vec2, width: f64) -> Vec<f32> {
        (0..soft.len())
            .map(|i| {
                let (x, y) = ((i % self.width) as f64, (i / self.width) as f64);
                let step = (width / 2.0).max(1.0);
                let toward = sample(
                    soft,
                    self.width,
                    self.height,
                    x + light.x * step,
                    y + light.y * step,
                );
                let away = sample(
                    soft,
                    self.width,
                    self.height,
                    x - light.x * step,
                    y - light.y * step,
                );
                away - toward
            })
            .collect()
    }

    /// Averages samples taken along a path through each pixel.
    fn streak(&mut self, count: usize, from: impl Fn(Point, f64) -> Point) {
        let planes: [Vec<f32>; 4] = std::array::from_fn(|k| {
            self.pixels
                .iter()
                .map(|p| if k == 3 { p[3] } else { p[k] * p[3] })
                .collect()
        });
        for i in 0..self.pixels.len() {
            let here = Point::new((i % self.width) as f64, (i / self.width) as f64);
            let mut sum = [0.0; 4];
            for n in 0..count {
                let at = from(here, n as f64 / (count - 1).max(1) as f64 - 0.5);
                for k in 0..4 {
                    sum[k] += sample(&planes[k], self.width, self.height, at.x, at.y);
                }
            }
            let a = sum[3] / count as f32;
            self.pixels[i] = if a > 0.0 {
                [sum[0] / sum[3], sum[1] / sum[3], sum[2] / sum[3], a]
            } else {
                [0.0; 4]
            };
        }
    }

    fn blur(&mut self, sigma: f64) {
        let planes: [Vec<f32>; 4] = std::array::from_fn(|k| {
            let mut plane: Vec<f32> = self
                .pixels
                .iter()
                .map(|p| if k == 3 { p[3] } else { p[k] * p[3] })
                .collect();
            blur_plane(&mut plane, self.width, self.height, sigma);
            plane
        });
        for (i, p) in self.pixels.iter_mut().enumerate() {
            let a = planes[3][i];
            *p = if a > 1e-4 {
                [planes[0][i] / a, planes[1][i] / a, planes[2][i] / a, a]
            } else {
                [0.0; 4]
            };
        }
    }

    /// Applies one effect. `scale` is pixels per document pixel; `middle` is the object's
    /// middle in this picture's pixels.
    pub fn apply(&mut self, effect: &Effect, scale: f64, middle: Point) {
        if self.width == 0 || self.height == 0 {
            return;
        }
        let px = |v: f64| finite(v * scale, -2000.0, 2000.0);
        let size = |v: f64| px(v).abs().min(500.0);
        let toward = |angle: f64| {
            let (sin, cos) = finite(angle, -36000.0, 36000.0).to_radians().sin_cos();
            Vec2::new(cos, -sin)
        };
        let unit = |v: f64| finite(v, 0.0, 1.0) as f32;
        match *effect {
            Effect::Shadow {
                dx,
                dy,
                blur,
                color,
                spread,
            } => {
                let grown = self.grown(&self.alpha(), size(spread));
                let mut cover = self.shifted(&grown, Vec2::new(px(dx), px(dy)), 0.0);
                self.blurred(&mut cover, size(blur));
                self.under(&cover, parts(color));
            }
            Effect::Glow {
                blur,
                color,
                spread,
            } => {
                let mut cover = self.grown(&self.alpha(), size(spread));
                self.blurred(&mut cover, size(blur));
                self.under(&cover, parts(color));
            }
            Effect::Blur { radius } => self.blur(size(radius)),
            Effect::InnerShadow {
                dx,
                dy,
                blur,
                color,
            } => {
                let outside: Vec<f32> = self.pixels.iter().map(|p| 1.0 - p[3]).collect();
                let mut cover = self.shifted(&outside, Vec2::new(px(dx), px(dy)), 1.0);
                self.blurred(&mut cover, size(blur));
                self.atop(&cover, parts(color));
            }
            Effect::Bevel {
                width,
                strength,
                angle,
            } => {
                let width = size(width);
                let mut soft = self.alpha();
                self.blurred(&mut soft, width / 2.0);
                let facing = self.facing(&soft, toward(angle), width);
                let light: Vec<f32> = facing.iter().map(|f| f * 1.6).collect();
                let shade: Vec<f32> = facing.iter().map(|f| -f * 1.6).collect();
                let s = unit(strength);
                self.atop(&light, [1.0, 1.0, 1.0, s]);
                self.atop(&shade, [0.0, 0.0, 0.0, s]);
            }
            Effect::OuterBevel {
                width,
                strength,
                angle,
                color,
            } => {
                let width = size(width);
                if width <= 0.0 {
                    return;
                }
                let mut wide = self.alpha();
                self.blurred(&mut wide, width / 2.0);
                // Grown by about the width, with a crisp rim.
                let grown: Vec<f32> = wide.iter().map(|a| (a * 12.0).min(1.0)).collect();
                let facing = self.facing(&wide, toward(angle), width);
                let s = unit(strength);
                let base = parts(color);
                for ((p, &g), &f) in self.pixels.iter_mut().zip(&grown).zip(&facing) {
                    let t = (f * 2.0).clamp(-1.0, 1.0) * s;
                    let shade = |c: f32| {
                        if t > 0.0 {
                            c + (1.0 - c) * t
                        } else {
                            c * (1.0 + t)
                        }
                    };
                    let rim = [shade(base[0]), shade(base[1]), shade(base[2]), base[3] * g];
                    *p = over(*p, rim);
                }
            }
            Effect::Emboss {
                width,
                strength,
                angle,
                inset,
            } => {
                let by = toward(angle) * size(width) * if inset { -1.0 } else { 1.0 };
                let alpha = self.alpha();
                let s = unit(strength);
                let mut lit = self.shifted(&alpha, by, 0.0);
                self.blurred(&mut lit, size(width) / 3.0);
                let mut dark = self.shifted(&alpha, -by, 0.0);
                self.blurred(&mut dark, size(width) / 3.0);
                self.under(&lit, [1.0, 1.0, 1.0, s]);
                self.under(&dark, [0.0, 0.0, 0.0, s]);
            }
            Effect::SolidShadow {
                angle,
                distance,
                color,
            } => {
                let steps = size(distance).round() as usize;
                let by = toward(angle);
                let alpha = self.alpha();
                let mut cover = vec![0.0f32; alpha.len()];
                for step in 1..=steps {
                    for (c, v) in cover
                        .iter_mut()
                        .zip(self.shifted(&alpha, by * step as f64, 0.0))
                    {
                        *c = c.max(v);
                    }
                }
                self.under(&cover, parts(color));
            }
            Effect::Adjust {
                brightness,
                contrast,
                saturation,
            } => {
                let [b, c, s] =
                    [brightness, contrast, saturation].map(|v| finite(v, -1.0, 1.0) as f32);
                self.recolor(|p| {
                    let gray = 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2];
                    let map = |v: f32| {
                        let v = gray + (v - gray) * (1.0 + s);
                        (v - 0.5) * (1.0 + c) + 0.5 + b
                    };
                    [map(p[0]), map(p[1]), map(p[2]), p[3]]
                });
            }
            Effect::Outline {
                width,
                position,
                color,
            } => {
                let width = size(width);
                if width <= 0.0 {
                    return;
                }
                let alpha = self.alpha();
                let outside: Vec<f32> = alpha.iter().map(|a| 1.0 - a).collect();
                let (out, inward) = match position {
                    StrokeAlign::Outside => (width, 0.0),
                    StrokeAlign::Inside => (0.0, width),
                    StrokeAlign::Center => (width / 2.0, width / 2.0),
                };
                let grown = self.grown(&alpha, out);
                // What is left after shrinking the shape.
                let eaten = self.grown(&outside, inward);
                let paint = parts(color);
                for ((p, &g), &e) in self.pixels.iter_mut().zip(&grown).zip(&eaten) {
                    let ring = (g - (1.0 - e)).clamp(0.0, 1.0);
                    *p = over([paint[0], paint[1], paint[2], paint[3] * ring], *p);
                }
            }
            Effect::GradientOverlay {
                from,
                to,
                angle,
                blend,
            } => {
                let along = toward(angle);
                // Across the whole visible shape.
                let width = self.width;
                let place = |i: usize| (i % width) as f64 * along.x + (i / width) as f64 * along.y;
                let (mut low, mut high) = (f64::MAX, f64::MIN);
                for (i, p) in self.pixels.iter().enumerate() {
                    if p[3] > 0.0 {
                        low = low.min(place(i));
                        high = high.max(place(i));
                    }
                }
                let (a, b) = (parts(from), parts(to));
                let span = (high - low).max(1.0);
                for (i, p) in self.pixels.iter_mut().enumerate() {
                    if p[3] > 0.0 {
                        let t = ((place(i) - low) / span).clamp(0.0, 1.0) as f32;
                        let c: [f32; 4] = std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t);
                        for (v, over) in p.iter_mut().zip(c).take(3) {
                            *v += (mix(blend, *v, over) - *v) * c[3];
                        }
                    }
                }
            }
            Effect::PatternOverlay { texture, amount } => {
                let tile = Texture {
                    kind: texture,
                    amount: f64::from(unit(amount)),
                }
                .tile();
                let side = TEXTURE_SIDE as usize;
                let width = self.width;
                // The texture keeps its size in the drawing.
                let step = 1.0 / scale.max(1e-6);
                for (i, p) in self.pixels.iter_mut().enumerate() {
                    if p[3] > 0.0 {
                        let x = ((i % width) as f64 * step) as usize % side;
                        let y = ((i / width) as f64 * step) as usize % side;
                        let keep = 1.0 - f32::from(tile[y * side + x]) / 255.0;
                        for v in p.iter_mut().take(3) {
                            *v *= keep;
                        }
                    }
                }
            }
            Effect::Satin {
                color,
                distance,
                blur,
                angle,
            } => {
                let by = toward(angle) * size(distance);
                let alpha = self.alpha();
                let mut a = self.shifted(&alpha, by, 0.0);
                self.blurred(&mut a, size(blur));
                let mut b = self.shifted(&alpha, -by, 0.0);
                self.blurred(&mut b, size(blur));
                let folds: Vec<f32> = a.iter().zip(&b).map(|(a, b)| (a - b).abs()).collect();
                self.atop(&folds, parts(color));
            }
            Effect::Invert => self.recolor(|p| [1.0 - p[0], 1.0 - p[1], 1.0 - p[2], p[3]]),
            Effect::HueSaturation {
                hue,
                saturation,
                lightness,
                colorize,
            } => {
                let turn = (finite(hue, -360.0, 360.0) / 360.0) as f32;
                let s = finite(saturation, -1.0, 1.0) as f32;
                let l = finite(lightness, -1.0, 1.0) as f32;
                self.recolor(|p| {
                    let [mut h, mut sat, mut light] = to_hsl(p);
                    if colorize {
                        (h, sat) = (turn, (0.5 + s / 2.0).clamp(0.0, 1.0));
                    } else {
                        h += turn;
                        sat = (sat * (1.0 + s)).clamp(0.0, 1.0);
                    }
                    light += if l > 0.0 {
                        (1.0 - light) * l
                    } else {
                        light * l
                    };
                    from_hsl([h, sat, light], p[3])
                });
            }
            Effect::Levels {
                rgb,
                red,
                green,
                blue,
            } => self.tables(
                level_table(&rgb),
                [level_table(&red), level_table(&green), level_table(&blue)],
            ),
            Effect::AutoLevels => {
                let each: [[f32; 256]; 3] = std::array::from_fn(|k| {
                    let seen = self.pixels.iter().filter(|p| p[3] > 0.0).map(|p| p[k]);
                    let (low, high) = seen.fold((1.0f32, 0.0f32), |(l, h), v| (l.min(v), h.max(v)));
                    level_table(&if high > low {
                        Tones {
                            low: f64::from(low) * 255.0,
                            high: f64::from(high) * 255.0,
                            ..Tones::default()
                        }
                    } else {
                        Tones::default()
                    })
                });
                self.tables(level_table(&Tones::default()), each);
            }
            Effect::Curves {
                ref rgb,
                ref red,
                ref green,
                ref blue,
            } => self.tables(
                curve_table(rgb),
                [curve_table(red), curve_table(green), curve_table(blue)],
            ),
            Effect::ColorFill { color, blend } => {
                let c = parts(color);
                self.recolor(|p| {
                    let map = |k: usize| p[k] + (mix(blend, p[k], c[k]) - p[k]) * c[3];
                    [map(0), map(1), map(2), p[3]]
                });
            }
            Effect::ConvertToAlpha => {
                for p in &mut self.pixels {
                    let ink = (1.0 - luma(*p)) * p[3];
                    *p = [0.0, 0.0, 0.0, ink.clamp(0.0, 1.0)];
                }
            }
            Effect::FindEdges => {
                let planes: [Vec<f32>; 3] = std::array::from_fn(|k| {
                    // Against white, so that the object's own outline is an edge.
                    self.pixels
                        .iter()
                        .map(|p| p[k] * p[3] + 1.0 - p[3])
                        .collect()
                });
                let (w, h) = (self.width, self.height);
                let alpha = self.alpha();
                for (i, p) in self.pixels.iter_mut().enumerate() {
                    let (x, y) = (i % w, i / w);
                    let mut out = [0.0; 4];
                    for k in 0..3 {
                        let at = |dx: isize, dy: isize| {
                            let x = x.saturating_add_signed(dx).min(w - 1);
                            let y = y.saturating_add_signed(dy).min(h - 1);
                            planes[k][y * w + x]
                        };
                        let gx = at(1, -1) + 2.0 * at(1, 0) + at(1, 1)
                            - at(-1, -1)
                            - 2.0 * at(-1, 0)
                            - at(-1, 1);
                        let gy = at(-1, 1) + 2.0 * at(0, 1) + at(1, 1)
                            - at(-1, -1)
                            - 2.0 * at(0, -1)
                            - at(1, -1);
                        out[k] = 1.0 - gx.hypot(gy).min(1.0);
                    }
                    out[3] = alpha[i];
                    *p = out;
                }
            }
            Effect::MotionBlur { distance, angle } => {
                let by = toward(angle) * size(distance);
                if by.hypot() >= 1.0 {
                    let count = (by.hypot().ceil() as usize + 1).min(64);
                    self.streak(count, |p, t| p + by * t);
                }
            }
            Effect::RadialBlur { amount } => {
                let spin = finite(amount, 0.0, 180.0).to_radians();
                if spin > 0.0 {
                    self.streak(24, |p, t| {
                        let (sin, cos) = (spin * t).sin_cos();
                        let v = p - middle;
                        middle + Vec2::new(v.x * cos - v.y * sin, v.x * sin + v.y * cos)
                    });
                }
            }
            Effect::ZoomBlur { amount } => {
                let part = finite(amount, 0.0, 100.0) / 100.0 * 0.5;
                if part > 0.0 {
                    self.streak(24, |p, t| middle + (p - middle) * (1.0 + part * t));
                }
            }
            Effect::Sharpen {
                amount,
                radius,
                threshold,
            } => {
                let amount = finite(amount, 0.0, 5.0) as f32;
                let threshold = finite(threshold, 0.0, 255.0) as f32 / 255.0;
                let mut soft = Canvas {
                    width: self.width,
                    height: self.height,
                    pixels: self.pixels.clone(),
                };
                soft.blur(size(radius).max(0.3));
                for (p, s) in self.pixels.iter_mut().zip(&soft.pixels) {
                    if p[3] > 0.0 && s[3] > 0.0 {
                        for k in 0..3 {
                            let d = p[k] - s[k];
                            if d.abs() >= threshold {
                                p[k] = (p[k] + d * amount).clamp(0.0, 1.0);
                            }
                        }
                    }
                }
            }
            Effect::Noise { amount, color } => {
                let amount = unit(amount);
                let width = self.width;
                for (i, p) in self.pixels.iter_mut().enumerate() {
                    if p[3] > 0.0 {
                        let (x, y) = (i % width, i / width);
                        for (k, v) in p.iter_mut().take(3).enumerate() {
                            let salt = if color { k as u32 + 1 } else { 0 };
                            *v = (*v + (noise(x, y, salt) - 0.5) * amount).clamp(0.0, 1.0);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grey square in the middle of a clear picture.
    fn square() -> Canvas {
        let mut pixels = vec![[0.0; 4]; 400];
        for y in 5..15 {
            for x in 5..15 {
                pixels[y * 20 + x] = [0.4, 0.4, 0.4, 1.0];
            }
        }
        Canvas {
            width: 20,
            height: 20,
            pixels,
        }
    }

    fn after(effect: Effect) -> Canvas {
        let mut c = square();
        c.apply(&effect, 1.0, Point::new(10.0, 10.0));
        assert!(c.pixels.iter().flatten().all(|v| v.is_finite()));
        c
    }

    fn at(c: &Canvas, x: usize, y: usize) -> [u8; 4] {
        c.pixels[y * 20 + x].map(|v| (v * 255.0).round() as u8)
    }

    #[test]
    fn layer_style_effects_work_on_the_edge() {
        let line = |position| {
            after(Effect::Outline {
                width: 2.0,
                position,
                color: Color([0, 0, 255, 255]),
            })
        };
        let outside = line(StrokeAlign::Outside);
        assert_eq!(at(&outside, 4, 10), [0, 0, 255, 255]);
        assert_eq!(at(&outside, 10, 10), [102, 102, 102, 255]);
        let inside = line(StrokeAlign::Inside);
        assert_eq!(at(&inside, 5, 10), [0, 0, 255, 255]);
        assert_eq!(at(&inside, 4, 10)[3], 0);
        let fade = after(Effect::GradientOverlay {
            from: Color([0, 0, 0, 255]),
            to: Color([255, 255, 255, 255]),
            angle: 0.0,
            blend: Blend::Normal,
        });
        assert!(at(&fade, 5, 10)[0] < 10 && at(&fade, 14, 10)[0] > 245);
        let spread = after(Effect::Shadow {
            dx: 0.0,
            dy: 0.0,
            blur: 0.0,
            color: Color([255, 0, 0, 255]),
            spread: 3.0,
        });
        assert_eq!(at(&spread, 3, 10), [255, 0, 0, 255]);
        for effect in [
            Effect::PatternOverlay {
                texture: flare_model::TextureKind::Canvas,
                amount: 1.0,
            },
            Effect::Satin {
                color: Color([0, 0, 0, 128]),
                distance: 4.0,
                blur: 2.0,
                angle: 20.0,
            },
        ] {
            after(effect);
        }
    }

    #[test]
    fn each_effect_does_what_it_says() {
        assert_eq!(at(&after(Effect::Invert), 10, 10), [153, 153, 153, 255]);
        let red = after(Effect::ColorFill {
            color: Color([255, 0, 0, 255]),
            blend: Blend::Normal,
        });
        assert_eq!(at(&red, 10, 10), [255, 0, 0, 255]);
        assert_eq!(at(&red, 1, 1)[3], 0);
        let side = after(Effect::SolidShadow {
            angle: 0.0,
            distance: 4.0,
            color: Color([0, 0, 255, 255]),
        });
        assert_eq!(at(&side, 17, 10), [0, 0, 255, 255]);
        assert_eq!(at(&side, 2, 10)[3], 0);
        let levels = after(Effect::Levels {
            rgb: Tones {
                low: 102.0,
                ..Tones::default()
            },
            red: Tones::default(),
            green: Tones::default(),
            blue: Tones::default(),
        });
        assert_eq!(at(&levels, 10, 10), [0, 0, 0, 255]);
        let straight = vec![[0, 0], [255, 255]];
        let curves = after(Effect::Curves {
            rgb: vec![[0, 0], [102, 204], [255, 255]],
            red: straight.clone(),
            green: straight.clone(),
            blue: straight,
        });
        assert_eq!(at(&curves, 10, 10), [204, 204, 204, 255]);
        let bevel = after(Effect::OuterBevel {
            width: 3.0,
            strength: 0.7,
            angle: 90.0,
            color: Color([200, 0, 0, 255]),
        });
        let (top, bottom) = (at(&bevel, 10, 3), at(&bevel, 10, 16));
        assert!(top[0] > bottom[0] && top[3] > 0, "{top:?} {bottom:?}");
        let emboss = after(Effect::Emboss {
            width: 3.0,
            strength: 1.0,
            angle: 90.0,
            inset: false,
        });
        assert!(at(&emboss, 10, 3)[0] > at(&emboss, 10, 16)[0]);
        assert!(
            at(
                &after(Effect::MotionBlur {
                    distance: 6.0,
                    angle: 0.0
                }),
                3,
                10
            )[3] > 0
        );
        assert!(at(&after(Effect::FindEdges), 10, 10)[0] > 250);
        assert!(at(&after(Effect::FindEdges), 5, 10)[0] < 100);
        assert_eq!(at(&after(Effect::ConvertToAlpha), 10, 10)[3], 153);
        let turned = after(Effect::HueSaturation {
            hue: 0.0,
            saturation: 1.0,
            lightness: 0.5,
            colorize: true,
        });
        let [r, g, b, _] = at(&turned, 10, 10);
        assert!(r > g && g == b);
        for effect in [
            Effect::AutoLevels,
            Effect::RadialBlur { amount: 30.0 },
            Effect::ZoomBlur { amount: 30.0 },
            Effect::Sharpen {
                amount: 1.0,
                radius: 2.0,
                threshold: 0.0,
            },
            Effect::Noise {
                amount: 0.5,
                color: true,
            },
            Effect::Blur { radius: f64::NAN },
            Effect::MotionBlur {
                distance: f64::INFINITY,
                angle: f64::NAN,
            },
        ] {
            after(effect);
        }
    }
}
