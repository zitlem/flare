//! Turning a picture into shapes, with VTracer. The shapes come back as an imported drawing.

use crate::{Error, Pixels, import_svg};
use flare_model::kurbo::{Affine, PathEl, Point, Shape as _, flatten};
use flare_model::{Color, Content, Document, GradientStop, Node, Paint};
use std::sync::Arc;
use vtracer::{Clustering, ColorImage, Config, Hierarchical};

/// Smaller pictures have nothing to trace.
const LEAST: u32 = 8;

/// Traces `pixels` into shapes the size of the picture. With `colors` at 0 only the dark lines
/// are kept, for a drawing on paper; otherwise the picture is cut down to that many colors, and
/// with `shaded` a shape whose color changes across it is filled with a gradient. See-through
/// parts stay see-through, and `clear` also leaves out the background around the edges.
pub fn trace(pixels: &Pixels, colors: usize, shaded: bool, clear: bool) -> Result<Document, Error> {
    let (width, height) = (pixels.width, pixels.height);
    if width < LEAST || height < LEAST {
        return Err(Error("the picture is too small".into()));
    }
    let mut rgba = pixels.rgba.clone();
    if clear && colors > 0 {
        clear_background(&mut rgba, width as usize, height as usize);
    }
    // In color, see-through parts are painted a color the picture lacks, and the shapes of that
    // color are dropped afterwards. For a drawing on paper they count as white paper.
    let key = (colors > 0 && rgba.as_chunks::<4>().0.iter().any(|p| p[3] < 128))
        .then(|| unused_color(&rgba));
    for pixel in rgba.as_chunks_mut::<4>().0 {
        if let Some(key) = key {
            if pixel[3] < 128 {
                pixel[..3].copy_from_slice(&key);
            }
            pixel[3] = 255;
            continue;
        }
        let alpha = u32::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = ((u32::from(*channel) * alpha + 255 * (255 - alpha)) / 255) as u8;
        }
        pixel[3] = 255;
    }
    let image = ColorImage {
        pixels: rgba,
        width: width as usize,
        height: height as usize,
    };
    let config = if colors == 0 {
        Config {
            clustering: Clustering::Binary,
            // Copes with the uneven light on a photo of a page.
            binary_adaptive: true,
            ..Config::default()
        }
    } else {
        Config {
            // The color that stands for see-through takes one more.
            max_colors: Some(colors.clamp(2, 64) + usize::from(key.is_some())),
            // Stacked shapes would leave a sheet of that color under everything.
            hierarchical: if key.is_some() {
                Hierarchical::Cutout
            } else {
                Hierarchical::Stacked
            },
            filter_speckle: 6,
            // Many colors are only told apart if close ones are not merged first.
            color_precision: if colors > 16 { 8 } else { 6 },
            layer_difference: if colors > 16 { 8 } else { 16 },
            ..Config::default()
        }
    };
    let svg = config
        .build()
        .and_then(|pipeline| pipeline.to_svg(&image))
        .map_err(|e| Error(e.to_string()))?;
    let mut drawing = import_svg(svg.as_bytes())?.0;
    if let Some(key) = key {
        for layer in &mut drawing.layers {
            drop_color(layer, key);
        }
    }
    if shaded && colors > 0 {
        shade(&mut drawing, &image.pixels, width as usize, height as usize);
    }
    Ok(drawing)
}

/// How different two colors are: the largest difference of one channel.
fn apart(a: &[u8], b: &[u8]) -> u8 {
    (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap_or(0)
}

/// Of a few loud colors, the one furthest from everything that shows.
fn unused_color(rgba: &[u8]) -> [u8; 3] {
    let loud = [
        [255, 0, 255],
        [0, 255, 0],
        [0, 255, 255],
        [255, 255, 0],
        [0, 0, 255],
        [255, 0, 0],
    ];
    let nearest = |key: &[u8; 3]| {
        let shown = rgba.as_chunks::<4>().0.iter().filter(|p| p[3] >= 128);
        shown.map(|p| apart(p, key)).min().unwrap_or(255)
    };
    loud.into_iter()
        .max_by_key(nearest)
        .unwrap_or([255, 0, 255])
}

/// Makes the background see-through: what is close to the top left color and joined to an edge.
fn clear_background(rgba: &mut [u8], width: usize, height: usize) {
    /// How far a background may stray, as on a JPEG or an unevenly lit scan.
    const CLOSE: u8 = 32;
    let paper = [rgba[0], rgba[1], rgba[2]];
    let edges = (0..width)
        .flat_map(|x| [x, (height - 1) * width + x])
        .chain((0..height).flat_map(|y| [y * width, y * width + width - 1]));
    let mut waiting: Vec<usize> = edges.collect();
    while let Some(at) = waiting.pop() {
        let pixel = &mut rgba[at * 4..at * 4 + 4];
        if pixel[3] < 128 || apart(pixel, &paper) > CLOSE {
            continue;
        }
        pixel[3] = 0;
        let (x, y) = (at % width, at / width);
        if x > 0 {
            waiting.push(at - 1);
        }
        if x + 1 < width {
            waiting.push(at + 1);
        }
        if y > 0 {
            waiting.push(at - width);
        }
        if y + 1 < height {
            waiting.push(at + width);
        }
    }
}

/// Takes out the shapes filled with this color.
fn drop_color(node: &mut Arc<Node>, key: [u8; 3]) {
    if let Some(children) = Arc::make_mut(node).children_mut() {
        children.retain(|child| {
            !matches!(
                &child.content,
                Content::Shape { style, .. }
                    if matches!(&style.fill, Some(Paint::Solid { color }) if apart(&color.0, &key) < 48)
            )
        });
        for child in children {
            drop_color(child, key);
        }
    }
}

/// Stops in a traced gradient.
const STOPS: usize = 6;

/// Fills each shape with a gradient where the picture under it changes color evenly.
fn shade(drawing: &mut Document, rgba: &[u8], width: usize, height: usize) {
    // Which shape shows at each pixel, numbered from 1 in the order they are painted.
    let mut top = vec![0u32; width * height];
    let mut count = 0;
    for layer in &drawing.layers {
        mark(layer, Affine::IDENTITY, &mut top, width, &mut count);
    }
    // The pixels of each shape, leaving out its edges, which blend with the neighbors.
    let mut inside = vec![Vec::new(); count as usize];
    for y in 1..height.saturating_sub(1) {
        for x in 1..width - 1 {
            let at = y * width + x;
            let shape = top[at];
            let around = [at - 1, at + 1, at - width, at + width];
            if shape > 0 && around.iter().all(|&n| top[n] == shape) {
                let color = [0, 1, 2].map(|c| f64::from(rgba[at * 4 + c]));
                inside[shape as usize - 1]
                    .push((Point::new(x as f64 + 0.5, y as f64 + 0.5), color));
            }
        }
    }
    let mut next = 0;
    for layer in &mut drawing.layers {
        paint(layer, Affine::IDENTITY, &inside, &mut next);
    }
}

/// Writes each shape's number over the pixels it covers.
fn mark(node: &Node, to: Affine, top: &mut [u32], width: usize, count: &mut u32) {
    let to = to * node.transform;
    let Content::Shape { geometry, .. } = &node.content else {
        for child in node.children() {
            mark(child, to, top, width, count);
        }
        return;
    };
    *count += 1;
    let mut edges = Vec::new();
    let (mut start, mut last) = (Point::ZERO, Point::ZERO);
    flatten(to * geometry.outline(), 0.25, |el| match el {
        PathEl::MoveTo(p) => {
            edges.push((last, start));
            (start, last) = (p, p);
        }
        PathEl::LineTo(p) => {
            edges.push((last, p));
            last = p;
        }
        _ => {}
    });
    edges.push((last, start));
    let height = top.len() / width;
    let mut crossings = Vec::new();
    // Only the rows the shape reaches: there can be thousands of small shapes.
    let (first, past) = edges
        .iter()
        .fold((f64::MAX, 0.0f64), |(first, past), (a, b)| {
            (first.min(a.y.min(b.y)), past.max(a.y.max(b.y)))
        });
    for y in (first.max(0.0) as usize)..(past.ceil() as usize).min(height) {
        let middle = y as f64 + 0.5;
        crossings.clear();
        for &(a, b) in &edges {
            if (a.y <= middle) != (b.y <= middle) {
                let x = a.x + (middle - a.y) / (b.y - a.y) * (b.x - a.x);
                crossings.push((x, if b.y > a.y { 1 } else { -1 }));
            }
        }
        crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut winding = 0;
        for pair in crossings.windows(2) {
            winding += pair[0].1;
            if winding != 0 {
                let from = (pair[0].0 - 0.5).ceil().max(0.0) as usize;
                let until = ((pair[1].0 - 0.5).ceil().max(0.0) as usize).min(width);
                if from < until {
                    top[y * width + from..y * width + until].fill(*count);
                }
            }
        }
    }
}

/// Gives the shapes their gradients, numbering them as `mark` did.
fn paint(node: &mut Arc<Node>, to: Affine, inside: &[Vec<(Point, [f64; 3])>], next: &mut usize) {
    let node = Arc::make_mut(node);
    let to = to * node.transform;
    if let Content::Shape { geometry, style } = &mut node.content {
        let pixels = inside.get(*next).map(Vec::as_slice).unwrap_or_default();
        *next += 1;
        let area = geometry.outline().bounding_box();
        if area.width() > 0.0
            && area.height() > 0.0
            && let Some((from, until, stops)) = gradient(pixels)
        {
            let back = to.inverse();
            let fraction = |p: Point| {
                let p = back * p;
                Point::new(
                    (p.x - area.x0) / area.width(),
                    (p.y - area.y0) / area.height(),
                )
            };
            style.fill = Some(Paint::Linear {
                from: fraction(from),
                to: fraction(until),
                stops,
            });
        }
        return;
    }
    if let Some(children) = node.children_mut() {
        for child in children {
            paint(child, to, inside, next);
        }
    }
}

/// The straight gradient closest to these pixels, or None where one color does about as well.
fn gradient(pixels: &[(Point, [f64; 3])]) -> Option<(Point, Point, Vec<GradientStop>)> {
    if pixels.len() < 30 {
        return None;
    }
    let n = pixels.len() as f64;
    let mut center = (0.0, 0.0);
    let mut mean = [0.0; 3];
    for (p, color) in pixels {
        center = (center.0 + p.x / n, center.1 + p.y / n);
        for c in 0..3 {
            mean[c] += color[c] / n;
        }
    }
    // A plane through each channel by least squares.
    let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
    let mut with = [(0.0, 0.0); 3];
    for (p, color) in pixels {
        let (x, y) = (p.x - center.0, p.y - center.1);
        (xx, xy, yy) = (xx + x * x, xy + x * y, yy + y * y);
        for c in 0..3 {
            let v = color[c] - mean[c];
            with[c] = (with[c].0 + x * v, with[c].1 + y * v);
        }
    }
    let determinant = xx * yy - xy * xy;
    if determinant < 1e-6 {
        return None;
    }
    // The one direction along which the three planes change most.
    let (mut a, mut b, mut d) = (0.0f64, 0.0f64, 0.0f64);
    for (xv, yv) in with {
        let gx = (yy * xv - xy * yv) / determinant;
        let gy = (xx * yv - xy * xv) / determinant;
        (a, b, d) = (a + gx * gx, b + gx * gy, d + gy * gy);
    }
    let angle = 0.5 * (2.0 * b).atan2(a - d);
    let along = (angle.cos(), angle.sin());
    let place = |p: Point| (p.x - center.0) * along.0 + (p.y - center.1) * along.1;
    let (low, high) = pixels
        .iter()
        .fold((f64::MAX, f64::MIN), |(low, high), (p, _)| {
            (low.min(place(*p)), high.max(place(*p)))
        });
    if high - low < 2.0 {
        return None;
    }
    // Averages in bands across that direction, which follows shading that is not even.
    let band =
        |p: Point| (((place(p) - low) / (high - low) * STOPS as f64) as usize).min(STOPS - 1);
    let mut bands = [(0.0f64, 0.0f64, [0.0f64; 3]); STOPS];
    for (p, color) in pixels {
        let found = &mut bands[band(*p)];
        found.0 += 1.0;
        found.1 += place(*p);
        for (sum, value) in found.2.iter_mut().zip(color) {
            *sum += value;
        }
    }
    let (mut flat, mut banded) = (0.0, 0.0);
    for (p, color) in pixels {
        let (size, _, sum) = bands[band(*p)];
        for c in 0..3 {
            flat += (color[c] - mean[c]).powi(2);
            banded += (color[c] - sum[c] / size).powi(2);
        }
    }
    // Under three levels of spread is noise, and a gradient must explain a good part of it.
    if flat / (n * 3.0) < 9.0 || banded > flat * 0.7 {
        return None;
    }
    let stops = bands
        .iter()
        .filter(|b| b.0 > 0.0)
        .map(|&(size, placed, sum)| {
            let [r, g, b] = sum.map(|v| (v / size).round().clamp(0.0, 255.0) as u8);
            GradientStop {
                offset: (placed / size - low) / (high - low),
                color: Color([r, g, b, 255]),
            }
        })
        .collect();
    let end = |t: f64| Point::new(center.0 + along.0 * t, center.1 + along.1 * t);
    Some((end(low), end(high), stops))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A black square on white, 40 across.
    fn square() -> Pixels {
        let mut rgba = vec![255; 40 * 40 * 4];
        for y in 10..30 {
            for x in 10..30 {
                rgba[(y * 40 + x) * 4..][..3].fill(0);
            }
        }
        Pixels {
            width: 40,
            height: 40,
            rgba,
        }
    }

    #[test]
    fn a_picture_becomes_shapes_of_its_size() -> Result<(), Error> {
        for colors in [0, 4] {
            let drawing = trace(&square(), colors, true, false)?;
            assert_eq!((drawing.width, drawing.height), (40.0, 40.0));
            assert!(drawing.layers.iter().any(|l| !l.children().is_empty()));
        }
        Ok(())
    }

    /// How far the drawing is from the picture, per channel on average.
    fn error(drawing: &Document, pixels: &Pixels) -> Result<f64, Error> {
        let (_, _, rgba) = flare_render::Renderer::new()
            .export(drawing, &mut flare_render::NoText, 1.0, None)
            .ok_or_else(|| Error("not drawn".into()))?;
        let total: f64 = rgba
            .iter()
            .zip(&pixels.rgba)
            .map(|(&a, &b)| f64::from(a.abs_diff(b)))
            .sum();
        Ok(total / rgba.len() as f64)
    }

    #[test]
    fn gradients_come_closer_to_a_shaded_picture() -> Result<(), Error> {
        let (width, height) = (200, 120);
        let rgba = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .flat_map(|(x, y)| [(x + 20) as u8, (y + 60) as u8, (230 - x) as u8, 255])
            .collect();
        let picture = Pixels {
            width,
            height,
            rgba,
        };
        let flat = error(&trace(&picture, 8, false, false)?, &picture)?;
        let shaded = error(&trace(&picture, 8, true, false)?, &picture)?;
        println!("flat {flat:.2} shaded {shaded:.2}");
        assert!(shaded < flat * 0.6, "flat {flat} shaded {shaded}");
        Ok(())
    }

    /// The colors drawn at some places of a traced picture, see-through where nothing is.
    fn drawn(drawing: &mut Document, at: &[(usize, usize)]) -> Result<Vec<[u8; 4]>, Error> {
        drawing.background = Color::CLEAR;
        let (width, _, rgba) = flare_render::Renderer::new()
            .export(drawing, &mut flare_render::NoText, 1.0, None)
            .ok_or_else(|| Error("not drawn".into()))?;
        Ok(at
            .iter()
            .map(|&(x, y)| {
                let i = (y * width as usize + x) * 4;
                [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
            })
            .collect())
    }

    #[test]
    fn see_through_and_background_parts_stay_empty() -> Result<(), Error> {
        // A red ring: empty both around it and through its middle.
        let ring = |empty: [u8; 4]| Pixels {
            width: 120,
            height: 120,
            rgba: (0..120 * 120)
                .flat_map(|i| {
                    let d = f64::from(i % 120 - 60).hypot(f64::from(i / 120 - 60));
                    if (25.0..45.0).contains(&d) {
                        [200, 0, 0, 255]
                    } else {
                        empty
                    }
                })
                .collect(),
        };
        let places = [(3, 3), (60, 60), (95, 60)];
        let found = drawn(&mut trace(&ring([0; 4]), 8, true, false)?, &places)?;
        assert_eq!(
            (found[0][3], found[1][3], found[2][3]),
            (0, 0, 255),
            "{found:?}"
        );
        // On white, only the background that reaches the edge is taken away.
        let found = drawn(&mut trace(&ring([255; 4]), 8, true, true)?, &places)?;
        assert_eq!(
            (found[0][3], found[1][3], found[2][3]),
            (0, 255, 255),
            "{found:?}"
        );
        Ok(())
    }

    #[test]
    fn odd_pictures_are_refused_or_traced_without_failing() {
        let flat = |width, height, value| Pixels {
            width,
            height,
            rgba: vec![value; (width * height * 4) as usize],
        };
        assert!(trace(&flat(2, 2, 0), 4, true, false).is_err());
        for value in [0, 128, 255] {
            for colors in [0, 4] {
                let _ = trace(&flat(20, 20, value), colors, true, true);
                let _ = trace(&flat(9, 300, value), colors, true, true);
            }
        }
    }
}
