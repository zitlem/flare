//! What the interface's drawing worker can call. It holds the open documents.

use flare_edit::{Clipboard, Command, Modifiers, Session};
use flare_format::{Encoded, Pixels, decode};
use flare_model::kurbo::Point;
use flare_model::kurbo::{Affine, Rect};
use flare_model::{
    Color, Content, Document, ImageSpec, Node, NodeId, Optimize, Paint, Raster, Style, TextAlign,
    TextSpec, sample,
};
use flare_render::{MAX_AREA, Renderer, Screen, View};
use flare_text::TextEngine;
use std::collections::HashMap;
use wasm_bindgen::prelude::*;

/// Open documents, the renderer and the clipboard. The interface chooses the document numbers.
#[wasm_bindgen]
#[derive(Default)]
pub struct Engine {
    sessions: HashMap<u32, Session>,
    /// Each document's bitmaps as they were last saved.
    encoded: HashMap<u32, Encoded>,
    renderer: Renderer,
    text: TextEngine,
    /// The text object being typed, hidden while the interface shows it.
    editing: Option<(u32, NodeId)>,
    /// Shared by all documents.
    clipboard: Clipboard,
    /// How the copied objects look, for the system clipboard.
    copied: Option<Pixels>,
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
    pub fn open(&mut self, id: u32, width: f64, height: f64, sample_objects: usize, ppi: f64) {
        let mut document = if sample_objects == 0 {
            Document::new(width, height)
        } else {
            sample::scene(width, height, sample_objects)
        };
        document.ppi = flare_model::usable_ppi(ppi);
        self.sessions.insert(id, Session::new(document));
    }

    /// Forgets a document.
    pub fn close(&mut self, id: u32) {
        self.sessions.remove(&id);
        self.encoded.remove(&id);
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
        locked: bool,
        zoom: f64,
    ) {
        let Some(session) = self.sessions.get_mut(&id) else {
            return;
        };
        let (p, mods) = (Point::new(x, y), Modifiers { shift, alt, locked });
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
        if matches!(command, Command::FlattenToBitmap) {
            flatten(session, &mut self.renderer, &mut self.text);
        } else if matches!(command, Command::ConvertToPath) {
            session.convert_to_paths(&mut self.text);
        } else {
            let mark = session.mark();
            session.run(command);
            session.record(mark, json);
        }
        measure(session, &mut self.text);
        if copies {
            self.clipboard = session.clipboard().clone();
            self.copied = picture(&mut self.renderer, &mut self.text, &self.clipboard);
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
            onion: session.is_some_and(|s| s.settings().onion),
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
        let mut names = self
            .sessions
            .get(&id)
            .map_or_else(Vec::new, |s| flare_text::families_needed(s.document()));
        names.retain(|n| !self.text.has_family(n));
        serde_json::to_string(&names).map_err(error)
    }

    /// Font families the texts name that could not be loaded, as JSON.
    pub fn absent_fonts(&mut self, id: u32) -> Result<String, JsError> {
        let mut names = self
            .sessions
            .get(&id)
            .map_or_else(Vec::new, |s| flare_text::families_named(s.document()));
        names.retain(|n| !self.text.has_family(n));
        serde_json::to_string(&names).map_err(error)
    }

    /// Hides the text object being typed into; 0 shows it again.
    pub fn set_editing(&mut self, id: u32, node: f64) {
        self.editing = (node > 0.0).then_some((id, node as NodeId));
    }

    /// The pages that can be printed, as JSON: `[{index, width, height, ppi}, …]`.
    pub fn print_pages(&self, id: u32) -> String {
        let Some(session) = self.sessions.get(&id) else {
            return "[]".into();
        };
        let document = session.document();
        let pages: Vec<_> = document
            .page_list()
            .into_iter()
            .enumerate()
            .filter(|(_, (_, master, symbol))| !master && !symbol)
            .map(|(index, _)| {
                let mut page = document.clone();
                page.go_to_page(index);
                serde_json::json!({
                    "index": index, "width": page.width, "height": page.height, "ppi": page.ppi,
                })
            })
            .collect();
        serde_json::Value::Array(pages).to_string()
    }

    /// One page as a PNG on white, for printing.
    pub fn print_page(&mut self, id: u32, index: usize, scale: f64) -> Result<Vec<u8>, JsError> {
        let session = self
            .sessions
            .get(&id)
            .ok_or_else(|| JsError::new("no such drawing"))?;
        let mut page = session.document().clone();
        page.go_to_page(index);
        flare_format::export(&mut self.renderer, &mut self.text, &page, "png", scale, 90)
            .map_err(error)
    }

    /// Runs a script on a drawing and returns JSON: `log`, `error` and `selection`. Meant
    /// for a throwaway copy of the engine, which can be stopped if the script runs too long.
    pub fn run_script(&mut self, id: u32, source: &str) -> Result<String, JsError> {
        let session = self
            .sessions
            .get_mut(&id)
            .ok_or_else(|| JsError::new("no such drawing"))?;
        let report = flare_script::run(session, source);
        measure(session, &mut self.text);
        let selection = session.selection();
        Ok(serde_json::json!({
            "log": report.log, "error": report.error, "selection": selection,
        })
        .to_string())
    }

    /// The drawing alone, to hand to a copy of the engine and back.
    pub fn snapshot(&self, id: u32) -> Result<Vec<u8>, JsError> {
        let session = self
            .sessions
            .get(&id)
            .ok_or_else(|| JsError::new("no such drawing"))?;
        // No picture of it is needed.
        let preview = Pixels {
            width: 1,
            height: 1,
            rgba: vec![0; 4],
        };
        flare_format::save(session.document(), &preview).map_err(error)
    }

    /// Opens a snapshot in the engine copy, with what is selected.
    pub fn open_snapshot(
        &mut self,
        id: u32,
        bytes: Vec<u8>,
        selection: &str,
    ) -> Result<(), JsError> {
        let opened = flare_format::open(bytes, "snapshot.fl.png").map_err(error)?;
        let mut session = Session::new(opened.document);
        for node in serde_json::from_str::<Vec<NodeId>>(selection).map_err(error)? {
            session.run(Command::Select {
                id: node,
                add: true,
            });
        }
        measure(&mut session, &mut self.text);
        self.sessions.insert(id, session);
        Ok(())
    }

    /// Takes back what a script made of a drawing, as one step to undo.
    pub fn apply_snapshot(
        &mut self,
        id: u32,
        bytes: Vec<u8>,
        selection: &str,
    ) -> Result<(), JsError> {
        let Some(session) = self.sessions.get_mut(&id) else {
            return Ok(());
        };
        let opened = flare_format::open(bytes, "snapshot.fl.png").map_err(error)?;
        let selection = serde_json::from_str(selection).map_err(error)?;
        session.replace_document("Run command", opened.document, selection);
        self.renderer.forget_pictures();
        measure(session, &mut self.text);
        Ok(())
    }

    /// The selected objects' numbers, as JSON.
    pub fn selected(&self, id: u32) -> String {
        let selection = self.sessions.get(&id).map(Session::selection);
        serde_json::to_string(&selection.unwrap_or_default()).unwrap_or_default()
    }

    /// The last `count` history steps as a script.
    pub fn history_script(&self, id: u32, count: usize) -> String {
        self.sessions
            .get(&id)
            .map_or_else(String::new, |s| s.script(count))
    }

    /// The words of every text on the current page, as JSON: `[[number, words], …]`.
    pub fn texts(&self, id: u32) -> Result<String, JsError> {
        let mut out: Vec<(NodeId, String)> = Vec::new();
        if let Some(session) = self.sessions.get(&id) {
            visit(&session.document().layers, &mut |node| {
                if let Content::Text { text, .. } = &node.content {
                    out.push((node.id, text.text.clone()));
                }
            });
        }
        serde_json::to_string(&out).map_err(error)
    }

    /// Places a picture file in the middle of the canvas, shrunk if it is larger than it.
    pub fn place_image(&mut self, id: u32, bytes: Vec<u8>, name: &str) -> Result<(), JsError> {
        let Some(session) = self.sessions.get_mut(&id) else {
            return Ok(());
        };
        let drawing = if flare_format::is_svg(&bytes) {
            Some(flare_format::import_svg(&bytes).map_err(error)?.0)
        } else if bytes.starts_with(b"8BPS") {
            Some(flare_format::import_psd(&bytes).map_err(error)?.0)
        } else if bytes.starts_with(b"%PDF") {
            Some(flare_format::import_pdf(&bytes).map_err(error)?.0)
        } else {
            None
        };
        if let Some(drawing) = drawing {
            place_drawing(session, &drawing, name);
            measure(session, &mut self.text);
            return Ok(());
        }
        let asset = decode(bytes).map_err(error)?;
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
            nine: None,
        };
        let mut node = document.new_node(name, Content::Image { image: spec });
        node.transform = Affine::translate((
            (middle.x - w * k / 2.0).round(),
            (middle.y - h * k / 2.0).round(),
        ));
        session.place("Place picture", vec![node]);
        Ok(())
    }

    /// Places an SVG piece with its middle at `x`, `y`, or in the middle of the view when
    /// they are not numbers.
    pub fn place_art(
        &mut self,
        id: u32,
        bytes: Vec<u8>,
        name: &str,
        x: f64,
        y: f64,
    ) -> Result<(), JsError> {
        let Some(session) = self.sessions.get_mut(&id) else {
            return Ok(());
        };
        let drawing = flare_format::import_svg(&bytes).map_err(error)?.0;
        let middle = if x.is_finite() && y.is_finite() {
            Point::new(x, y)
        } else {
            session.middle()
        };
        let corner = Affine::translate((
            (middle.x - drawing.width / 2.0).round(),
            (middle.y - drawing.height / 2.0).round(),
        ));
        if let Some(group) = drawing_group(session, &drawing, name, corner) {
            session.place("Place clipart", vec![group]);
        }
        measure(session, &mut self.text);
        Ok(())
    }

    /// Places a scene behind everything, over the whole page, in place of the scene before.
    pub fn place_scene(&mut self, id: u32, bytes: Vec<u8>, name: &str) -> Result<(), JsError> {
        let Some(session) = self.sessions.get_mut(&id) else {
            return Ok(());
        };
        let drawing = flare_format::import_svg(&bytes).map_err(error)?.0;
        let canvas = session.document().canvas();
        let corner = Affine::translate((
            (canvas.center().x - drawing.width / 2.0).round(),
            (canvas.center().y - drawing.height / 2.0).round(),
        ));
        if let Some(group) = drawing_group(session, &drawing, name, corner) {
            session.place_backdrop(group);
        }
        measure(session, &mut self.text);
        Ok(())
    }

    /// The placeholder at a document point, as `[number, x0, y0, x1, y1]`; empty if none.
    pub fn slot_at(&self, id: u32, x: f64, y: f64) -> Vec<f64> {
        self.sessions
            .get(&id)
            .and_then(|s| s.slot_at(Point::new(x, y)))
            .map_or_else(Vec::new, |(slot, b)| {
                vec![slot as f64, b.x0, b.y0, b.x1, b.y1]
            })
    }

    /// Puts a picture or piece of art into a placeholder, as one step to undo. With `slot` 0
    /// it goes into the chosen one, and false means there is none.
    pub fn fill_slot(
        &mut self,
        id: u32,
        slot: f64,
        bytes: Vec<u8>,
        name: &str,
    ) -> Result<bool, JsError> {
        let Some(session) = self.sessions.get(&id) else {
            return Ok(false);
        };
        let slot = if slot > 0.0 {
            Some(slot as NodeId)
        } else {
            session.chosen_slot()
        };
        let Some(slot) = slot else {
            return Ok(false);
        };
        let before = session.selection().to_vec();
        let mark = session.mark();
        self.place_image(id, bytes, name)?;
        let Some(session) = self.sessions.get_mut(&id) else {
            return Ok(false);
        };
        let Some(&placed) = session.selection().first() else {
            return Ok(false);
        };
        session.fill_placeholder(slot, placed, before);
        session.join_steps("Fill placeholder", mark);
        measure(session, &mut self.text);
        Ok(true)
    }

    /// Replaces the selected picture with shapes traced from it: `colors` of them, or only
    /// the dark lines with 0. `shaded` fills with gradients where the picture changes evenly.
    pub fn trace(
        &mut self,
        id: u32,
        colors: u32,
        shaded: bool,
        clear: bool,
    ) -> Result<(), JsError> {
        let Some(session) = self.sessions.get_mut(&id) else {
            return Ok(());
        };
        let document = session.document();
        let picture = match session.selection() {
            &[one] => document
                .node(one)
                .filter(|n| matches!(n.content, Content::Image { .. } | Content::Bitmap { .. })),
            _ => None,
        };
        let (Some(picture), Some(area)) = (picture, session.selection_bounds()) else {
            return Err(JsError::new("Select one picture to trace."));
        };
        let mut alone = picture.clone();
        alone.transform =
            Affine::translate(-area.origin().to_vec2()) * document.world_transform(alone.id);
        let mut cut = Document::new(area.width().ceil(), area.height().ceil());
        cut.background = Color::CLEAR;
        cut.images = document.images.clone();
        let layer = cut.layers[0].id;
        cut.insert(Some(layer), None, std::sync::Arc::new(alone));
        // Larger than this takes long on an old computer and adds only specks.
        let scale = (1000.0 / area.width().max(area.height())).min(1.0);
        let Some((width, height, rgba)) = self.renderer.export(&cut, &mut self.text, scale, None)
        else {
            return Err(JsError::new("The picture is too large to trace."));
        };
        let pixels = Pixels {
            width,
            height,
            rgba,
        };
        let drawing =
            flare_format::trace(&pixels, colors as usize, shaded, clear).map_err(error)?;
        let back = Affine::translate(area.origin().to_vec2()) * Affine::scale(1.0 / scale);
        let Some(group) = drawing_group(session, &drawing, "Traced picture", back) else {
            return Err(JsError::new("No shapes were found in the picture."));
        };
        let mark = session.mark();
        session.run(Command::Delete);
        session.place("Picture to shapes", vec![group]);
        session.join_steps("Picture to shapes", mark);
        Ok(())
    }

    /// Opens a file as a new document. Returns JSON: `kind` and `warnings`.
    pub fn open_file(&mut self, id: u32, bytes: Vec<u8>, name: &str) -> Result<String, JsError> {
        let opened = flare_format::open(bytes, name).map_err(error)?;
        let mut session = Session::new(opened.document);
        measure(&mut session, &mut self.text);
        self.sessions.insert(id, session);
        let report = serde_json::json!({ "kind": opened.kind, "warnings": opened.warnings });
        Ok(report.to_string())
    }

    /// The document as a `.fl.png`.
    pub fn save(&mut self, id: u32) -> Result<Vec<u8>, JsError> {
        self.save_previewed(id, f64::from(flare_format::MAX_SIDE))
    }

    /// The document as a `.fl.png` to recover from. Nobody looks at its picture, so that is
    /// small, which saves drawing and packing the whole canvas every few seconds.
    pub fn autosave(&mut self, id: u32) -> Result<Vec<u8>, JsError> {
        self.save_previewed(id, 512.0)
    }

    /// The drawing written with settings given as JSON (an `Optimize`).
    pub fn export(&mut self, id: u32, settings: &str, scale: f64) -> Result<Vec<u8>, JsError> {
        let options: Optimize = serde_json::from_str(settings).map_err(error)?;
        let session = self
            .sessions
            .get(&id)
            .ok_or_else(|| JsError::new("no such drawing"))?;
        flare_format::export_optimized(
            &mut self.renderer,
            &mut self.text,
            session.document(),
            &options,
            scale,
        )
        .map_err(error)
    }

    /// The files of an HTML prototype: for each, the length of its name, the name, the length
    /// of its contents and the contents, lengths as four little-endian bytes.
    pub fn export_prototype(&mut self, id: u32, scale: f64) -> Result<Vec<u8>, JsError> {
        let session = self
            .sessions
            .get(&id)
            .ok_or_else(|| JsError::new("no such drawing"))?;
        let files = flare_format::web_prototype(
            &mut self.renderer,
            &mut self.text,
            session.document(),
            scale,
        )
        .map_err(error)?;
        pack(files)
    }

    /// The slices as an HTML table ("table") or a sprite sheet ("sprites"), packed like the
    /// prototype's files. `settings` is an `Optimize` for slices without their own.
    pub fn export_web_slices(
        &mut self,
        id: u32,
        kind: &str,
        settings: &str,
        scale: f64,
    ) -> Result<Vec<u8>, JsError> {
        let options: Optimize = serde_json::from_str(settings).map_err(error)?;
        let session = self
            .sessions
            .get(&id)
            .ok_or_else(|| JsError::new("no such drawing"))?;
        let files = flare_format::web_slices(
            &mut self.renderer,
            &mut self.text,
            session.document(),
            kind,
            &options,
            scale,
        )
        .map_err(error)?;
        pack(files)
    }

    /// One slice of the current page. Without settings, its own are used, or else the usual.
    pub fn export_slice(
        &mut self,
        id: u32,
        index: usize,
        settings: &str,
        scale: f64,
    ) -> Result<Vec<u8>, JsError> {
        let session = self
            .sessions
            .get(&id)
            .ok_or_else(|| JsError::new("no such drawing"))?;
        let slice = session
            .document()
            .slices
            .get(index)
            .ok_or_else(|| JsError::new("no such slice"))?;
        let options = if settings.is_empty() {
            slice.optimize.clone().unwrap_or_default()
        } else {
            serde_json::from_str(settings).map_err(error)?
        };
        let document = flare_format::cropped(session.document(), slice.area);
        flare_format::export_optimized(
            &mut self.renderer,
            &mut self.text,
            &document,
            &options,
            scale,
        )
        .map_err(error)
    }

    /// Fills the selection with a repeated picture.
    pub fn add_pattern(&mut self, id: u32, bytes: Vec<u8>) -> Result<(), JsError> {
        let Some(session) = self.sessions.get_mut(&id) else {
            return Ok(());
        };
        let asset = decode(bytes).map_err(error)?;
        let image = session.document_mut().add_image(asset);
        session.run(Command::SetFill {
            paint: Some(Paint::Pattern { image, scale: 1.0 }),
        });
        Ok(())
    }

    /// Stamps a picture along the selected lines and the next brush strokes.
    pub fn add_hose(&mut self, id: u32, bytes: Vec<u8>) -> Result<(), JsError> {
        let Some(session) = self.sessions.get_mut(&id) else {
            return Ok(());
        };
        let asset = decode(bytes).map_err(error)?;
        let image = session.document_mut().add_image(asset);
        session.run(Command::HosePicture { image });
        Ok(())
    }

    /// The selected objects as SVG, cut to their size. Empty with nothing selected.
    pub fn selection_svg(&mut self, id: u32) -> Result<String, JsError> {
        let Some(session) = self.sessions.get(&id) else {
            return Ok(String::new());
        };
        let nodes: Vec<Node> = session
            .selection()
            .iter()
            .filter_map(|&n| {
                let mut node = session.document().node(n)?.clone();
                node.transform = session.document().world_transform(n);
                Some(node)
            })
            .collect();
        let clipboard = Clipboard {
            nodes,
            images: session.document().images.clone(),
        };
        match cut_out(&clipboard, 0.0) {
            Some(document) => flare_format::svg(&document, &mut self.text).map_err(error),
            None => Ok(String::new()),
        }
    }

    /// The parent colors of what is selected, as JSON, for the recoloring swatches.
    pub fn colors(&self, id: u32) -> Result<String, JsError> {
        let colors = self
            .sessions
            .get(&id)
            .map_or_else(Vec::new, Session::colors);
        serde_json::to_string(&colors).map_err(error)
    }

    /// One frame of the current page as a PNG, its longer side `side` pixels, or at its own
    /// size with 0.
    pub fn frame(&mut self, id: u32, index: usize, side: u32) -> Result<Vec<u8>, JsError> {
        let session = self
            .sessions
            .get(&id)
            .ok_or_else(|| JsError::new("no such drawing"))?;
        let mut document = session.document().clone();
        document.go_to_state(index);
        let scale = if side == 0 {
            1.0
        } else {
            f64::from(side) / document.width.max(document.height)
        };
        flare_format::export(
            &mut self.renderer,
            &mut self.text,
            &document,
            "png",
            scale,
            90,
        )
        .map_err(error)
    }

    /// How long each frame of the current page shows, in milliseconds, as JSON.
    pub fn delays(&self, id: u32) -> Result<String, JsError> {
        let delays = self
            .sessions
            .get(&id)
            .map_or_else(Vec::new, |s| s.document().delays());
        serde_json::to_string(&delays).map_err(error)
    }

    /// CSS for the first selected object.
    pub fn selection_css(&self, id: u32) -> String {
        self.sessions
            .get(&id)
            .and_then(|s| s.document().node(*s.selection().first()?))
            .map_or_else(String::new, flare_format::css)
    }

    /// The last copied objects as a picture: width and height as four little-endian bytes each,
    /// then RGBA. Empty if nothing new was copied.
    pub fn copied_picture(&self) -> Vec<u8> {
        self.copied.as_ref().map_or_else(Vec::new, |p| {
            let mut out = Vec::with_capacity(p.rgba.len() + 8);
            out.extend(p.width.to_le_bytes());
            out.extend(p.height.to_le_bytes());
            out.extend(&p.rgba);
            out
        })
    }

    /// Pastes a picture from the system clipboard. If it is the one Flare put there, the copied
    /// objects are pasted instead, still editable.
    pub fn paste_picture(&mut self, id: u32, bytes: Vec<u8>) -> Result<(), JsError> {
        let ours = self.copied.as_ref().is_some_and(|copied| {
            decode(bytes.clone()).is_ok_and(|a| {
                let difference: u64 = a
                    .rgba
                    .iter()
                    .zip(&copied.rgba)
                    .map(|(&x, &y)| u64::from(x.abs_diff(y)))
                    .sum();
                // The system may round colors slightly on the way.
                (a.width, a.height) == (copied.width, copied.height)
                    && difference <= 4 * copied.rgba.len() as u64
            })
        });
        if ours {
            self.command(id, r#"{"cmd":"paste"}"#)
        } else {
            self.place_image(id, bytes, "Pasted picture")
        }
    }

    /// Puts text copied from another program in the middle of the canvas.
    pub fn place_text(&mut self, id: u32, words: &str) {
        let Some(session) = self.sessions.get_mut(&id) else {
            return;
        };
        let middle = session.middle();
        let settings = session.settings();
        let spec = TextSpec {
            text: words.chars().take(100_000).collect(),
            font: settings.font.clone(),
            weight: 400,
            italic: false,
            size: settings.text_size,
            line_height: 1.2,
            spacing: 0.0,
            align: TextAlign::Left,
            underline: false,
            width: None,
            along: None,
            runs: Vec::new(),
            measured: (0.0, 0.0),
            options: Default::default(),
        };
        let fill = settings
            .style
            .fill
            .clone()
            .or_else(|| Some(Paint::solid(Color::BLACK)));
        let size = self.text.layout(&spec).size;
        let name: String = words
            .lines()
            .next()
            .unwrap_or("Text")
            .chars()
            .take(30)
            .collect();
        let content = Content::Text {
            text: spec,
            style: Style { fill, stroke: None },
        };
        let mut node = session.document_mut().new_node(&name, content);
        node.transform = Affine::translate((
            (middle.x - size.0 / 2.0).round(),
            (middle.y - size.1 / 2.0).round(),
        ));
        session.place("Paste text", vec![node]);
        measure(session, &mut self.text);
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
        document.set_master(false);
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

impl Engine {
    /// The document as a `.fl.png` whose picture is at most `side` pixels long.
    fn save_previewed(&mut self, id: u32, side: f64) -> Result<Vec<u8>, JsError> {
        let session = self
            .sessions
            .get(&id)
            .ok_or_else(|| JsError::new("no such drawing"))?;
        let document = session.document();
        // The preview shows the first page.
        let first = document.first_page();
        // The preview of a very large canvas is made smaller.
        let longest = first.width.max(first.height);
        let by_side = side / longest;
        let by_area = (MAX_AREA as f64 / (first.width * first.height)).sqrt();
        // A little under the limit, so that rounding cannot pass it.
        let scale = (by_side.min(by_area) * 0.999).min(1.0);
        let (width, height, rgba) = self
            .renderer
            .export(&first, &mut self.text, scale, None)
            .ok_or_else(|| JsError::new("the canvas cannot be drawn"))?;
        let preview = Pixels {
            width,
            height,
            rgba,
        };
        flare_format::save_with(document, &preview, self.encoded.entry(id).or_default())
            .map_err(error)
    }
}

/// Gives every picture in a node, and inside it, its number in another document.
fn renumber(node: &mut Node, numbers: &HashMap<u32, u32>) {
    if let Content::Image { image } = &mut node.content
        && let Some(&new) = numbers.get(&image.image)
    {
        image.image = new;
    }
    if let Some(children) = node.children_mut() {
        for child in children {
            renumber(std::sync::Arc::make_mut(child), numbers);
        }
    }
}

/// Places another drawing's objects as one group in the middle of the canvas.
fn place_drawing(session: &mut Session, drawing: &Document, name: &str) {
    let middle = session.middle();
    let corner = Affine::translate((
        (middle.x - drawing.width / 2.0).round(),
        (middle.y - drawing.height / 2.0).round(),
    ));
    if let Some(group) = drawing_group(session, drawing, name, corner) {
        session.place("Import SVG", vec![group]);
    }
}

/// What is on a drawing's layers as one group, with its pictures brought into the session.
/// None when there is nothing.
fn drawing_group(
    session: &mut Session,
    drawing: &Document,
    name: &str,
    transform: Affine,
) -> Option<Node> {
    let document = session.document_mut();
    let numbers: HashMap<u32, u32> = drawing
        .images
        .iter()
        .map(|(&old, asset)| {
            let new = document.images.keys().next_back().map_or(1, |k| k + 1);
            document.images.insert(new, asset.clone());
            (old, new)
        })
        .collect();
    let mut children = Vec::new();
    for node in drawing.layers.iter().flat_map(|l| l.children()) {
        let mut copy = document.duplicate(node);
        renumber(&mut copy, &numbers);
        children.push(std::sync::Arc::new(copy));
    }
    if children.is_empty() {
        return None;
    }
    let mut group = document.new_node(
        name,
        Content::Group {
            children,
            layer: false,
        },
    );
    group.transform = transform;
    Some(group)
}

/// For each file, the length of its name, the name, the length of its contents and the
/// contents, lengths as four little-endian bytes.
fn pack(files: Vec<flare_format::File>) -> Result<Vec<u8>, JsError> {
    let mut out = Vec::new();
    for (name, bytes) in files {
        for part in [name.as_bytes(), &bytes] {
            let length = u32::try_from(part.len()).map_err(|_| JsError::new("too large"))?;
            out.extend(length.to_le_bytes());
            out.extend_from_slice(part);
        }
    }
    Ok(out)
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

/// A document of just the copied objects, clear around them and `margin` larger than they are.
fn cut_out(clipboard: &Clipboard, margin: f64) -> Option<Document> {
    let area = clipboard
        .nodes
        .iter()
        .filter_map(|n| n.bounds(Affine::IDENTITY))
        .reduce(|a, b| a.union(b))?
        .inflate(margin, margin)
        .expand();
    let mut document = Document::new(area.width(), area.height());
    document.background = Color::CLEAR;
    document.images = clipboard.images.clone();
    let layer = document.layers[0].id;
    for node in &clipboard.nodes {
        let mut node = node.clone();
        node.transform = Affine::translate(-area.origin().to_vec2()) * node.transform;
        document.insert(Some(layer), None, std::sync::Arc::new(node));
    }
    Some(document)
}

/// The copied objects as pixels, with room for outlines.
fn picture(
    renderer: &mut Renderer,
    text: &mut TextEngine,
    clipboard: &Clipboard,
) -> Option<Pixels> {
    let document = cut_out(clipboard, 8.0)?;
    let (width, height, rgba) = renderer.export(&document, text, 1.0, None)?;
    Some(Pixels {
        width,
        height,
        rgba,
    })
}

/// Draws the selection and puts a bitmap of it in its place.
fn flatten(session: &mut Session, renderer: &mut Renderer, text: &mut TextEngine) {
    let document = session.document();
    let nodes: Vec<Node> = session
        .selection()
        .iter()
        .filter_map(|&id| {
            let mut node = document.node(id)?.clone();
            node.transform = document.world_transform(id);
            Some(node)
        })
        .collect();
    let Some(bounds) = session.selection_bounds() else {
        return;
    };
    // The same margin and rounding as the picture itself.
    let area = bounds.inflate(8.0, 8.0).expand();
    if (area.width() * area.height()) > flare_edit::MAX_PAINT as f64 {
        return;
    }
    let mut cut = Document::new(area.width(), area.height());
    cut.background = Color::CLEAR;
    cut.images = document.images.clone();
    let layer = cut.layers[0].id;
    for mut node in nodes {
        node.transform = Affine::translate(-area.origin().to_vec2()) * node.transform;
        cut.insert(Some(layer), None, std::sync::Arc::new(node));
    }
    if let Some((width, height, rgba)) = renderer.export(&cut, text, 1.0, None) {
        session.replace_with_bitmap(Raster::from_rgba(width, height, &rgba), area);
    }
}
