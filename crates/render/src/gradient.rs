//! Paints the gradient shapes the drawing engine lacks, as a picture laid over the object.

use flare_model::kurbo::{Affine, BezPath, Point, Rect, Shape as _, Vec2};
use flare_model::{Color, GradientShape, GradientStop};
use vello_cpu::{Pixmap, RenderContext, Resources};

/// Longest side of the picture; larger objects stretch it.
const MOST: f64 = 1024.0;

/// A gradient as pixels.
pub struct Filled {
    /// The part of the object's coordinates the picture covers.
    pub area: Rect,
    /// Width in pixels.
    pub width: u16,
    /// Height in pixels.
    pub height: u16,
    /// Straight RGBA.
    pub rgba: Vec<u8>,
}

fn ramp(stops: &[GradientStop]) -> [[u8; 4]; 256] {
    let mut sorted: Vec<&GradientStop> = stops.iter().collect();
    sorted.sort_by(|a, b| a.offset.total_cmp(&b.offset));
    std::array::from_fn(|i| {
        let t = i as f64 / 255.0;
        let after = sorted.iter().position(|s| s.offset >= t);
        match after {
            None => sorted.last().map_or([0; 4], |s| s.color.0),
            Some(0) => sorted.first().map_or([0; 4], |s| s.color.0),
            Some(n) => {
                let (a, b) = (sorted[n - 1], sorted[n]);
                let k = (t - a.offset) / (b.offset - a.offset).max(1e-9);
                std::array::from_fn(|c| {
                    let (x, y) = (f64::from(a.color.0[c]), f64::from(b.color.0[c]));
                    (x + (y - x) * k).round() as u8
                })
            }
        }
    })
}

/// How far each covered pixel is from the outline, in pixels.
fn distances(inside: &[bool], width: usize, height: usize) -> Vec<f32> {
    let far = (width + height) as f32;
    let mut d: Vec<f32> = inside.iter().map(|&i| if i { far } else { 0.0 }).collect();
    let diagonal = std::f32::consts::SQRT_2;
    let mut visit = |x: usize, y: usize, back: bool| {
        let i = y * width + x;
        if d[i] == 0.0 {
            return;
        }
        // Beyond the picture is outside the shape.
        let at = |dx: isize, dy: isize| {
            let (dx, dy) = if back { (-dx, -dy) } else { (dx, dy) };
            match (x.checked_add_signed(dx), y.checked_add_signed(dy)) {
                (Some(x), Some(y)) if x < width && y < height => d[y * width + x],
                _ => 0.0,
            }
        };
        let best = (at(-1, 0) + 1.0)
            .min(at(0, -1) + 1.0)
            .min(at(-1, -1) + diagonal)
            .min(at(1, -1) + diagonal);
        d[i] = d[i].min(best);
    };
    for y in 0..height {
        for x in 0..width {
            visit(x, y, false);
        }
    }
    for y in (0..height).rev() {
        for x in (0..width).rev() {
            visit(x, y, true);
        }
    }
    d
}

/// The picture of a shaped gradient over `area`, at about `scale` pixels per unit. `from` and
/// `to` are in the object's coordinates; `outline` is what a contour gradient follows.
#[allow(clippy::too_many_arguments)]
pub fn gradient_image(
    shape: GradientShape,
    from: Point,
    to: Point,
    cross: f64,
    stops: &[GradientStop],
    outline: &BezPath,
    area: Rect,
    scale: f64,
) -> Option<Filled> {
    let size = area.width().max(area.height());
    if !(size > 0.0 && size.is_finite() && scale > 0.0) {
        return None;
    }
    let k = scale.min(MOST / size);
    let width = (area.width() * k).ceil().clamp(1.0, MOST) as u16;
    let height = (area.height() * k).ceil().clamp(1.0, MOST) as u16;
    let colors = ramp(stops);
    let mut axis = to - from;
    if axis.hypot() < 1e-9 {
        axis = Vec2::new(area.width().max(1.0) / 2.0, 0.0);
    }
    let r = axis.hypot();
    let along = axis / r;
    let across = Vec2::new(-along.y, along.x);
    let other = r * if cross.is_finite() {
        cross.clamp(0.05, 20.0)
    } else {
        1.0
    };
    let (w, h) = (usize::from(width), usize::from(height));
    let contour = (shape == GradientShape::Contour).then(|| {
        let mut context = RenderContext::new(width, height);
        context.set_transform(Affine::scale(k) * Affine::translate(-area.origin().to_vec2()));
        context.set_paint(crate::color(Color::BLACK));
        context.fill_path(outline);
        context.flush();
        let mut mask = Pixmap::new(width, height);
        context.render(&mut mask, &mut Resources::new());
        let inside: Vec<bool> = mask.data().iter().map(|p| p.a >= 128).collect();
        let d = distances(&inside, w, h);
        let most = d.iter().copied().fold(1.0, f32::max);
        (d, most)
    });
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let t = match &contour {
                // The first color is in the middle, the last at the edge.
                Some((d, most)) => f64::from(1.0 - d[y * w + x] / most),
                None => {
                    let p = area.origin() + Vec2::new(x as f64 + 0.5, y as f64 + 0.5) / k;
                    let v = p - from;
                    shape.at(v.dot(along) / r, v.dot(across) / other)
                }
            };
            rgba.extend(colors[(t.clamp(0.0, 1.0) * 255.0).round() as usize]);
        }
    }
    Some(Filled {
        area: Rect::new(
            area.x0,
            area.y0,
            area.x0 + f64::from(width) / k,
            area.y0 + f64::from(height) / k,
        ),
        width,
        height,
        rgba,
    })
}

/// The area a shaped paint must cover: the path and its line.
pub(crate) fn cover(path: &BezPath, reach: f64) -> Rect {
    path.bounding_box().inflate(reach, reach)
}
