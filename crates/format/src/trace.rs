//! Turning a picture into shapes, with VTracer. The shapes come back as an imported drawing.

use crate::{Error, Pixels, import_svg};
use flare_model::Document;
use vtracer::{Clustering, ColorImage, Config};

/// Smaller pictures have nothing to trace.
const LEAST: u32 = 8;

/// Traces `pixels` into shapes the size of the picture. With `colors` at 0 only the dark lines
/// are kept, for a drawing on paper; otherwise the picture is cut down to that many colors.
pub fn trace(pixels: &Pixels, colors: usize) -> Result<Document, Error> {
    let (width, height) = (pixels.width, pixels.height);
    if width < LEAST || height < LEAST {
        return Err(Error("the picture is too small".into()));
    }
    // What is see-through counts as white paper.
    let mut rgba = pixels.rgba.clone();
    for pixel in rgba.as_chunks_mut::<4>().0 {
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
            max_colors: Some(colors.clamp(2, 64)),
            filter_speckle: 6,
            ..Config::default()
        }
    };
    let svg = config
        .build()
        .and_then(|pipeline| pipeline.to_svg(&image))
        .map_err(|e| Error(e.to_string()))?;
    Ok(import_svg(svg.as_bytes())?.0)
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
            let drawing = trace(&square(), colors)?;
            assert_eq!((drawing.width, drawing.height), (40.0, 40.0));
            assert!(drawing.layers.iter().any(|l| !l.children().is_empty()));
        }
        Ok(())
    }

    #[test]
    fn odd_pictures_are_refused_or_traced_without_failing() {
        let flat = |width, height, value| Pixels {
            width,
            height,
            rgba: vec![value; (width * height * 4) as usize],
        };
        assert!(trace(&flat(2, 2, 0), 4).is_err());
        for value in [0, 128, 255] {
            for colors in [0, 4] {
                let _ = trace(&flat(20, 20, value), colors);
                let _ = trace(&flat(9, 300, value), colors);
            }
        }
    }
}
