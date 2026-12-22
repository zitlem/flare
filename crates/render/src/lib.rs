//! Draws a document into an RGBA buffer. The same code serves the screen and, later, export.

use flare_model::{Color, Document, Fill, kurbo};
use kurbo::{Affine, Rect, Shape as _};
use vello_cpu::peniko::{self, Gradient};
use vello_cpu::{Pixmap, RenderContext, Resources};

/// The area around the canvas.
pub const PASTEBOARD: Color = Color([0x33, 0x33, 0x36, 0xff]);

/// Maps document to buffer pixels: `pixel = document * scale + (tx, ty)`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// Buffer pixels per document pixel.
    pub scale: f64,
    /// Buffer x of the document origin.
    pub tx: f64,
    /// Buffer y of the document origin.
    pub ty: f64,
}

impl View {
    fn is_usable(self) -> bool {
        self.scale.is_finite() && self.scale > 0.0 && self.tx.is_finite() && self.ty.is_finite()
    }
}

/// Keeps its buffers between frames. Nothing drawn is cached: each frame reads the objects.
pub struct Renderer {
    context: RenderContext,
    resources: Resources,
    pixmap: Pixmap,
}

impl Default for Renderer {
    fn default() -> Self {
        Self::new()
    }
}

fn paint(Color([r, g, b, a]): Color) -> peniko::Color {
    peniko::Color::from_rgba8(r, g, b, a)
}

impl Renderer {
    /// A renderer with a one pixel buffer; it grows on the first frame.
    pub fn new() -> Self {
        Renderer {
            context: RenderContext::new(1, 1),
            resources: Resources::new(),
            pixmap: Pixmap::new(1, 1),
        }
    }

    /// The last frame: `width * height * 4` bytes, opaque RGBA.
    pub fn pixels(&self) -> &[u8] {
        self.pixmap.data_as_u8_slice()
    }

    /// Draws a frame and returns the number of objects drawn. With no document, or an unusable
    /// view, only the pasteboard is drawn.
    pub fn render(
        &mut self,
        document: Option<&Document>,
        view: View,
        width: u16,
        height: u16,
    ) -> u32 {
        let (width, height) = (width.max(1), height.max(1));
        if (self.context.width(), self.context.height()) != (width, height) {
            self.context = RenderContext::new(width, height);
            self.pixmap = Pixmap::new(width, height);
        }
        let context = &mut self.context;
        context.reset();
        let screen = Rect::new(0.0, 0.0, width.into(), height.into());
        context.set_paint(paint(PASTEBOARD));
        context.fill_rect(&screen);

        let mut drawn = 0;
        if let Some(document) = document.filter(|_| view.is_usable()) {
            let transform = Affine::new([view.scale, 0.0, 0.0, view.scale, view.tx, view.ty]);
            let canvas = document.canvas();
            // The part of the canvas that is on screen, in document pixels.
            let shown = transform
                .inverse()
                .transform_rect_bbox(screen)
                .intersect(canvas);
            if shown.width() > 0.0 && shown.height() > 0.0 {
                context.set_transform(transform);
                context.set_paint(paint(document.background()));
                context.fill_rect(&canvas);
                // Objects are clipped to the canvas, as they will be on export.
                context.push_clip_path(&canvas.to_path(0.1));
                for object in document.objects() {
                    if !object.bounds().overlaps(shown) {
                        continue;
                    }
                    match object.fill() {
                        Some(Fill::Solid(color)) => context.set_paint(paint(color)),
                        Some(Fill::Linear(from, to)) => {
                            let b = object.geometry();
                            context.set_paint(
                                Gradient::new_linear((b.x0, b.y0), (b.x1, b.y0))
                                    .with_stops([paint(from), paint(to)]),
                            );
                        }
                        None => {}
                    }
                    if object.fill().is_some() {
                        context.fill_path(object.path());
                    }
                    if let Some(stroke) = object.stroke() {
                        context.set_stroke(kurbo::Stroke::new(stroke.width));
                        context.set_paint(paint(stroke.color));
                        context.stroke_path(object.path());
                    }
                    drawn += 1;
                }
                context.pop_clip();
            }
        }
        context.flush();
        context.render(&mut self.pixmap, &mut self.resources);
        drawn
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flare_model::Object;

    const RED: Color = Color([255, 0, 0, 255]);
    const ONE_TO_ONE: View = View {
        scale: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    fn pixel(r: &Renderer, width: usize, x: usize, y: usize) -> Color {
        let i = (y * width + x) * 4;
        let p = &r.pixels()[i..i + 4];
        Color([p[0], p[1], p[2], p[3]])
    }

    fn document() -> Document {
        let mut d = Document::new(20.0, 20.0);
        // Hangs over the right edge of the canvas.
        let path = Rect::new(10.0, 5.0, 30.0, 15.0).to_path(0.1);
        d.push(Object::new(path, Some(Fill::Solid(RED)), None));
        d
    }

    #[test]
    fn draws_canvas_objects_and_pasteboard() {
        let mut r = Renderer::new();
        assert_eq!(r.render(Some(&document()), ONE_TO_ONE, 40, 40), 1);
        assert_eq!(pixel(&r, 40, 2, 2), Color::WHITE);
        assert_eq!(pixel(&r, 40, 15, 10), RED);
        assert_eq!(pixel(&r, 40, 35, 35), PASTEBOARD);
        assert_eq!(pixel(&r, 40, 25, 10), PASTEBOARD, "clipped to the canvas");
    }

    #[test]
    fn follows_the_view() {
        let mut r = Renderer::new();
        let view = View {
            scale: 2.0,
            tx: -10.0,
            ty: 0.0,
        };
        r.render(Some(&document()), view, 40, 40);
        assert_eq!(pixel(&r, 40, 15, 20), RED);
        assert_eq!(pixel(&r, 40, 5, 2), Color::WHITE);
    }

    #[test]
    fn skips_objects_off_screen() {
        let view = View {
            scale: 1.0,
            tx: 0.0,
            ty: -18.0,
        };
        assert_eq!(Renderer::new().render(Some(&document()), view, 40, 40), 0);
    }

    #[test]
    fn bad_input_draws_only_the_pasteboard() {
        let mut r = Renderer::new();
        let view = View {
            scale: f64::NAN,
            ..ONE_TO_ONE
        };
        assert_eq!(r.render(Some(&document()), view, 0, 0), 0);
        assert_eq!(pixel(&r, 1, 0, 0), PASTEBOARD);
        assert_eq!(r.render(None, ONE_TO_ONE, 4, 4), 0);
    }
}
