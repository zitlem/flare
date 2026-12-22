//! Exporting a drawing to a file format. The app and the command line both come here.

use crate::{Error, Pixels, animation, gif, jpeg, png, prototype, svg, webp};
use flare_model::kurbo::{Affine, Rect};
use flare_model::{Color, Document};
use flare_render::{Outlines, Renderer};
use std::sync::Arc;

fn draw(
    renderer: &mut Renderer,
    text: &mut dyn Outlines,
    document: &Document,
    scale: f64,
    matte: Option<Color>,
) -> Result<Pixels, Error> {
    let (width, height, rgba) = renderer
        .export(document, text, scale, matte)
        .ok_or_else(|| Error("That size is too large to export.".into()))?;
    Ok(Pixels {
        width,
        height,
        rgba,
    })
}

/// The current page in a format: "png", "jpg" (on white), "webp", "gif", "agif" (every state,
/// animated) or "svg".
pub fn export(
    renderer: &mut Renderer,
    text: &mut dyn Outlines,
    document: &Document,
    format: &str,
    scale: f64,
    quality: u8,
) -> Result<Vec<u8>, Error> {
    if format == "svg" {
        return Ok(svg(document, text)?.into_bytes());
    }
    if format == "agif" {
        let mut frames = Vec::new();
        for i in 0..document.state_count() {
            let mut state = document.clone();
            state.go_to_state(i);
            frames.push((draw(renderer, text, &state, scale, None)?, state.delay));
        }
        return animation(&frames);
    }
    let matte = (format == "jpg").then_some(Color::WHITE);
    let pixels = draw(renderer, text, document, scale, matte)?;
    match format {
        "png" => png(&pixels),
        "jpg" => jpeg(&pixels, quality),
        "webp" => webp(&pixels),
        "gif" => gif(&pixels),
        _ => Err(Error(format!("Unknown format: {format}"))),
    }
}

/// The current page with its canvas moved onto one part of it.
pub fn cropped(document: &Document, area: Rect) -> Document {
    let mut out = document.clone();
    let by = Affine::translate(-area.origin().to_vec2());
    for layer in &mut out.layers {
        let layer = Arc::make_mut(layer);
        layer.transform = by * layer.transform;
    }
    (out.width, out.height) = (area.width(), area.height());
    out
}

/// The files of the HTML prototype of a drawing, at `scale` picture pixels to a canvas pixel.
pub fn web_prototype(
    renderer: &mut Renderer,
    text: &mut dyn Outlines,
    document: &Document,
    scale: f64,
) -> Result<Vec<crate::File>, Error> {
    prototype(document, |page| draw(renderer, text, page, scale, None))
}
