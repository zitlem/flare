//! Reading and writing files.
//!
//! A `.fl.png` is an ordinary PNG showing the drawing, with the editable document in a private
//! chunk, `flDC`. The chunk's name marks it as unsafe to copy, so a program that changes the
//! picture should drop it rather than keep a document that no longer matches. The chunk holds a
//! ZIP: `manifest.json`, `document.json` and the original placed pictures under `images/`.

#![cfg_attr(test, allow(clippy::unwrap_used))]

mod export;
mod fireworks;
mod pdf;
mod prototype;
mod psd;
mod quantize;
mod slices;
#[cfg(test)]
mod stress;
mod svg_import;
#[cfg(test)]
mod tests;
mod trace;
mod web;

pub use export::{cropped, export, export_optimized, web_prototype, web_slices};
pub use pdf::{import_pdf, write_pdf};
pub use prototype::{File, prototype};
pub use psd::import_psd;
pub use svg_import::{import_svg, is_svg};
pub use trace::trace;
pub use web::{css, svg};

use flare_model::{
    Content, Document, ImageAsset, ImageSpec, Node, Optimize, Paint, Raster, Transparency,
    kurbo::Rect,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::io::{Cursor, Read, Write};
use std::sync::Arc;

const CHUNK: [u8; 4] = *b"flDC";
const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const VERSION: u32 = 2;
/// Largest side of a picture that is opened.
pub const MAX_SIDE: u32 = 16_384;
/// Largest total size of what a file may unpack to.
const MAX_UNPACKED: u64 = 1 << 30;

/// Why a file could not be read or written.
#[derive(Debug)]
pub struct Error(pub String);

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Error {}

fn error(e: impl std::fmt::Display) -> Error {
    Error(e.to_string())
}

/// Straight RGBA pixels.
pub struct Pixels {
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
    /// `width * height * 4` bytes.
    pub rgba: Vec<u8>,
}

/// What kind of file was opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A Flare document, which can be saved back to the same file.
    Flare,
    /// A Fireworks file; it is never written over.
    Fireworks,
    /// An ordinary picture.
    Picture,
}

/// An opened file.
#[derive(Debug)]
pub struct Opened {
    /// The document.
    pub document: Document,
    /// What was opened.
    pub kind: Kind,
    /// Things the person should know.
    pub warnings: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct Manifest {
    version: u32,
    /// CRC-32 of the preview's pixels, to notice a picture changed by another program.
    preview: u32,
}

/// Writes pixels as a PNG.
pub fn png(pixels: &Pixels) -> Result<Vec<u8>, Error> {
    png_with(pixels, None)
}

fn png_with(pixels: &Pixels, chunk: Option<&[u8]>) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, pixels.width, pixels.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(error)?;
    writer.write_image_data(&pixels.rgba).map_err(error)?;
    if let Some(data) = chunk {
        writer
            .write_chunk(png::chunk::ChunkType(CHUNK), data)
            .map_err(error)?;
    }
    writer.finish().map_err(error)?;
    Ok(out)
}

/// Writes pixels as a JPEG. Quality is 1 to 100; transparency is lost.
pub fn jpeg(pixels: &Pixels, quality: u8) -> Result<Vec<u8>, Error> {
    let rgb: Vec<u8> = pixels
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(1, 100))
        .encode(
            &rgb,
            pixels.width,
            pixels.height,
            image::ExtendedColorType::Rgb8,
        )
        .map_err(error)?;
    Ok(out)
}

/// Writes pixels as a lossless WebP.
pub fn webp(pixels: &Pixels) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    image::codecs::webp::WebPEncoder::new_lossless(&mut out)
        .encode(
            &pixels.rgba,
            pixels.width,
            pixels.height,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(error)?;
    Ok(out)
}

/// Writes pixels as a PNG with a palette of at most `options.colors` colors.
pub fn png8(pixels: &Pixels, options: &Optimize) -> Result<Vec<u8>, Error> {
    let indexed = indexed(pixels, options, options.transparency);
    let count = indexed.palette.len();
    let (depth, bits) = match count {
        0..=2 => (png::BitDepth::One, 1),
        3..=4 => (png::BitDepth::Two, 2),
        5..=16 => (png::BitDepth::Four, 4),
        _ => (png::BitDepth::Eight, 8),
    };
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, pixels.width, pixels.height);
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(depth);
    encoder.set_compression(png::Compression::High);
    let rgb: Vec<u8> = indexed
        .palette
        .iter()
        .flat_map(|c| [c[0], c[1], c[2]])
        .collect();
    encoder.set_palette(rgb);
    if indexed.palette.iter().any(|c| c[3] < 255) {
        encoder.set_trns(indexed.palette.iter().map(|c| c[3]).collect::<Vec<u8>>());
    }
    // Rows of fewer than eight bits are packed, the first pixel highest.
    let mut data = Vec::new();
    for row in indexed.pixels.chunks(pixels.width.max(1) as usize) {
        for group in row.chunks(8 / bits) {
            let mut byte = 0u8;
            for (i, &index) in group.iter().enumerate() {
                byte |= index << (8 - bits * (i + 1));
            }
            data.push(byte);
        }
    }
    let mut writer = encoder.write_header().map_err(error)?;
    writer.write_image_data(&data).map_err(error)?;
    writer.finish().map_err(error)?;
    Ok(out)
}

fn indexed(pixels: &Pixels, options: &Optimize, transparency: Transparency) -> quantize::Indexed {
    let prepared = quantize::prepare(&pixels.rgba, transparency, options.matte.0);
    quantize::quantize(
        &prepared,
        pixels.width as usize,
        options.colors,
        options.dither,
    )
}

/// One frame, or several shown in turn for their delays in milliseconds, over and over.
fn gif_frames(frames: &[(Pixels, u32)], options: &Optimize) -> Result<Vec<u8>, Error> {
    let side = |v: u32| {
        u16::try_from(v).map_err(|_| Error("A GIF is at most 65,535 pixels a side.".into()))
    };
    let first = frames
        .first()
        .ok_or_else(|| Error("There is nothing to export.".into()))?;
    let (width, height) = (side(first.0.width)?, side(first.0.height)?);
    // A GIF pixel is either clear or opaque.
    let transparency = match options.transparency {
        Transparency::Alpha => Transparency::Index,
        other => other,
    };
    let mut out = Vec::new();
    {
        let mut encoder = gif::Encoder::new(&mut out, width, height, &[]).map_err(error)?;
        if frames.len() > 1 && !options.once {
            encoder.set_repeat(gif::Repeat::Infinite).map_err(error)?;
        }
        for (pixels, delay) in frames {
            if (pixels.width, pixels.height) != (first.0.width, first.0.height) {
                return Err(Error("A frame has the wrong size.".into()));
            }
            let picture = indexed(pixels, options, transparency);
            let clear = picture.palette.first().is_some_and(|c| c[3] == 0);
            let frame = gif::Frame {
                width,
                height,
                palette: Some(
                    picture
                        .palette
                        .iter()
                        .flat_map(|c| [c[0], c[1], c[2]])
                        .collect(),
                ),
                transparent: clear.then_some(0),
                buffer: picture.pixels.into(),
                delay: u16::try_from(delay / 10).unwrap_or(u16::MAX),
                dispose: if clear {
                    gif::DisposalMethod::Background
                } else {
                    gif::DisposalMethod::Keep
                },
                ..Default::default()
            };
            encoder.write_frame(&frame).map_err(error)?;
        }
    }
    Ok(out)
}

/// Writes pixels as a GIF with the chosen palette settings.
pub fn gif(pixels: &Pixels, options: &Optimize) -> Result<Vec<u8>, Error> {
    let frame = Pixels {
        width: pixels.width,
        height: pixels.height,
        rgba: pixels.rgba.clone(),
    };
    gif_frames(&[(frame, 0)], options)
}

/// Writes a GIF that shows each picture for its delay in milliseconds, over and over.
pub fn animation(frames: &[(Pixels, u32)], options: &Optimize) -> Result<Vec<u8>, Error> {
    gif_frames(frames, options)
}

/// Writes a PNG that shows each picture for its delay in milliseconds, in full color.
pub fn animation_png(frames: &[(Pixels, u32)], options: &Optimize) -> Result<Vec<u8>, Error> {
    let first = frames
        .first()
        .ok_or_else(|| Error("There is nothing to export.".into()))?;
    let (width, height) = (first.0.width, first.0.height);
    let count = u32::try_from(frames.len()).map_err(|_| Error("Too many frames.".into()))?;
    let mut out = Vec::new();
    {
        let mut encoder = ::png::Encoder::new(&mut out, width, height);
        encoder.set_color(::png::ColorType::Rgba);
        encoder.set_depth(::png::BitDepth::Eight);
        encoder
            .set_animated(count, u32::from(options.once))
            .map_err(error)?;
        let mut writer = encoder.write_header().map_err(error)?;
        for (pixels, delay) in frames {
            if (pixels.width, pixels.height) != (width, height) {
                return Err(Error("A frame has the wrong size.".into()));
            }
            writer
                .set_frame_delay(u16::try_from(*delay).unwrap_or(u16::MAX), 1000)
                .map_err(error)?;
            writer.write_image_data(&pixels.rgba).map_err(error)?;
        }
        writer.finish().map_err(error)?;
    }
    Ok(out)
}

/// Reads a PNG, JPEG, GIF or WebP, keeping the original bytes beside the pixels.
pub fn decode(bytes: Vec<u8>) -> Result<ImageAsset, Error> {
    let mut reader = image::ImageReader::new(Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(error)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    reader.limits(limits);
    let rgba = reader.decode().map_err(error)?.into_rgba8();
    let (width, height) = rgba.dimensions();
    Ok(ImageAsset {
        bytes,
        width,
        height,
        rgba: rgba.into_raw(),
    })
}

/// The pictures that objects actually use.
fn used_images(nodes: &[Arc<Node>], used: &mut BTreeSet<u32>) {
    for node in nodes {
        if let Content::Image { image } = &node.content {
            used.insert(image.image);
        }
        if let Some(style) = node.style() {
            if let Some(image) = style.stroke.as_ref().and_then(|s| s.tip?.picture) {
                used.insert(image);
            }
            for paint in [style.fill.as_ref(), style.stroke.as_ref().map(|s| &s.paint)] {
                if let Some(Paint::Pattern { image, .. }) = paint {
                    used.insert(*image);
                }
            }
        }
        used_images(node.children(), used);
    }
}

fn find_bitmaps<'a>(node: &'a Node, out: &mut Vec<(u64, &'a Raster)>) {
    if let Content::Bitmap { pixels, .. } = &node.content {
        out.push((node.id, pixels));
    }
    node.children().iter().for_each(|c| find_bitmaps(c, out));
}

fn find_masks<'a>(node: &'a Node, out: &mut Vec<(u64, &'a Raster)>) {
    if let Some(mask) = &node.mask {
        out.push((node.id, &mask.pixels));
    }
    node.children().iter().for_each(|c| find_masks(c, out));
}

fn find_paint<'a>(node: &'a Node, out: &mut Vec<(u64, &'a Raster)>) {
    if let Some(paint) = &node.paint {
        out.push((node.id, &paint.pixels));
    }
    node.children().iter().for_each(|c| find_paint(c, out));
}

/// A `.fl.png`: the preview with the document inside.
pub fn save(document: &Document, preview: &Pixels) -> Result<Vec<u8>, Error> {
    save_with(document, preview, &mut Encoded::default())
}

/// The bitmaps of a drawing as they were last written, so that saving again does not encode
/// the ones that have not changed. By the version of their pixels, which no two share.
#[derive(Default)]
pub struct Encoded(HashMap<u64, Arc<Vec<u8>>>);

impl Encoded {
    /// The PNG of `raster`, from what was kept or made now; either way it is kept in `used`.
    fn png(&mut self, raster: &Raster, used: &mut Encoded) -> Result<Arc<Vec<u8>>, Error> {
        let version = raster.version();
        if let Some(found) = used.0.get(&version) {
            return Ok(found.clone());
        }
        let ready = match self.0.remove(&version) {
            Some(ready) => ready,
            None => Arc::new(png(&Pixels {
                width: raster.width(),
                height: raster.height(),
                rgba: raster.to_rgba(),
            })?),
        };
        used.0.insert(version, ready.clone());
        Ok(ready)
    }
}

/// Like [`save`], keeping the encoded bitmaps in `encoded` for the next time. It holds those
/// of the last save only.
pub fn save_with(
    document: &Document,
    preview: &Pixels,
    encoded: &mut Encoded,
) -> Result<Vec<u8>, Error> {
    let mut used_again = Encoded::default();
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let text = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    // Picture files are already compressed.
    let raw = text.compression_method(zip::CompressionMethod::Stored);
    let manifest = Manifest {
        version: VERSION,
        preview: crc32fast::hash(&preview.rgba),
    };
    zip.start_file("manifest.json", text).map_err(error)?;
    zip.write_all(&serde_json::to_vec(&manifest).map_err(error)?)
        .map_err(error)?;
    zip.start_file("document.json", text).map_err(error)?;
    zip.write_all(&serde_json::to_vec(document).map_err(error)?)
        .map_err(error)?;
    let mut used = BTreeSet::new();
    document
        .all_layers()
        .for_each(|l| used_images(std::slice::from_ref(l), &mut used));
    for id in used {
        if let Some(asset) = document.images.get(&id) {
            zip.start_file(format!("images/{id}"), raw).map_err(error)?;
            zip.write_all(&asset.bytes).map_err(error)?;
        }
    }
    let mut bitmaps = Vec::new();
    document
        .all_layers()
        .for_each(|l| find_bitmaps(l, &mut bitmaps));
    let mut masks = Vec::new();
    document
        .all_layers()
        .for_each(|l| find_masks(l, &mut masks));
    let mut painted = Vec::new();
    document
        .all_layers()
        .for_each(|l| find_paint(l, &mut painted));
    for (folder, list) in [("bitmaps", bitmaps), ("masks", masks), ("paint", painted)] {
        for (id, pixels) in list {
            zip.start_file(format!("{folder}/{id}.png"), raw)
                .map_err(error)?;
            zip.write_all(&encoded.png(pixels, &mut used_again)?)
                .map_err(error)?;
        }
    }
    *encoded = used_again;
    let data = zip.finish().map_err(error)?.into_inner();
    png_with(preview, Some(&data))
}

/// The chunks of a PNG: name and data. Stops quietly at anything broken.
fn chunks(bytes: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    let mut rest = bytes.strip_prefix(SIGNATURE).unwrap_or(&[]);
    std::iter::from_fn(move || {
        let (length, after) = rest.split_first_chunk::<4>()?;
        let (name, after) = after.split_first_chunk::<4>()?;
        let length = usize::try_from(u32::from_be_bytes(*length)).ok()?;
        let data = after.get(..length)?;
        let (crc, after) = after.get(length..)?.split_first_chunk::<4>()?;
        let mut hasher = crc32fast::Hasher::new();
        hasher.update(name);
        hasher.update(data);
        if hasher.finalize() != u32::from_be_bytes(*crc) {
            return None;
        }
        rest = after;
        Some((*name, data))
    })
}

fn read_entry(
    zip: &mut zip::ZipArchive<Cursor<&[u8]>>,
    name: &str,
    budget: &mut u64,
) -> Result<Vec<u8>, Error> {
    let entry = zip.by_name(name).map_err(error)?;
    let mut out = Vec::new();
    // Sizes stated in the file cannot be trusted; count what comes out.
    entry
        .take(*budget + 1)
        .read_to_end(&mut out)
        .map_err(error)?;
    *budget = budget
        .checked_sub(out.len() as u64)
        .ok_or_else(|| Error("The file unpacks to more than 1 GB.".into()))?;
    Ok(out)
}

fn load(data: &[u8]) -> Result<(Document, u32), Error> {
    let mut zip = zip::ZipArchive::new(Cursor::new(data)).map_err(error)?;
    let mut budget = MAX_UNPACKED;
    let manifest: Manifest =
        serde_json::from_slice(&read_entry(&mut zip, "manifest.json", &mut budget)?)
            .map_err(error)?;
    if manifest.version > VERSION {
        return Err(Error(
            "This file was saved by a newer version of Flare.".into(),
        ));
    }
    let mut document: Document =
        serde_json::from_slice(&read_entry(&mut zip, "document.json", &mut budget)?)
            .map_err(error)?;
    document.repair();
    let mut used = BTreeSet::new();
    document
        .all_layers()
        .for_each(|l| used_images(std::slice::from_ref(l), &mut used));
    for id in used {
        let asset = decode(read_entry(&mut zip, &format!("images/{id}"), &mut budget)?)?;
        budget = budget
            .checked_sub(asset.rgba.len() as u64)
            .ok_or_else(|| Error("The file's pictures need more than 1 GB.".into()))?;
        document.images.insert(id, Arc::new(asset));
    }
    let mut wanted = Vec::new();
    document
        .all_layers()
        .for_each(|l| find_bitmaps(l, &mut wanted));
    let wanted: Vec<u64> = wanted.iter().map(|w| w.0).collect();
    for id in wanted {
        let asset = decode(read_entry(
            &mut zip,
            &format!("bitmaps/{id}.png"),
            &mut budget,
        )?)?;
        budget = budget
            .checked_sub(asset.rgba.len() as u64)
            .ok_or_else(|| Error("The file's pictures need more than 1 GB.".into()))?;
        let pixels = Raster::from_rgba(asset.width, asset.height, &asset.rgba);
        document.set_bitmap(id, pixels);
    }
    let mut wanted = Vec::new();
    document
        .all_layers()
        .for_each(|l| find_masks(l, &mut wanted));
    let wanted: Vec<u64> = wanted.iter().map(|w| w.0).collect();
    for id in wanted {
        let entry = format!("masks/{id}.png");
        let asset = decode(read_entry(&mut zip, &entry, &mut budget)?)?;
        budget = budget
            .checked_sub(asset.rgba.len() as u64)
            .ok_or_else(|| Error("The file's pictures need more than 1 GB.".into()))?;
        let pixels = Raster::from_rgba(asset.width, asset.height, &asset.rgba);
        document.set_mask(id, pixels);
    }
    let mut wanted = Vec::new();
    document
        .all_layers()
        .for_each(|l| find_paint(l, &mut wanted));
    let wanted: Vec<u64> = wanted.iter().map(|w| w.0).collect();
    for id in wanted {
        let entry = format!("paint/{id}.png");
        let asset = decode(read_entry(&mut zip, &entry, &mut budget)?)?;
        budget = budget
            .checked_sub(asset.rgba.len() as u64)
            .ok_or_else(|| Error("The file's pictures need more than 1 GB.".into()))?;
        let pixels = Raster::from_rgba(asset.width, asset.height, &asset.rgba);
        document.set_paint(id, pixels);
    }
    document.relink();
    Ok((document, manifest.preview))
}

/// A document holding one picture, with the canvas its size.
fn flat(asset: ImageAsset, name: &str) -> Document {
    let (w, h) = (f64::from(asset.width), f64::from(asset.height));
    let mut document = Document::new(w, h);
    document.background = flare_model::Color::CLEAR;
    let image = document.add_image(asset);
    let spec = ImageSpec {
        image,
        width: w,
        height: h,
        crop: Rect::new(0.0, 0.0, w, h),
        nine: None,
    };
    let node = document.new_node(name, Content::Image { image: spec });
    let layer = document.layers[0].id;
    document.insert(Some(layer), None, Arc::new(node));
    document
}

/// Opens a `.fl.png`, a Fireworks `.fw.png` or an ordinary picture.
pub fn open(bytes: Vec<u8>, file_name: &str) -> Result<Opened, Error> {
    let mut warnings = Vec::new();
    let lower = file_name.to_lowercase();
    // Photoshop, and PDF or PDF-based Illustrator files.
    let foreign = if bytes.starts_with(b"8BPS") {
        Some(("Photoshop", import_psd(&bytes)?))
    } else if bytes.starts_with(b"%PDF") {
        Some(("PDF", import_pdf(&bytes)?))
    } else if bytes.starts_with(b"%!PS") && lower.ends_with(".ai") {
        return Err(Error(
            "This Illustrator file has no PDF inside. Save it with “Create PDF Compatible File”."
                .into(),
        ));
    } else {
        None
    };
    if let Some((from, (document, missing))) = foreign {
        if !missing.is_empty() {
            warnings.push(format!(
                "Imported from {from}. Not carried over, or only roughly: {}.",
                missing.join("; ")
            ));
        }
        return Ok(Opened {
            document,
            kind: Kind::Picture,
            warnings,
        });
    }
    if is_svg(&bytes) {
        let (document, missing) = import_svg(&bytes)?;
        if !missing.is_empty() {
            warnings.push(format!(
                "Imported from SVG. Not carried over, or only roughly: {}.",
                missing.join("; ")
            ));
        }
        return Ok(Opened {
            document,
            kind: Kind::Picture,
            warnings,
        });
    }
    if let Some((_, data)) = chunks(&bytes).find(|c| c.0 == CHUNK) {
        match load(data) {
            Ok((document, preview)) => {
                if decode(bytes.clone()).is_ok_and(|a| crc32fast::hash(&a.rgba) != preview) {
                    warnings.push(
                        "Another program changed the picture after Flare saved it. These are the \
                         saved objects, without that change."
                            .into(),
                    );
                }
                return Ok(Opened {
                    document,
                    kind: Kind::Flare,
                    warnings,
                });
            }
            Err(e) => warnings.push(format!(
                "The editable document could not be read ({e}). This is the flat picture."
            )),
        }
    } else if lower.ends_with(".fl.png") {
        warnings.push(
            "This .fl.png holds no Flare document (some websites and tools strip it). This is \
             the flat picture."
                .into(),
        );
    }
    // Fireworks keeps its objects in chunks whose names start with "mk".
    let fireworks = chunks(&bytes).any(|c| c.0.starts_with(b"mk")) || lower.ends_with(".fw.png");
    let kind = if fireworks {
        Kind::Fireworks
    } else {
        Kind::Picture
    };
    if fireworks {
        if let Some((document, missing)) = fireworks::import(chunks(&bytes)) {
            if !missing.is_empty() {
                warnings.push(format!(
                    "Imported from Fireworks. Not carried over, or only roughly: {}. The \
                     original file will not be changed.",
                    missing.join("; ")
                ));
            }
            return Ok(Opened {
                document,
                kind,
                warnings,
            });
        }
        warnings.push(
            "The Fireworks objects in this file could not be read. This is the flat picture; \
             the original file will not be changed."
                .into(),
        );
    }
    let name = file_name
        .split('.')
        .next()
        .filter(|n| !n.is_empty())
        .unwrap_or("Picture");
    let document = flat(decode(bytes)?, name);
    Ok(Opened {
        document,
        kind,
        warnings,
    })
}
