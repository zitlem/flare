//! Exporting a drawing to a file format. The app and the command line both come here.

use crate::psd::Written;
use crate::{Error, Pixels, animation, animation_png, gif, jpeg, png, png8, prototype, svg, webp};
use flare_model::kurbo::{Affine, Rect};
use flare_model::{Blend, Color, Content, Document, Effect, Node, Optimize, Stroke, Transparency};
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
    if format == "pdf" {
        return crate::pdf::write_pdf(renderer, text, document);
    }
    if format == "psd" {
        return psd_file(renderer, text, document, scale);
    }
    if format == "svg" {
        return Ok(svg(document, text)?.into_bytes());
    }
    if format == "agif" || format == "apng" {
        let mut frames = Vec::new();
        for i in 0..document.state_count() {
            let mut state = document.clone();
            state.go_to_state(i);
            frames.push((draw(renderer, text, &state, scale, None)?, state.delay));
        }
        return if format == "apng" {
            animation_png(&frames, options)
        } else {
            animation(&frames, options)
        };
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

/// One object as a PSD layer: drawn alone at full strength and cut to where it paints.
#[allow(clippy::too_many_arguments)]
fn psd_layer(
    renderer: &mut Renderer,
    text: &mut dyn Outlines,
    document: &Document,
    node: &Node,
    parent: Affine,
    scale: f64,
    out: &mut Vec<Written>,
    depth: usize,
) -> Result<(), Error> {
    let written = |section, pixels, at, name: &str| Written {
        name: name.into(),
        at,
        pixels,
        blend: node.blend,
        opacity: node.opacity,
        visible: node.visible,
        section,
    };
    // A plain group stays a group.
    let plain = matches!(node.content, Content::Group { .. })
        && !node.clip
        && node.mask.is_none()
        && node.effects.is_empty();
    if plain && depth < 8 {
        out.push(written(3, None, (0, 0), "</Layer group>"));
        for child in node.children() {
            let to = parent * node.transform;
            psd_layer(renderer, text, document, child, to, scale, out, depth + 1)?;
        }
        out.push(written(1, None, (0, 0), &node.name));
        return Ok(());
    }
    let mut alone = node.clone();
    alone.transform = parent * node.transform;
    (alone.opacity, alone.blend, alone.visible) = (1.0, Blend::Normal, true);
    let reach = alone
        .style()
        .and_then(|s| s.stroke.as_ref())
        .map_or(0.0, Stroke::reach)
        + alone.effects.iter().map(Effect::reach).sum::<f64>()
        + 2.0;
    let area = alone
        .bounds(Affine::IDENTITY)
        .map(|b| {
            b.inflate(reach, reach)
                .intersect(document.canvas())
                .expand()
        })
        .filter(|a| a.width() >= 1.0 && a.height() >= 1.0);
    let (pixels, at) = match area {
        Some(area) => {
            let mut page = document.clone();
            page.background = Color::CLEAR;
            page.set_master(false);
            let layer = Node::new(u64::MAX, "Alone", Content::layer(vec![Arc::new(alone)]));
            page.layers = vec![Arc::new(layer)];
            let drawn = draw(renderer, text, &cropped(&page, area), scale, None)?;
            let at = (
                (area.x0 * scale).round() as i32,
                (area.y0 * scale).round() as i32,
            );
            (Some(drawn), at)
        }
        None => (None, (0, 0)),
    };
    out.push(written(0, pixels, at, &node.name));
    Ok(())
}

/// A Photoshop file with a layer for each object, grouped by Flare's layers.
fn psd_file(
    renderer: &mut Renderer,
    text: &mut dyn Outlines,
    document: &Document,
    scale: f64,
) -> Result<Vec<u8>, Error> {
    let flat = draw(renderer, text, document, scale, None)?;
    let mut layers = Vec::new();
    if document.background.0[3] > 0 {
        let mut empty = document.clone();
        empty.layers.clear();
        empty.set_master(false);
        layers.push(Written {
            name: "Canvas".into(),
            at: (0, 0),
            pixels: Some(draw(renderer, text, &empty, scale, None)?),
            blend: Blend::Normal,
            opacity: 1.0,
            visible: true,
            section: 0,
        });
    }
    for node in document.master_layers().iter().chain(&document.layers) {
        psd_layer(
            renderer,
            text,
            document,
            node,
            Affine::IDENTITY,
            scale,
            &mut layers,
            0,
        )?;
        if layers.len() > 1900 {
            return Err(Error("There are too many objects for a PSD.".into()));
        }
    }
    Ok(crate::psd::write(&layers, &flat))
}
