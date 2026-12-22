//! Draws one scene with three Rust renderers so they can be compared.
//! The view maps world to screen as `screen = world * scale + (tx, ty)`.

mod scene;

use kurbo::{Affine, PathEl, Rect};
use scene::{Fill, STROKE_WIDTH, Shape};
use vello_cpu::peniko::{Color, Gradient};
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

struct Skia {
    paths: Vec<tiny_skia::Path>,
    pixmap: tiny_skia::Pixmap,
}

struct VelloCpu {
    ctx: vello_cpu::RenderContext,
    resources: vello_cpu::Resources,
    pixmap: vello_cpu::Pixmap,
}

struct VelloGpu {
    renderer: vello_gpu::WebGlRenderer,
    resources: vello_gpu::Resources,
    scene: vello_gpu::Scene,
}

#[wasm_bindgen]
pub struct Bench {
    shapes: Vec<Shape>,
    skia: Skia,
    cpu: VelloCpu,
    gpu: Option<VelloGpu>,
}

fn color([r, g, b, a]: [u8; 4]) -> Color {
    Color::from_rgba8(r, g, b, a)
}

fn skia_color([r, g, b, a]: [u8; 4]) -> tiny_skia::Color {
    tiny_skia::Color::from_rgba8(r, g, b, a)
}

fn gradient(bounds: Rect, from: [u8; 4], to: [u8; 4]) -> Gradient {
    Gradient::new_linear((bounds.x0, bounds.y0), (bounds.x1, bounds.y0))
        .with_stops([color(from), color(to)])
}

fn to_skia(shape: &Shape) -> Option<tiny_skia::Path> {
    let mut b = tiny_skia::PathBuilder::new();
    for el in shape.path.elements() {
        match *el {
            PathEl::MoveTo(p) => b.move_to(p.x as f32, p.y as f32),
            PathEl::LineTo(p) => b.line_to(p.x as f32, p.y as f32),
            PathEl::QuadTo(a, p) => b.quad_to(a.x as f32, a.y as f32, p.x as f32, p.y as f32),
            PathEl::CurveTo(a, c, p) => b.cubic_to(
                a.x as f32, a.y as f32, c.x as f32, c.y as f32, p.x as f32, p.y as f32,
            ),
            PathEl::ClosePath => b.close(),
        }
    }
    b.finish()
}

/// Shapes that touch the viewport, in paint order.
fn visible(
    shapes: &[Shape],
    w: u16,
    h: u16,
    view: Affine,
) -> impl Iterator<Item = (usize, &Shape)> {
    let screen = Rect::new(0.0, 0.0, w.into(), h.into());
    let world = view.inverse().transform_rect_bbox(screen);
    shapes
        .iter()
        .enumerate()
        .filter(move |(_, s)| s.bounds.overlaps(world))
}

/// Vello CPU and Vello GPU share the drawing calls but not a trait.
macro_rules! draw_vello {
    ($target:expr, $shapes:expr, $w:expr, $h:expr, $view:expr) => {{
        let mut drawn = 0u32;
        $target.set_transform(Affine::IDENTITY);
        $target.set_paint(Color::WHITE);
        $target.fill_rect(&Rect::new(0.0, 0.0, $w.into(), $h.into()));
        $target.set_transform($view);
        $target.set_stroke(kurbo::Stroke::new(STROKE_WIDTH));
        for (_, s) in visible($shapes, $w, $h, $view) {
            match s.fill {
                Fill::Solid(c) => $target.set_paint(color(c)),
                Fill::Linear(a, b) => $target.set_paint(gradient(s.bounds, a, b)),
            }
            $target.fill_path(&s.path);
            if let Some(c) = s.stroke {
                $target.set_paint(color(c));
                $target.stroke_path(&s.path);
            }
            drawn += 1;
        }
        drawn
    }};
}

#[wasm_bindgen]
impl Bench {
    #[wasm_bindgen(constructor)]
    pub fn new(count: usize) -> Result<Bench, JsError> {
        let shapes = scene::build(count);
        let paths = shapes
            .iter()
            .map(|s| to_skia(s).ok_or_else(|| JsError::new("empty path")))
            .collect::<Result<_, _>>()?;
        Ok(Bench {
            shapes,
            skia: Skia {
                paths,
                pixmap: tiny_skia::Pixmap::new(1, 1).ok_or_else(|| JsError::new("pixmap"))?,
            },
            cpu: VelloCpu {
                ctx: vello_cpu::RenderContext::new(1, 1),
                resources: vello_cpu::Resources::new(),
                pixmap: vello_cpu::Pixmap::new(1, 1),
            },
            gpu: None,
        })
    }

    pub fn world_width() -> f64 {
        scene::WORLD_W
    }

    pub fn world_height() -> f64 {
        scene::WORLD_H
    }

    /// Returns the number of shapes drawn. Pixels are opaque RGBA at `skia_pixels`.
    pub fn render_skia(
        &mut self,
        w: u16,
        h: u16,
        scale: f64,
        tx: f64,
        ty: f64,
    ) -> Result<u32, JsError> {
        use tiny_skia as sk;
        let pm = &mut self.skia.pixmap;
        if (pm.width(), pm.height()) != (w.into(), h.into()) {
            *pm = sk::Pixmap::new(w.into(), h.into()).ok_or_else(|| JsError::new("pixmap"))?;
        }
        pm.fill(sk::Color::WHITE);
        let view = Affine::new([scale, 0.0, 0.0, scale, tx, ty]);
        let t = sk::Transform::from_row(scale as f32, 0.0, 0.0, scale as f32, tx as f32, ty as f32);
        let stroke = sk::Stroke {
            width: STROKE_WIDTH as f32,
            ..Default::default()
        };
        let mut drawn = 0;
        for (i, s) in visible(&self.shapes, w, h, view) {
            let path = &self.skia.paths[i];
            let mut paint = sk::Paint {
                anti_alias: true,
                ..Default::default()
            };
            match s.fill {
                Fill::Solid(c) => paint.set_color(skia_color(c)),
                Fill::Linear(a, b) => {
                    let y = s.bounds.y0 as f32;
                    paint.shader = sk::LinearGradient::new(
                        sk::Point::from_xy(s.bounds.x0 as f32, y),
                        sk::Point::from_xy(s.bounds.x1 as f32, y),
                        vec![
                            sk::GradientStop::new(0.0, skia_color(a)),
                            sk::GradientStop::new(1.0, skia_color(b)),
                        ],
                        sk::SpreadMode::Pad,
                        sk::Transform::identity(),
                    )
                    .ok_or_else(|| JsError::new("gradient"))?;
                }
            }
            pm.fill_path(path, &paint, sk::FillRule::Winding, t, None);
            if let Some(c) = s.stroke {
                paint.set_color(skia_color(c));
                pm.stroke_path(path, &paint, &stroke, t, None);
            }
            drawn += 1;
        }
        Ok(drawn)
    }

    pub fn skia_pixels(&self) -> *const u8 {
        self.skia.pixmap.data().as_ptr()
    }

    pub fn render_vello_cpu(&mut self, w: u16, h: u16, scale: f64, tx: f64, ty: f64) -> u32 {
        let c = &mut self.cpu;
        if (c.ctx.width(), c.ctx.height()) != (w, h) {
            c.ctx = vello_cpu::RenderContext::new(w, h);
            c.pixmap = vello_cpu::Pixmap::new(w, h);
        }
        c.ctx.reset();
        let view = Affine::new([scale, 0.0, 0.0, scale, tx, ty]);
        let drawn = draw_vello!(c.ctx, &self.shapes, w, h, view);
        c.ctx.flush();
        c.ctx.render(&mut c.pixmap, &mut c.resources);
        drawn
    }

    pub fn vello_cpu_pixels(&self) -> *const u8 {
        self.cpu.pixmap.data_as_u8_slice().as_ptr()
    }

    pub fn init_gpu(&mut self, canvas: &HtmlCanvasElement) -> Result<(), JsError> {
        let (renderer, resources) =
            vello_gpu::WebGlRenderer::new(canvas).map_err(|e| JsError::new(&format!("{e:?}")))?;
        self.gpu = Some(VelloGpu {
            renderer,
            resources,
            scene: vello_gpu::Scene::new(1, 1),
        });
        Ok(())
    }

    /// The canvas must already be `w` by `h` pixels.
    pub fn render_vello_gpu(
        &mut self,
        w: u16,
        h: u16,
        scale: f64,
        tx: f64,
        ty: f64,
    ) -> Result<u32, JsError> {
        let g = self
            .gpu
            .as_mut()
            .ok_or_else(|| JsError::new("init_gpu first"))?;
        if (g.scene.width(), g.scene.height()) != (w, h) {
            g.scene = vello_gpu::Scene::new(w, h);
        }
        g.scene.reset();
        let view = Affine::new([scale, 0.0, 0.0, scale, tx, ty]);
        let drawn = draw_vello!(g.scene, &self.shapes, w, h, view);
        g.renderer
            .render(
                &g.scene,
                &mut g.resources,
                vello_gpu::WebGlRenderTarget::DrawingBuffer,
                &vello_gpu::WebGlTextureBindings::new(),
                vello_gpu::WebGlRenderOptions::default(),
            )
            .map_err(|e| JsError::new(&format!("{e:?}")))?;
        Ok(drawn)
    }
}
