//! Image size: the whole drawing made larger or smaller. Sizes, line widths, type and effects are
//! rewritten, so they read true afterwards. Pictures and painted pixels keep every pixel they
//! have and are only shown at another size.

use crate::{Content, Document, Effect, Node, Paint, Slice, Style};
use kurbo::{Affine, Point};
use std::sync::Arc;

impl Document {
    /// Gives the drawing a new size, stretching everything on it. With `all_pages` the other
    /// pages are stretched by the same amounts; symbols are left alone, since each place one is
    /// used is stretched itself. Returns false if nothing changes.
    pub fn scale_image(&mut self, width: f64, height: f64, all_pages: bool) -> bool {
        let width = crate::usable_size(width).round();
        let height = crate::usable_size(height).round();
        let by = (width / self.width, height / self.height);
        if by == (1.0, 1.0) {
            return false;
        }
        let states = self.states.iter_mut().map(|f| &mut f.layers);
        for layers in std::iter::once(&mut self.layers).chain(states) {
            scale_layers(layers, by);
        }
        for guide in &mut self.guides {
            guide.position *= if guide.vertical { by.0 } else { by.1 };
        }
        scale_slices(&mut self.slices, by);
        (self.width, self.height) = (width, height);
        if all_pages && self.symbol.is_none() {
            for page in self.others.iter_mut().filter(|p| p.symbol.is_none()) {
                let states = page.states.iter_mut().map(|f| &mut f.layers);
                for layers in std::iter::once(&mut page.layers).chain(states) {
                    scale_layers(layers, by);
                }
                for guide in &mut page.guides {
                    guide.position *= if guide.vertical { by.0 } else { by.1 };
                }
                scale_slices(&mut page.slices, by);
                page.width = crate::usable_size(page.width * by.0).round();
                page.height = crate::usable_size(page.height * by.1).round();
            }
        }
        true
    }
}

fn scale_layers(layers: &mut [Arc<Node>], by: (f64, f64)) {
    for layer in layers {
        scale_node(Arc::make_mut(layer), by);
    }
}

fn scale_slices(slices: &mut [Slice], by: (f64, f64)) {
    for slice in slices {
        let a = slice.area;
        slice.area = kurbo::Rect::new(a.x0 * by.0, a.y0 * by.1, a.x1 * by.0, a.y1 * by.1);
    }
}

/// Stretches a node in its parent's coordinates.
fn scale_node(node: &mut Node, by: (f64, f64)) {
    let (kx, ky) = by;
    // For what has one size only, such as a line width.
    let k = (kx * ky).sqrt();
    let stretch = Affine::scale_non_uniform(kx, ky);
    // The same placement among stretched things, for content that is stretched itself.
    let moved = stretch * node.transform * Affine::scale_non_uniform(1.0 / kx, 1.0 / ky);
    // For content that stays as it is.
    let carried = stretch * node.transform;
    for effect in &mut node.effects {
        scale_effect(effect, k);
    }
    node.invalidate();
    node.transform = match &mut node.content {
        Content::Shape { geometry, style } => {
            geometry.scale(kx, ky);
            scale_style(style, k);
            moved
        }
        Content::Text { text, style } => {
            // Type has one size; what is left of the stretch goes into the placement.
            text.size *= ky;
            text.spacing *= ky;
            text.width = text.width.map(|w| w * ky);
            text.measured = (text.measured.0 * ky, text.measured.1 * ky);
            if let Some(path) = &mut text.along {
                path.map(|p| Point::new(p.x * ky, p.y * ky));
            }
            for run in &mut text.runs {
                run.style.size = run.style.size.map(|s| s * ky);
            }
            scale_style(style, k);
            moved * Affine::scale_non_uniform(kx / ky, 1.0)
        }
        // Nine-slice corners are drawn at the picture's own size.
        Content::Image { image } if image.nine.is_none() => {
            image.width *= kx;
            image.height *= ky;
            moved
        }
        Content::Image { .. } | Content::Bitmap { .. } | Content::Instance { .. } => carried,
        Content::Group { children, .. } => {
            scale_layers(children, by);
            moved
        }
        Content::Boolean {
            children, style, ..
        } => {
            scale_layers(children, by);
            scale_style(style, k);
            moved
        }
    };
}

fn scale_style(style: &mut Style, k: f64) {
    if let Some(Paint::Pattern { scale, .. }) = &mut style.fill {
        *scale *= k;
    }
    if let Some(stroke) = &mut style.stroke {
        stroke.width *= k;
        stroke.dash = stroke.dash.map(|[on, off]| [on * k, off * k]);
        if let Paint::Pattern { scale, .. } = &mut stroke.paint {
            *scale *= k;
        }
    }
}

fn scale_effect(effect: &mut Effect, k: f64) {
    match effect {
        Effect::Shadow {
            dx,
            dy,
            blur,
            spread,
            ..
        } => {
            *dx *= k;
            *dy *= k;
            *blur *= k;
            *spread *= k;
        }
        Effect::InnerShadow { dx, dy, blur, .. } => {
            *dx *= k;
            *dy *= k;
            *blur *= k;
        }
        Effect::Glow { blur, spread, .. } => {
            *blur *= k;
            *spread *= k;
        }
        Effect::Outline { width, .. } => *width *= k,
        Effect::Satin { distance, blur, .. } => {
            *distance *= k;
            *blur *= k;
        }
        Effect::Blur { radius } => *radius *= k,
        Effect::Bevel { width, .. } => *width *= k,
        Effect::OuterBevel { width, .. } | Effect::Emboss { width, .. } => *width *= k,
        Effect::SolidShadow { distance, .. } | Effect::MotionBlur { distance, .. } => {
            *distance *= k
        }
        Effect::Sharpen { radius, .. } => *radius *= k,
        _ => {}
    }
}

impl crate::Document {
    /// A quarter turn clockwise of the current page, with every frame of it, its guides
    /// and its slices.
    pub fn turn_quarter(&mut self) {
        use kurbo::{Affine, Point, Rect};
        let (width, height) = (self.width, self.height);
        let turn = Affine::new([0.0, 1.0, -1.0, 0.0, height, 0.0]);
        let frames = self.states.iter_mut().map(|f| &mut f.layers);
        for layers in std::iter::once(&mut self.layers).chain(frames) {
            for layer in layers {
                let layer = std::sync::Arc::make_mut(layer);
                let outer = layer.transform;
                for node in layer.children_mut().into_iter().flatten() {
                    let node = std::sync::Arc::make_mut(node);
                    node.transform = outer.inverse() * turn * outer * node.transform;
                }
            }
        }
        for guide in &mut self.guides {
            // A line across becomes one down, and the other way about.
            if !guide.vertical {
                guide.position = height - guide.position;
            }
            guide.vertical = !guide.vertical;
        }
        for slice in &mut self.slices {
            let a: Rect = slice.area;
            slice.area =
                Rect::from_points(turn * Point::new(a.x0, a.y0), turn * Point::new(a.x1, a.y1));
        }
        (self.width, self.height) = (height, width);
    }
}
