//! What the interface's drawing worker can call. It holds the open documents.

use flare_model::{Document, sample};
use flare_render::{Renderer, View};
use std::collections::HashMap;
use wasm_bindgen::prelude::*;

/// Open documents and the renderer. The interface chooses the document numbers.
#[wasm_bindgen]
#[derive(Default)]
pub struct Engine {
    documents: HashMap<u32, Document>,
    renderer: Renderer,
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
        self.documents.insert(id, document);
    }

    /// Forgets a document.
    pub fn close(&mut self, id: u32) {
        self.documents.remove(&id);
    }

    /// Draws a frame and returns the number of objects drawn. The pixels are then at
    /// `pixels_ptr`, `width * height * 4` bytes long.
    pub fn render(
        &mut self,
        id: u32,
        scale: f64,
        tx: f64,
        ty: f64,
        width: u16,
        height: u16,
    ) -> u32 {
        let view = View { scale, tx, ty };
        self.renderer
            .render(self.documents.get(&id), view, width, height)
    }

    /// Start of the last frame in the module's memory.
    pub fn pixels_ptr(&self) -> *const u8 {
        self.renderer.pixels().as_ptr()
    }
}
