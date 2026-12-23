//! Palettes for PNG-8 and GIF: median cut, then dithering by spreading the rounding error.

use flare_model::Transparency;
use std::collections::HashMap;

/// A picture as numbers into a palette.
pub(crate) struct Indexed {
    /// Straight RGBA. A fully clear entry, if any, comes first.
    pub palette: Vec<[u8; 4]>,
    /// One entry number per pixel, row by row.
    pub pixels: Vec<u8>,
}

/// One color and how many pixels have it.
type Counted = ([u8; 4], u32);

fn spread_of(colors: &[Counted]) -> (usize, u8) {
    let mut widest = (0, 0);
    for channel in 0..4 {
        let (mut low, mut high) = (255, 0);
        for (c, _) in colors {
            low = low.min(c[channel]);
            high = high.max(c[channel]);
        }
        let spread = high.saturating_sub(low);
        if spread > widest.1 {
            widest = (channel, spread);
        }
    }
    widest
}

fn mean(colors: &[Counted]) -> [u8; 4] {
    let mut sum = [0u64; 4];
    let mut count = 0u64;
    for (c, n) in colors {
        for k in 0..4 {
            sum[k] += u64::from(c[k]) * u64::from(*n);
        }
        count += u64::from(*n);
    }
    sum.map(|s| ((s + count / 2) / count.max(1)) as u8)
}

/// Cuts the colors into at most `most` boxes and takes the middle of each.
fn median_cut(mut colors: Vec<Counted>, most: usize) -> Vec<[u8; 4]> {
    if colors.len() <= most {
        return colors.into_iter().map(|c| c.0).collect();
    }
    let mut boxes: Vec<(usize, usize, usize, u8)> = Vec::new();
    let whole = spread_of(&colors);
    boxes.push((0, colors.len(), whole.0, whole.1));
    while boxes.len() < most {
        // The box whose colors differ most, weighted by how many pixels it covers.
        let chosen = boxes
            .iter()
            .enumerate()
            .filter(|(_, b)| b.1 - b.0 > 1 && b.3 > 0)
            .max_by_key(|(_, b)| {
                let pixels: u64 = colors[b.0..b.1].iter().map(|c| u64::from(c.1)).sum();
                u64::from(b.3) * u64::from(b.3) * pixels.isqrt().max(1)
            })
            .map(|(i, _)| i);
        let Some(chosen) = chosen else { break };
        let (start, end, channel, _) = boxes[chosen];
        let part = &mut colors[start..end];
        part.sort_unstable_by_key(|c| (c.0[channel], c.0));
        let total: u64 = part.iter().map(|c| u64::from(c.1)).sum();
        let mut seen = 0;
        let mut cut = part.len() - 1;
        for (i, c) in part.iter().enumerate() {
            seen += u64::from(c.1);
            if seen * 2 >= total {
                cut = (i + 1).min(part.len() - 1);
                break;
            }
        }
        let cut = start + cut.max(1);
        let (a, b) = (spread_of(&colors[start..cut]), spread_of(&colors[cut..end]));
        boxes[chosen] = (start, cut, a.0, a.1);
        boxes.push((cut, end, b.0, b.1));
    }
    boxes.iter().map(|b| mean(&colors[b.0..b.1])).collect()
}

fn nearest(palette: &[[u8; 4]], c: [u8; 4]) -> usize {
    let mut best = (u32::MAX, 0);
    for (i, p) in palette.iter().enumerate() {
        let d: u32 = (0..4)
            .map(|k| {
                let d = i32::from(p[k]) - i32::from(c[k]);
                (d * d) as u32
            })
            .sum();
        if d < best.0 {
            best = (d, i);
        }
    }
    best.1
}

/// Settles what each pixel is before colors are chosen.
pub(crate) fn prepare(rgba: &[u8], transparency: Transparency, matte: [u8; 4]) -> Vec<[u8; 4]> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .map(|&[r, g, b, a]| match transparency {
            Transparency::None => {
                let over = |top: u8, under: u8| {
                    ((u32::from(top) * u32::from(a) + u32::from(under) * u32::from(255 - a) + 127)
                        / 255) as u8
                };
                [over(r, matte[0]), over(g, matte[1]), over(b, matte[2]), 255]
            }
            Transparency::Index if a < 128 => [0; 4],
            Transparency::Index => [r, g, b, 255],
            Transparency::Alpha if a == 0 => [0; 4],
            Transparency::Alpha => [r, g, b, a],
        })
        .collect()
}

/// Reduces prepared pixels to at most `colors` colors.
pub(crate) fn quantize(pixels: &[[u8; 4]], width: usize, colors: u16, dither: f64) -> Indexed {
    let most = usize::from(colors.clamp(2, 256));
    let mut counts: HashMap<[u8; 4], u32> = HashMap::new();
    for p in pixels {
        *counts.entry(*p).or_default() += 1;
    }
    // The clear color keeps an entry of its own.
    let clear = counts.remove(&[0; 4]).is_some();
    let mut list: Vec<Counted> = counts.into_iter().collect();
    // The same picture must always give the same palette.
    list.sort_unstable();
    let room = most - usize::from(clear);
    let exact = list.len() <= room;
    let mut palette = median_cut(list, room);
    if clear {
        palette.insert(0, [0; 4]);
    }
    let skip = usize::from(clear);
    let amount = if exact || !dither.is_finite() {
        0.0
    } else {
        dither.clamp(0.0, 1.0) as f32
    };
    let width = width.max(1);
    let mut cache: HashMap<[u8; 4], u8> = HashMap::new();
    let mut out = Vec::with_capacity(pixels.len());
    let mut carried = vec![[0f32; 4]; width + 2];
    let mut next = vec![[0f32; 4]; width + 2];
    for row in pixels.chunks(width) {
        for (x, &p) in row.iter().enumerate() {
            if clear && p == [0; 4] {
                out.push(0);
                continue;
            }
            let wanted: [u8; 4] = std::array::from_fn(|k| {
                (f32::from(p[k]) + carried[x + 1][k])
                    .round()
                    .clamp(0.0, 255.0) as u8
            });
            let index = *cache
                .entry(wanted)
                .or_insert_with(|| (nearest(&palette[skip..], wanted) + skip) as u8);
            out.push(index);
            if amount > 0.0 {
                let got = palette[usize::from(index)];
                for k in 0..4 {
                    let error = (f32::from(wanted[k]) - f32::from(got[k])) * amount;
                    carried[x + 2][k] += error * 7.0 / 16.0;
                    next[x][k] += error * 3.0 / 16.0;
                    next[x + 1][k] += error * 5.0 / 16.0;
                    next[x + 2][k] += error / 16.0;
                }
            }
        }
        std::mem::swap(&mut carried, &mut next);
        next.fill([0.0; 4]);
    }
    Indexed {
        palette,
        pixels: out,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_few_colors_exactly_and_limits_many() {
        let few = [[255, 0, 0, 255], [0; 4], [0, 255, 0, 255], [255, 0, 0, 255]];
        let q = quantize(&few, 2, 256, 1.0);
        assert_eq!(q.palette.len(), 3);
        assert_eq!(q.palette[0], [0; 4]);
        let back: Vec<_> = q
            .pixels
            .iter()
            .map(|&i| q.palette[usize::from(i)])
            .collect();
        assert_eq!(back, few);
        let many: Vec<[u8; 4]> = (0..=255).map(|v| [v, v, v, 255]).collect();
        let q = quantize(&many, 16, 8, 0.0);
        assert_eq!(q.palette.len(), 8);
        for (p, &i) in many.iter().zip(&q.pixels) {
            assert!(q.palette[usize::from(i)][0].abs_diff(p[0]) <= 24);
        }
    }

    #[test]
    fn dithering_keeps_the_average() {
        let grey = vec![[100, 100, 100, 255]; 64 * 64];
        let mut pixels = grey.clone();
        // Two other colors, so that a palette of two cannot hold grey.
        pixels[0] = [0, 0, 0, 255];
        pixels[1] = [255, 255, 255, 255];
        let q = quantize(&pixels, 64, 2, 1.0);
        let sum: u64 = q
            .pixels
            .iter()
            .map(|&i| u64::from(q.palette[usize::from(i)][0]))
            .sum();
        assert!((sum / 4096).abs_diff(100) <= 4, "{}", sum / 4096);
    }
}
