//! What the interface's drawing worker can call. It holds the open documents.

use flare_edit::{Command, Modifiers, Session};
use flare_model::kurbo::Point;
use flare_model::{Color, Document, Node, sample};
use flare_render::{NoText, Renderer, Screen, View};
use std::collections::HashMap;
use wasm_bindgen::prelude::*;

/// Open documents, the renderer and the clipboard. The interface chooses the document numbers.
#[wasm_bindgen]
#[derive(Default)]
pub struct Engine {
    sessions: HashMap<u32, Session>,
    renderer: Renderer,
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
        };
        let view = View { scale, tx, ty };
        self.renderer.render(
            session.map(Session::document),
            &mut NoText,
            view,
            width,
            height,
            &screen,
        )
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
        match self.renderer.export(&document, &mut NoText, scale, None) {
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
