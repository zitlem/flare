//! What the interface's drawing worker can call. It holds the open documents.

use flare_edit::{Command, Modifiers, Session};
use flare_model::kurbo::Point;
use flare_model::kurbo::{Affine, Rect};
use flare_model::{Color, Content, Document, ImageAsset, ImageSpec, Node, NodeId, sample};
use flare_render::{MAX_PIXELS, Renderer, Screen, View};
use flare_text::TextEngine;
use std::collections::HashMap;
use wasm_bindgen::prelude::*;

/// Open documents, the renderer and the clipboard. The interface chooses the document numbers.
#[wasm_bindgen]
#[derive(Default)]
pub struct Engine {
    sessions: HashMap<u32, Session>,
    renderer: Renderer,
    text: TextEngine,
    /// The text object being typed, hidden while the interface shows it.
    editing: Option<(u32, NodeId)>,
    /// Shared by all documents.
    clipboard: Vec<Node>,
}

fn error(e: impl std::fmt::Display) -> JsError {
    JsError::new(&e.to_string())
}

#[wasm_bindgen]
impl Engine {
    /// An engine with no documents.
    #[wasm_bindgen(constructor)]
    pub fn new() -> Engine {
        Engine::default()
    }

    /// Opens a new document, empty or filled with `sample_objects` test shapes.
    pub fn open(&mut self, id: u32, width: f64, height: f64, sample_objects: usize) {
        let document = if sample_objects == 0 {
            Document::new(width, height)
        } else {
            sample::scene(width, height, sample_objects)
        };
        self.sessions.insert(id, Session::new(document));
    }

    /// Forgets a document.
    pub fn close(&mut self, id: u32) {
        self.sessions.remove(&id);
        self.renderer.forget_pictures();
    }

    /// A pointer event at a document point: 0 pressed, 1 moved, 2 released, 3 double click.
    #[allow(clippy::too_many_arguments)]
    pub fn pointer(
        &mut self,
        id: u32,
        phase: u8,
        x: f64,
        y: f64,
        shift: bool,
        alt: bool,
        zoom: f64,
    ) {
        let Some(session) = self.sessions.get_mut(&id) else {
            return;
        };
        let (p, mods) = (Point::new(x, y), Modifiers { shift, alt });
        if !(x.is_finite() && y.is_finite() && zoom > 0.0) {
            return;
        }
        match phase {
            0 => session.pointer_down(p, mods, zoom),
            1 => session.pointer_move(p, mods, zoom),
            2 => session.pointer_up(p, mods, zoom),
            _ => session.double_click(p, zoom),
        }
        measure(session, &mut self.text);
    }

    /// Carries out a command given as JSON.
    pub fn command(&mut self, id: u32, json: &str) -> Result<(), JsError> {
        let command: Command = serde_json::from_str(json).map_err(error)?;
        let Some(session) = self.sessions.get_mut(&id) else {
            return Ok(());
        };
        let copies = matches!(command, Command::Copy | Command::Cut);
        if matches!(command, Command::Paste) {
            session.set_clipboard(self.clipboard.clone());
        }
        session.run(command);
        measure(session, &mut self.text);
        if copies {
            self.clipboard = session.clipboard().to_vec();
        }
        Ok(())
    }

    /// What the panels should show, as JSON.
    pub fn state(&mut self, id: u32) -> Result<String, JsError> {
        match self.sessions.get_mut(&id) {
            Some(session) => serde_json::to_string(&session.state()).map_err(error),
            None => Ok("null".into()),
        }
    }

    /// Draws a frame and returns the number of objects drawn. The pixels are then at
    /// `pixels_ptr`, `width * height * 4` bytes long. `ratio` is device pixels per point.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        id: u32,
        scale: f64,
        tx: f64,
        ty: f64,
        width: u16,
        height: u16,
        ratio: f64,
        dark: bool,
        pixel_preview: bool,
    ) -> u32 {
        let session = self.sessions.get(&id);
        let marks = session.map_or_else(Vec::new, |s| s.marks(scale / ratio.max(0.1)));
        let grid = session.and_then(|s| s.settings().show_grid.then_some(s.settings().grid));
        let screen = Screen {
            marks: &marks,
            grid,
            pixel_preview,
            pasteboard: (!dark).then_some(Color([0xd6, 0xd6, 0xda, 0xff])),
            ratio,
            hide: self.editing.filter(|e| e.0 == id).map(|e| e.1),
        };
        let view = View { scale, tx, ty };
        self.renderer.render(
            session.map(Session::document),
            &mut self.text,
            view,
            width,
            height,
            &screen,
        )
    }

    /// Adds a font file.
    pub fn add_font(&mut self, data: Vec<u8>) {
        self.text.add_font(data);
        for session in self.sessions.values_mut() {
            measure(session, &mut self.text);
        }
    }

    /// Font families a document uses that have not been added, as JSON.
    pub fn missing_fonts(&mut self, id: u32) -> Result<String, JsError> {
        let mut names = Vec::new();
        if let Some(session) = self.sessions.get(&id) {
            visit(&session.document().layers, &mut |node| {
                if let Content::Text { text, .. } = &node.content {
                    names.push(text.font.clone());
                }
            });
        }
        names.sort();
        names.dedup();
        names.retain(|n| !self.text.has_family(n));
        serde_json::to_string(&names).map_err(error)
    }

    /// Hides the text object being typed into; 0 shows it again.
    pub fn set_editing(&mut self, id: u32, node: f64) {
        self.editing = (node > 0.0).then_some((id, node as NodeId));
    }

    /// Places a picture file in the middle of the canvas, shrunk if it is larger than it.
    pub fn place_image(&mut self, id: u32, bytes: Vec<u8>, name: &str) -> Result<(), JsError> {
        let Some(session) = self.sessions.get_mut(&id) else {
            return Ok(());
        };
        let asset = decode(bytes)?;
        let (w, h) = (f64::from(asset.width), f64::from(asset.height));
        let canvas = session.document().canvas();
        let k = (canvas.width() / w).min(canvas.height() / h).min(1.0);
        let middle = session.middle();
        let document = session.document_mut();
        let image = document.add_image(asset);
        let spec = ImageSpec {
            image,
            width: w * k,
            height: h * k,
            crop: Rect::new(0.0, 0.0, w, h),
        };
        let mut node = document.new_node(name, Content::Image { image: spec });
        node.transform = Affine::translate((
            (middle.x - w * k / 2.0).round(),
            (middle.y - h * k / 2.0).round(),
        ));
        session.place("Place picture", vec![node]);
        Ok(())
    }

    /// Start of the last frame in the module's memory.
    pub fn pixels_ptr(&self) -> *const u8 {
        self.renderer.pixels().as_ptr()
    }

    /// The color of a pixel of the last frame, as `[r, g, b, a]`; empty if outside it.
    pub fn pick(&self, x: f64, y: f64) -> Vec<u8> {
        self.renderer
            .pixel(x, y)
            .map_or_else(Vec::new, |c| c.0.to_vec())
    }

    /// A small picture of a document: straight RGBA preceded by nothing, `size` returned first
    /// as two little-endian 16 bit numbers. Empty if it cannot be made.
    pub fn thumbnail(&mut self, id: u32, node: f64, side: f64) -> Vec<u8> {
        let Some(session) = self.sessions.get(&id) else {
            return Vec::new();
        };
        let mut document = session.document().clone();
        // Show one layer alone, on a clear canvas.
        document.layers.retain(|l| l.id == node as u64);
        document.background = Color::CLEAR;
        let scale = side / document.width.max(document.height);
        match self.renderer.export(&document, &mut self.text, scale, None) {
            Some((w, h, pixels)) => {
                let mut out = Vec::with_capacity(pixels.len() + 4);
                out.extend((w as u16).to_le_bytes());
                out.extend((h as u16).to_le_bytes());
                out.extend(pixels);
                out
            }
            None => Vec::new(),
        }
    }
}

fn visit(nodes: &[std::sync::Arc<Node>], each: &mut impl FnMut(&Node)) {
    for node in nodes {
        each(node);
        visit(node.children(), each);
    }
}

/// Records the size of every text, which selecting and aligning need.
fn measure(session: &mut Session, text: &mut TextEngine) {
    let mut changes = Vec::new();
    visit(&session.document().layers, &mut |node| {
        if let Content::Text { text: spec, .. } = &node.content {
            let size = text.layout(spec).size;
            if size != spec.measured && size != (0.0, 0.0) {
                changes.push((node.id, size));
            }
        }
    });
    for (node, size) in changes {
        session.document_mut().update(node, |n| {
            if let Content::Text { text, .. } = &mut n.content {
                text.measured = size;
            }
        });
    }
}

/// Reads a PNG, JPEG, GIF or WebP file, keeping the original bytes.
fn decode(bytes: Vec<u8>) -> Result<ImageAsset, JsError> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(error)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_PIXELS);
    limits.max_image_height = Some(MAX_PIXELS);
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
