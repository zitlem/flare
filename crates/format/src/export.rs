//! Exporting a drawing to a file format. The app and the command line both come here.

use crate::{Error, Pixels, animation, gif, jpeg, png, png8, prototype, svg, webp};
use flare_model::kurbo::{Affine, Rect};
use flare_model::{Color, Document, Optimize, Transparency};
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

/// The current page in a format: "png", "png8", "jpg", "webp", "gif", "agif" (every state,
/// animated) or "svg", with the usual settings.
pub fn export(
    renderer: &mut Renderer,
    text: &mut dyn Outlines,
    document: &Document,
    format: &str,
    scale: f64,
    quality: u8,
) -> Result<Vec<u8>, Error> {
    let options = Optimize {
        format: format.into(),
        quality,
        ..Optimize::default()
    };
    export_optimized(renderer, text, document, &options, scale)
}

/// The current page written with these settings.
pub fn export_optimized(
    renderer: &mut Renderer,
    text: &mut dyn Outlines,
    document: &Document,
    options: &Optimize,
    scale: f64,
) -> Result<Vec<u8>, Error> {
    let format = options.format.as_str();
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
        return animation(&frames, options);
    }
    // JPEG has no transparency; other formats lose it only when asked to.
    let matte = (format == "jpg"
        || (options.transparency == Transparency::None && matches!(format, "png" | "webp")))
    .then_some(options.matte);
    let pixels = draw(renderer, text, document, scale, matte)?;
    match format {
        "png" => png(&pixels),
        "png8" => png8(&pixels, options),
        "jpg" => jpeg(&pixels, options.quality),
        "webp" => webp(&pixels),
        "gif" => gif(&pixels, options),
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

/// The current page's slices for the web: "table" for an HTML table or "sprites" for one sheet
/// with its CSS. `usual` is used for slices without settings of their own.
pub fn web_slices(
    renderer: &mut Renderer,
    text: &mut dyn Outlines,
    document: &Document,
    kind: &str,
    usual: &Optimize,
    scale: f64,
) -> Result<Vec<crate::File>, Error> {
    match kind {
        // The pictures stay at the page's size; `scale` makes them sharper.
        "table" => crate::slices::html_table(document, usual, |area, options| {
            export_optimized(renderer, text, &cropped(document, area), options, scale)
        }),
        "sprites" => crate::slices::sprites(document, |area| {
            draw(renderer, text, &cropped(document, area), 1.0, None)
        }),
        _ => Err(Error(format!("Unknown kind of export: {kind}"))),
    }
}
