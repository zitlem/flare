//! What the retouching brushes make of one pixel: copying from elsewhere, healing, and changing
//! tone or sharpness. All of them read the pixels as they were before the stroke.

use flare_model::Raster;
use serde::{Deserialize, Serialize};

/// What the retouch brush does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Retouch {
    /// Lighten.
    #[default]
    Dodge,
    /// Darken.
    Burn,
    /// Strengthen edges.
    Sharpen,
    /// Soften.
    Blur,
}

/// Average color around a pixel, weighted by how opaque each neighbor is. `None` if all the
/// neighborhood is clear.
fn around(raster: &Raster, x: i64, y: i64, radius: i64) -> Option<[f64; 3]> {
    // Large neighborhoods are sampled thinly, to keep a brush stroke quick.
    let step = (radius / 4).max(1);
    let mut sum = [0.0; 3];
    let mut weight = 0.0;
    for dy in (-radius..=radius).step_by(step as usize) {
        for dx in (-radius..=radius).step_by(step as usize) {
            let (Ok(px), Ok(py)) = (u32::try_from(x + dx), u32::try_from(y + dy)) else {
                continue;
            };
            let p = raster.get(px, py);
            let a = f64::from(p[3]);
            (0..3).for_each(|i| sum[i] += f64::from(p[i]) * a);
            weight += a;
        }
    }
    (weight > 0.0).then(|| sum.map(|v| v / weight))
}

fn byte(v: f64) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

/// Changes a pixel's tone or sharpness by `amount`, 0 to 1. Transparency is untouched.
pub(crate) fn tone(base: &Raster, x: u32, y: u32, mode: Retouch, amount: f64) -> [u8; 4] {
    let under = base.get(x, y);
    let mut out = under;
    let near = match mode {
        Retouch::Sharpen => around(base, x.into(), y.into(), 1),
        Retouch::Blur => around(base, x.into(), y.into(), 2),
        Retouch::Dodge | Retouch::Burn => None,
    };
    for i in 0..3 {
        let c = f64::from(under[i]);
        let mean = near.map_or(c, |n| n[i]);
        out[i] = byte(match mode {
            Retouch::Dodge => c + (255.0 - c) * amount * 0.5,
            Retouch::Burn => c * (1.0 - amount * 0.5),
            Retouch::Sharpen => c + (c - mean) * amount * 2.0,
            Retouch::Blur => c + (mean - c) * amount,
        });
    }
    out
}

/// The pixel at (x, y) moved toward the one `offset` away. With `heal`, only the source's
/// detail is taken and the color stays that of the destination's surroundings.
pub(crate) fn copy(
    base: &Raster,
    x: u32,
    y: u32,
    offset: (i64, i64),
    heal: Option<i64>,
    amount: f64,
) -> [u8; 4] {
    let under = base.get(x, y);
    let (sx, sy) = (i64::from(x) + offset.0, i64::from(y) + offset.1);
    let (Ok(px), Ok(py)) = (u32::try_from(sx), u32::try_from(sy)) else {
        return under;
    };
    if px >= base.width() || py >= base.height() {
        return under;
    }
    let mut source = base.get(px, py);
    if let Some(radius) = heal
        && let Some(there) = around(base, sx, sy, radius)
        && let Some(here) = around(base, x.into(), y.into(), radius)
    {
        (0..3).for_each(|i| source[i] = byte(f64::from(source[i]) - there[i] + here[i]));
    }
    // Mix with premultiplied alpha, so that clear pixels bring no color with them.
    let (a, b) = (
        f64::from(source[3]) * amount,
        f64::from(under[3]) * (1.0 - amount),
    );
    if a + b <= 0.0 {
        return [0; 4];
    }
    let mix = |i: usize| byte((f64::from(source[i]) * a + f64::from(under[i]) * b) / (a + b));
    [mix(0), mix(1), mix(2), byte(a + b)]
}
