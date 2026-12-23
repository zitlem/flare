//! Painting on bitmap objects, and selecting areas of them.

use crate::retouch::{self, Retouch};
use crate::{Session, Tool};
use flare_model::kurbo::{Affine, Point, Rect};
use flare_model::{Content, Mask, Node, NodeId, PaintLayer, Raster};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

/// Largest bitmap that can be painted on.
pub const MAX_PAINT: u64 = 1 << 24;

/// A selected area of one bitmap: how much each pixel is selected, 0 to 255.
#[derive(Debug, Clone)]
pub struct PixelSelection {
    pub(crate) node: NodeId,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) mask: Vec<u8>,
}

impl PixelSelection {
    fn at(&self, x: u32, y: u32) -> u8 {
        self.mask
            .get((y * self.width + x) as usize)
            .copied()
            .unwrap_or(0)
    }

    /// The outline as unbroken lines, so that dashes run along it.
    pub(crate) fn loops(&self) -> Vec<Vec<Point>> {
        chain(&self.edges())
    }

    /// The outline of the selected pixels, as lines in pixel coordinates.
    pub(crate) fn edges(&self) -> Vec<(Point, Point)> {
        let inside = |x: i64, y: i64| {
            x >= 0
                && y >= 0
                && x < i64::from(self.width)
                && y < i64::from(self.height)
                && self.at(x as u32, y as u32) >= 128
        };
        let mut edges = Vec::new();
        // Runs along rows, then along columns.
        for horizontal in [true, false] {
            let (long, short) = if horizontal {
                (self.width, self.height)
            } else {
                (self.height, self.width)
            };
            for line in 0..=i64::from(short) {
                let mut start = None;
                for i in 0..=i64::from(long) {
                    let pair = |side: i64| {
                        if horizontal {
                            inside(i, side)
                        } else {
                            inside(side, i)
                        }
                    };
                    let boundary = i < i64::from(long) && pair(line - 1) != pair(line);
                    match (boundary, start) {
                        (true, None) => start = Some(i),
                        (false, Some(from)) => {
                            let at = |i: i64| {
                                if horizontal {
                                    Point::new(i as f64, line as f64)
                                } else {
                                    Point::new(line as f64, i as f64)
                                }
                            };
                            edges.push((at(from), at(i)));
                            start = None;
                        }
                        _ => {}
                    }
                }
            }
        }
        edges
    }
}

/// Joins lines that share ends. Ends are whole numbers of pixels.
fn chain(edges: &[(Point, Point)]) -> Vec<Vec<Point>> {
    let key = |p: Point| (p.x as i64, p.y as i64);
    let mut at: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, &(a, b)) in edges.iter().enumerate() {
        at.entry(key(a)).or_default().push(i);
        at.entry(key(b)).or_default().push(i);
    }
    let mut used = vec![false; edges.len()];
    let mut loops = Vec::new();
    for (first, &(a, b)) in edges.iter().enumerate() {
        if std::mem::replace(&mut used[first], true) {
            continue;
        }
        let mut line = vec![a, b];
        let mut end = b;
        while let Some(next) = at
            .get_mut(&key(end))
            .and_then(|found| std::iter::from_fn(|| found.pop()).find(|&i| !used[i]))
        {
            used[next] = true;
            let (a, b) = edges[next];
            end = if key(a) == key(end) { b } else { a };
            line.push(end);
        }
        loops.push(line);
    }
    loops
}

/// What a stroke does to the pixels it covers.
pub(crate) enum Ink {
    Color([u8; 4]),
    Erase,
    Tone(Retouch, f64),
    /// Copies from `offset` pixels away; with a radius, heals.
    Copy {
        offset: (i64, i64),
        heal: Option<i64>,
    },
}

/// What a brush stroke has covered so far.
pub(crate) struct Stroke {
    node: NodeId,
    ink: Ink,
    /// The pixels before the stroke.
    base: Raster,
    covered: Vec<u8>,
    last: Point,
    /// For a placed picture: the pixels as the stroke has made them, and the paint layer's
    /// pixels before it.
    picture: Option<(Raster, Raster)>,
}

/// Blends a color over a pixel, both with straight alpha.
fn over(under: [u8; 4], color: [u8; 4], strength: f64) -> [u8; 4] {
    let a = f64::from(color[3]) / 255.0 * strength;
    let b = f64::from(under[3]) / 255.0;
    let out = a + b * (1.0 - a);
    if out <= 0.0 {
        return [0; 4];
    }
    let mix = |top: u8, bottom: u8| {
        ((f64::from(top) * a + f64::from(bottom) * b * (1.0 - a)) / out).round() as u8
    };
    [
        mix(color[0], under[0]),
        mix(color[1], under[1]),
        mix(color[2], under[2]),
        (out * 255.0).round() as u8,
    ]
}

/// Pixels like the one at (x, y) that are connected to it.
fn flood(
    raster: &Raster,
    x: u32,
    y: u32,
    tolerance: u8,
    allowed: impl Fn(u32, u32) -> bool,
) -> Vec<u8> {
    let (w, h) = (raster.width(), raster.height());
    let rgba = raster.to_rgba();
    let pixel = |x: u32, y: u32| {
        let at = (y as usize * w as usize + x as usize) * 4;
        [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]]
    };
    let mut mask = vec![0u8; (w * h) as usize];
    if x >= w || y >= h {
        return mask;
    }
    let seed = pixel(x, y);
    let like = |p: [u8; 4]| {
        // Clear pixels are alike whatever color they hide.
        (p[3] == 0 && seed[3] == 0) || p.iter().zip(seed).all(|(&a, b)| a.abs_diff(b) <= tolerance)
    };
    let mut todo = vec![(x, y)];
    while let Some((x, y)) = todo.pop() {
        let at = (y * w + x) as usize;
        if mask[at] != 0 || !allowed(x, y) || !like(pixel(x, y)) {
            continue;
        }
        mask[at] = 255;
        if x > 0 {
            todo.push((x - 1, y));
        }
        if y > 0 {
            todo.push((x, y - 1));
        }
        if x + 1 < w {
            todo.push((x + 1, y));
        }
        if y + 1 < h {
            todo.push((x, y + 1));
        }
    }
    mask
}

/// Softens a mask by averaging over `radius` pixels, three times, which is close to Gaussian.
fn feather(mask: &mut [u8], width: usize, height: usize, radius: usize) {
    if radius == 0 || width == 0 || height == 0 {
        return;
    }
    let blur = |mask: &mut [u8], count: usize, length: usize, step: usize, next: usize| {
        let mut line = vec![0u32; length];
        for i in 0..count {
            for (j, v) in line.iter_mut().enumerate() {
                *v = u32::from(mask[i * next + j * step]);
            }
            let at = |j: isize| line[j.clamp(0, length as isize - 1) as usize];
            let r = radius as isize;
            let mut sum: u32 = (-r..=r).map(at).sum();
            for j in 0..length as isize {
                mask[i * next + j as usize * step] = (sum / (2 * radius as u32 + 1)) as u8;
                sum = sum + at(j + r + 1) - at(j - r);
            }
        }
    };
    for _ in 0..3 {
        blur(mask, height, width, 1, width);
        blur(mask, width, height, width, 1);
    }
}

impl Session {
    /// Whether painting on this node paints its mask.
    pub(crate) fn painting_mask(&self, id: NodeId) -> bool {
        self.mask_edit == Some(id) && self.document.node(id).is_some_and(|n| n.mask.is_some())
    }

    /// The pixels the paint tools see: a node's mask while it is being painted, or a bitmap.
    pub(crate) fn raster(&self, id: NodeId) -> Option<&Raster> {
        let node = self.document.node(id)?;
        if self.painting_mask(id) {
            return node.mask.as_ref().map(|m| &m.pixels);
        }
        match &node.content {
            Content::Bitmap { pixels, .. } => Some(pixels),
            _ => None,
        }
    }

    /// The size of the grid pixels are selected on: a bitmap's own, or for a placed picture
    /// one pixel to each unit of the size it is shown at.
    fn grid(&self, id: NodeId) -> Option<(u32, u32)> {
        if let Some(raster) = self.raster(id) {
            return Some((raster.width(), raster.height()));
        }
        let Content::Image { image } = &self.document.node(id)?.content else {
            return None;
        };
        let (w, h) = (image.width.round().max(1.0), image.height.round().max(1.0));
        (w * h <= MAX_PAINT as f64).then_some((w as u32, h as u32))
    }

    /// The pixels the selection tools look at. A placed picture is sampled as it is shown.
    fn seen(&self, id: NodeId) -> Option<Cow<'_, Raster>> {
        if let Some(raster) = self.raster(id) {
            return Some(Cow::Borrowed(raster));
        }
        let (width, height) = self.grid(id)?;
        let Content::Image { image } = &self.document.node(id)?.content else {
            return None;
        };
        let asset = self.document.images.get(&image.image)?;
        let mut raster = Raster::new(width, height);
        let crop = image.crop;
        raster.update(0, 0, width, height, |x, y, pixel| {
            let sx = crop.x0 + (f64::from(x) + 0.5) / f64::from(width) * crop.width();
            let sy = crop.y0 + (f64::from(y) + 0.5) / f64::from(height) * crop.height();
            let sx = (sx.max(0.0) as u32).min(asset.width.saturating_sub(1));
            let sy = (sy.max(0.0) as u32).min(asset.height.saturating_sub(1));
            let at = (sy as usize * asset.width as usize + sx as usize) * 4;
            if let Some(from) = asset.rgba.get(at..at + 4) {
                pixel.copy_from_slice(from);
            }
        });
        Some(Cow::Owned(raster))
    }

    pub(crate) fn is_picture(&self, id: NodeId) -> bool {
        matches!(
            self.document.node(id).map(|n| &n.content),
            Some(Content::Image { .. })
        ) && self.grid(id).is_some()
    }

    /// The paint over a picture, resampled onto the grid of what is shown now.
    fn overlay(&self, id: NodeId) -> Option<Raster> {
        let (width, height) = self.grid(id)?;
        let node = self.document.node(id)?;
        let Content::Image { image } = &node.content else {
            return None;
        };
        let mut out = Raster::new(width, height);
        if let Some(paint) = &node.paint {
            let crop = image.crop;
            let into = paint.to_original().inverse();
            out.update(0, 0, width, height, |x, y, pixel| {
                let at = into
                    * Point::new(
                        crop.x0 + (f64::from(x) + 0.5) / f64::from(width) * crop.width(),
                        crop.y0 + (f64::from(y) + 0.5) / f64::from(height) * crop.height(),
                    );
                if at.x >= 0.0
                    && at.y >= 0.0
                    && at.x < f64::from(paint.width)
                    && at.y < f64::from(paint.height)
                {
                    pixel.copy_from_slice(&paint.pixels.get(at.x as u32, at.y as u32));
                }
            });
        }
        Some(out)
    }

    /// The picture as it looks, its own pixels with the paint over them; and the paint alone.
    fn painted_picture(&self, id: NodeId) -> Option<(Raster, Raster)> {
        let overlay = self.overlay(id)?;
        let mut shown = self.seen(id)?.into_owned();
        let (width, height) = (shown.width(), shown.height());
        shown.update(0, 0, width, height, |x, y, pixel| {
            let top = overlay.get(x, y);
            if top[3] > 0 {
                let under = [pixel[0], pixel[1], pixel[2], pixel[3]];
                pixel.copy_from_slice(&over(under, top, 1.0));
            }
        });
        Some((shown, overlay))
    }

    /// Stores as paint the pixels of `made` that `changed` picks out.
    fn keep_paint(
        &mut self,
        id: NodeId,
        made: &Raster,
        mut overlay: Raster,
        changed: impl Fn(u32, u32) -> bool,
    ) {
        let (width, height) = (overlay.width(), overlay.height());
        overlay.update(0, 0, width, height, |x, y, pixel| {
            if changed(x, y) {
                pixel.copy_from_slice(&made.get(x, y));
            }
        });
        self.document.update(id, |n| {
            if let Content::Image { image } = &n.content {
                n.paint = Some(PaintLayer::new(image.crop, overlay));
            }
        });
    }

    /// Readies a picture's mask for the eraser.
    pub(crate) fn erase_mask(&mut self, id: NodeId) {
        if self.document.node(id).is_some_and(|n| n.mask.is_none()) {
            let mask = self
                .document
                .node(id)
                .and_then(Node::own_box)
                .and_then(|b| Mask::new(b, 0.0));
            self.document.update(id, |n| n.mask = mask);
        }
        self.mask_edit = Some(id);
        self.erasing = true;
    }

    pub(crate) fn end_erasing(&mut self) {
        if std::mem::take(&mut self.erasing) {
            self.mask_edit = None;
        }
    }

    /// From document coordinates into a bitmap's pixels, or a picture's selection grid.
    fn to_pixels(&self, id: NodeId) -> Option<Affine> {
        let mut to_world = self.document.world_transform(id);
        if self.raster(id).is_none()
            && let Some((w, h)) = self.grid(id)
            && let Content::Image { image } = &self.document.node(id)?.content
        {
            to_world *=
                Affine::scale_non_uniform(image.width / f64::from(w), image.height / f64::from(h));
        }
        if self.painting_mask(id) {
            to_world *= self.document.node(id)?.mask_placement()?;
        }
        (to_world.determinant().abs() > 1e-12).then(|| to_world.inverse())
    }

    fn set_raster(&mut self, id: NodeId, raster: Raster) {
        let mask = self.painting_mask(id);
        self.document.update(id, |n| {
            if mask {
                if let Some(mask) = &mut n.mask {
                    mask.pixels = raster;
                }
            } else if let Content::Bitmap { pixels, .. } = &mut n.content {
                *pixels = raster;
            }
        });
    }

    /// The bitmap the paint tools work on: the selected one, the one under the pointer, or
    /// with `create` a new clear one the size of the canvas.
    pub(crate) fn paint_target(&mut self, p: Point, create: bool) -> Option<NodeId> {
        let paintable = |s: &Self, id| s.raster(id).is_some() || s.is_picture(id);
        if let [id] = self.selection[..]
            && paintable(self, id)
            && self.document.is_editable(id)
        {
            return Some(id);
        }
        if let Some(id) = self.hit(p, 0.0).filter(|&id| paintable(self, id)) {
            self.selection = vec![id];
            return Some(id);
        }
        create.then(|| self.add_bitmap()).flatten()
    }

    /// What the selection tools work on: the selected bitmap or picture, or the one under
    /// the pointer.
    pub(crate) fn select_target(&mut self, p: Point) -> Option<NodeId> {
        if let [id] = self.selection[..]
            && self.grid(id).is_some()
            && self.document.is_editable(id)
        {
            return Some(id);
        }
        let id = self.hit(p, 0.0).filter(|&id| self.grid(id).is_some())?;
        self.selection = vec![id];
        Some(id)
    }

    /// The outline of the pixel selection, or of one being dragged out, in document
    /// coordinates: each line as x, y, x, y and so on.
    pub(crate) fn ants(&self) -> Vec<Vec<f64>> {
        let flat = |points: &mut dyn Iterator<Item = Point>| -> Vec<f64> {
            points.flat_map(|p| [p.x, p.y]).collect()
        };
        let mut lines = Vec::new();
        if let Some(s) = self.pixels.as_ref().filter(|s| self.selection == [s.node])
            && let Some(to_pixels) = self.to_pixels(s.node)
        {
            let to_world = to_pixels.inverse();
            for line in s.loops() {
                lines.push(flat(&mut line.into_iter().map(|p| to_world * p)));
            }
        }
        if let Some(dragged) = self.dragged_area() {
            lines.push(flat(&mut dragged.into_iter()));
        }
        lines
    }

    /// Adds a clear bitmap covering the canvas and selects it.
    pub(crate) fn add_bitmap(&mut self) -> Option<NodeId> {
        let canvas = self.document.canvas();
        let (width, height) = (
            canvas.width().round() as u32,
            canvas.height().round() as u32,
        );
        if u64::from(width) * u64::from(height) > MAX_PAINT {
            return None;
        }
        let parent = self.target();
        let to_world = self.document.world_transform(parent);
        let content = Content::Bitmap {
            width,
            height,
            pixels: Raster::new(width, height),
        };
        let mut node = self.document.new_node("Bitmap", content);
        if to_world.determinant().abs() > 1e-12 {
            node.transform = to_world.inverse();
        }
        let id = node.id;
        self.document.insert(Some(parent), None, Arc::new(node));
        self.selection = vec![id];
        Some(id)
    }

    /// Gives the selected object a mask. A pixel selection on it becomes the part that shows.
    pub(crate) fn add_mask(&mut self) {
        let [id] = self.selection[..] else {
            return;
        };
        let shown = self.selected_in(id).map(|s| s.mask.clone());
        self.edit("Add bitmap mask", |s| {
            let Some(node) = s.document.node(id).filter(|n| n.mask.is_none()) else {
                return false;
            };
            let Some(base) = node.own_box() else {
                return false;
            };
            // Room for the outline, which reaches past the box.
            let reach = node
                .style()
                .and_then(|st| st.stroke.as_ref())
                .map_or(0.0, |st| st.reach());
            let margin = if shown.is_some() { 0.0 } else { reach.ceil() };
            let Some(mut mask) = Mask::new(base, margin) else {
                return false;
            };
            if let Some(shown) = &shown {
                let (w, h) = (mask.pixels.width(), mask.pixels.height());
                if (w * h) as usize == shown.len() {
                    mask.pixels.update(0, 0, w, h, |x, y, p| {
                        p[3] = 255 - shown[(y * w + x) as usize];
                    });
                }
            }
            s.document.update(id, |n| n.mask = Some(mask));
            true
        });
        if self.document.node(id).is_some_and(|n| n.mask.is_some()) {
            self.mask_edit = Some(id);
            self.pixels = None;
        }
    }

    pub(crate) fn remove_mask(&mut self) {
        self.mask_edit = None;
        self.pixels = None;
        self.change_selected("Remove mask", |n| n.mask = None);
    }

    /// Starts or stops painting on the selected object's mask.
    pub(crate) fn edit_mask(&mut self, on: bool) {
        self.pixels = None;
        self.mask_edit = match self.selection[..] {
            [id] if on => Some(id),
            _ => None,
        };
    }

    /// Replaces nodes with one bitmap holding `pixels` at `area`. This flattens them, so it is
    /// only done when asked.
    pub fn replace_with_bitmap(&mut self, pixels: Raster, area: Rect) {
        self.edit("Flatten to bitmap", |s| {
            let ids = s.ordered();
            let Some(&front) = ids.last() else {
                return false;
            };
            let parent = s.document.parent_of(front);
            let to_parent = s.document.parent_transform(front);
            if parent.is_none() || to_parent.determinant().abs() < 1e-12 {
                return false;
            }
            let index = s
                .document
                .children(parent)
                .iter()
                .position(|n| n.id == front)
                .unwrap_or(0);
            let below = s.document.children(parent)[..index]
                .iter()
                .filter(|n| !ids.contains(&n.id))
                .count();
            for id in ids {
                s.document.remove(id);
            }
            let content = Content::Bitmap {
                width: pixels.width(),
                height: pixels.height(),
                pixels,
            };
            let mut node: Node = s.document.new_node("Bitmap", content);
            node.transform = to_parent.inverse() * Affine::translate(area.origin().to_vec2());
            s.selection = vec![node.id];
            s.document.insert(parent, Some(below), Arc::new(node))
        });
    }

    /// The pixel selection, if it belongs to this bitmap.
    fn selected_in(&self, id: NodeId) -> Option<&PixelSelection> {
        self.pixels
            .as_ref()
            .filter(|s| s.node == id && self.grid(id) == Some((s.width, s.height)))
    }

    pub(crate) fn begin_stroke(&mut self, id: NodeId, p: Point, erase: bool) {
        let picture = if self.raster(id).is_none() {
            self.painted_picture(id)
        } else {
            None
        };
        let base = match &picture {
            Some((shown, _)) => Some(shown.clone()),
            None => self.raster(id).cloned(),
        };
        let (Some(base), Some(to_pixels)) = (base, self.to_pixels(id)) else {
            return;
        };
        let color = self
            .settings
            .line
            .paint
            .first_color()
            .map_or([0, 0, 0, 255], |c| c.0);
        let ink = match self.tool {
            Tool::Retouch => Ink::Tone(self.settings.retouch, self.settings.strength),
            Tool::Clone => {
                let Some((source, fixed)) = self.clone_from else {
                    return;
                };
                // The first stroke after picking a source sets how far away it stays.
                let by = fixed.unwrap_or(source - p);
                self.clone_from = Some((source, Some(by)));
                let there = to_pixels * (p + by) - to_pixels * p;
                let radius = self.settings.brush_size / 2.0;
                Ink::Copy {
                    offset: (there.x.round() as i64, there.y.round() as i64),
                    heal: self
                        .settings
                        .heal
                        .then(|| (radius / 2.0).clamp(3.0, 12.0) as i64),
                }
            }
            // On a mask the alpha is what is hidden: the eraser adds to it, the brush takes
            // away.
            _ if erase != self.painting_mask(id) => Ink::Erase,
            _ if self.painting_mask(id) => Ink::Color([0, 0, 0, 255]),
            _ => Ink::Color(color),
        };
        let covered = vec![0; (base.width() * base.height()) as usize];
        let at = to_pixels * p;
        self.stroke = Some(Stroke {
            node: id,
            ink,
            base,
            covered,
            picture,
            last: at,
        });
        self.extend_stroke(p);
    }

    /// Paints from where the stroke last was to `p`.
    pub(crate) fn extend_stroke(&mut self, p: Point) {
        let Some(mut stroke) = self.stroke.take() else {
            return;
        };
        let Some(to_pixels) = self.to_pixels(stroke.node) else {
            return;
        };
        let (from, to) = (stroke.last, to_pixels * p);
        stroke.last = to;
        let (w, h) = (stroke.base.width(), stroke.base.height());
        // Brush size is in canvas pixels; the bitmap may be scaled.
        let radius = self.settings.brush_size / 2.0 * to_pixels.determinant().abs().sqrt();
        let soft = (radius * (1.0 - self.settings.hardness)).max(0.7);
        let area = Rect::from_points(from, to)
            .inflate(radius + 1.0, radius + 1.0)
            .intersect(Rect::new(0.0, 0.0, w.into(), h.into()))
            .expand();
        if area.width() > 0.0 && area.height() > 0.0 {
            let (x0, y0, x1, y1) = (
                area.x0 as u32,
                area.y0 as u32,
                area.x1 as u32,
                area.y1 as u32,
            );
            let along = to - from;
            let length = along.hypot2();
            let mut raster = match &stroke.picture {
                Some((made, _)) => made.clone(),
                None => self
                    .raster(stroke.node)
                    .cloned()
                    .unwrap_or_else(|| stroke.base.clone()),
            };
            let selection = self.selected_in(stroke.node);
            raster.update(x0, y0, x1, y1, |x, y, pixel| {
                let q = Point::new(f64::from(x) + 0.5, f64::from(y) + 0.5);
                let t = if length > 0.0 {
                    ((q - from).dot(along) / length).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let distance = q.distance(from + along * t);
                let strength = ((radius + 0.5 - distance) / soft).clamp(0.0, 1.0);
                let at = (y * w + x) as usize;
                // Going over the same place twice in one stroke does not darken it.
                stroke.covered[at] = stroke.covered[at].max((strength * 255.0).round() as u8);
                if stroke.covered[at] == 0 {
                    return;
                }
                let allowed = selection.map_or(255, |s| s.at(x, y));
                let strength = f64::from(stroke.covered[at]) / 255.0 * f64::from(allowed) / 255.0;
                let under = stroke.base.get(x, y);
                let out = match stroke.ink {
                    Ink::Color(color) => over(under, color, strength),
                    Ink::Erase => {
                        let alpha = (f64::from(under[3]) * (1.0 - strength)).round() as u8;
                        [under[0], under[1], under[2], alpha]
                    }
                    Ink::Tone(mode, amount) => {
                        retouch::tone(&stroke.base, x, y, mode, strength * amount)
                    }
                    Ink::Copy { offset, heal } => {
                        retouch::copy(&stroke.base, x, y, offset, heal, strength)
                    }
                };
                pixel.copy_from_slice(&out);
            });
            match &mut stroke.picture {
                Some((made, overlay)) => {
                    self.keep_paint(stroke.node, &raster, overlay.clone(), |x, y| {
                        stroke.covered[(y * w + x) as usize] > 0
                    });
                    *made = raster;
                }
                None => self.set_raster(stroke.node, raster),
            }
        }
        self.stroke = Some(stroke);
    }

    /// Fills the area of like color at a point with the fill color.
    pub(crate) fn bucket(&mut self, id: NodeId, p: Point) {
        let picture = if self.raster(id).is_none() {
            self.painted_picture(id)
        } else {
            None
        };
        let base = match &picture {
            Some((shown, _)) => Some(shown.clone()),
            None => self.raster(id).cloned(),
        };
        let (Some(mut raster), Some(to_pixels)) = (base, self.to_pixels(id)) else {
            return;
        };
        let at = to_pixels * p;
        if at.x < 0.0 || at.y < 0.0 {
            return;
        }
        let color = match &self.settings.style.fill {
            Some(flare_model::Paint::Solid { color }) => color.0,
            _ => [0, 0, 0, 255],
        };
        let selection = self.selected_in(id);
        let allowed = |x, y| selection.is_none_or(|s| s.at(x, y) > 0);
        let mask = flood(
            &raster,
            at.x as u32,
            at.y as u32,
            self.settings.tolerance,
            allowed,
        );
        let w = raster.width();
        let h = raster.height();
        raster.update(0, 0, w, h, |x, y, pixel| {
            if mask[(y * w + x) as usize] > 0 {
                let strength = f64::from(selection.map_or(255, |s| s.at(x, y))) / 255.0;
                let out = over([pixel[0], pixel[1], pixel[2], pixel[3]], color, strength);
                pixel.copy_from_slice(&out);
            }
        });
        match picture {
            Some((_, overlay)) => {
                self.keep_paint(id, &raster, overlay, |x, y| mask[(y * w + x) as usize] > 0)
            }
            None => self.set_raster(id, raster),
        }
    }

    /// Selects pixels of a bitmap; with `add`, on top of what is selected already.
    fn select_pixels(&mut self, id: NodeId, mut mask: Vec<u8>, add: bool) {
        let Some((width, height)) = self.grid(id) else {
            return;
        };
        if let Some(old) = self.selected_in(id).filter(|_| add) {
            mask.iter_mut()
                .zip(&old.mask)
                .for_each(|(a, &b)| *a = (*a).max(b));
        }
        let any = mask.iter().any(|&v| v > 0);
        self.pixels = any.then_some(PixelSelection {
            node: id,
            width,
            height,
            mask,
        });
    }

    /// Selects the area inside a polygon given in document coordinates.
    pub(crate) fn select_area(&mut self, id: NodeId, outline: &[Point], add: bool) {
        let (Some((w, h)), Some(to_pixels)) = (self.grid(id), self.to_pixels(id)) else {
            return;
        };
        let points: Vec<Point> = outline.iter().map(|&p| to_pixels * p).collect();
        let mut mask = vec![0u8; (w * h) as usize];
        for y in 0..h {
            // Where the outline crosses the middle of this row of pixels.
            let middle = f64::from(y) + 0.5;
            let mut crossings: Vec<f64> = points
                .iter()
                .zip(points.iter().cycle().skip(1))
                .filter(|(a, b)| (a.y > middle) != (b.y > middle))
                .map(|(a, b)| a.x + (middle - a.y) / (b.y - a.y) * (b.x - a.x))
                .collect();
            crossings.sort_by(f64::total_cmp);
            for pair in crossings.as_chunks::<2>().0 {
                let from = (pair[0] - 0.5).ceil().max(0.0) as u32;
                let to = ((pair[1] - 0.5).floor() + 1.0).clamp(0.0, f64::from(w)) as u32;
                for x in from..to {
                    mask[(y * w + x) as usize] = 255;
                }
            }
        }
        self.select_pixels(id, mask, add);
    }

    /// Selects the connected area of like color at a point.
    pub(crate) fn wand(&mut self, id: NodeId, p: Point, add: bool) {
        let (Some(raster), Some(to_pixels)) = (self.seen(id), self.to_pixels(id)) else {
            return;
        };
        let at = to_pixels * p;
        if at.x < 0.0 || at.y < 0.0 {
            return;
        }
        let mask = flood(
            &raster,
            at.x as u32,
            at.y as u32,
            self.settings.tolerance,
            |_, _| true,
        );
        self.select_pixels(id, mask, add);
    }

    /// Softens the edge of the pixel selection.
    pub(crate) fn feather(&mut self, radius: f64) {
        if let Some(s) = &mut self.pixels {
            let (w, h) = (s.width as usize, s.height as usize);
            feather(&mut s.mask, w, h, radius.clamp(0.0, 200.0).round() as usize);
        }
    }

    /// Clears the selected pixels. False if there is no pixel selection.
    pub(crate) fn clear_pixels(&mut self) -> bool {
        let Some(id) = self
            .pixels
            .as_ref()
            .map(|s| s.node)
            .filter(|id| self.selection == [*id])
        else {
            return false;
        };
        if self.selected_in(id).is_none() {
            return false;
        }
        if self.raster(id).is_none() {
            self.hide_pixels(id);
            return true;
        }
        self.edit("Clear pixels", |s| {
            let Some(mut raster) = s.raster(id).cloned() else {
                return false;
            };
            let Some(selection) = s.selected_in(id) else {
                return false;
            };
            let (w, h) = (raster.width(), raster.height());
            raster.update(0, 0, w, h, |x, y, pixel| {
                pixel[3] = (u16::from(pixel[3]) * u16::from(255 - selection.at(x, y)) / 255) as u8;
            });
            s.set_raster(id, raster);
            true
        });
        true
    }

    /// Hides the selected part of a placed picture with its mask; the picture is not altered.
    fn hide_pixels(&mut self, id: NodeId) {
        let Some(selection) = self.selected_in(id) else {
            return;
        };
        let (grid_w, grid_h, hidden) = (selection.width, selection.height, selection.mask.clone());
        self.edit("Clear pixels", |s| {
            let mut changed = false;
            s.document.update(id, |node| {
                let Some(own) = node.own_box() else {
                    return;
                };
                let Content::Image { image } = &node.content else {
                    return;
                };
                let (width, height) = (image.width, image.height);
                let Some(mut mask) = node.mask.clone().or_else(|| Mask::new(own, 0.0)) else {
                    return;
                };
                let placed = mask.placement(own);
                let (w, h) = (mask.pixels.width(), mask.pixels.height());
                mask.pixels.update(0, 0, w, h, |x, y, pixel| {
                    let local = placed * Point::new(f64::from(x) + 0.5, f64::from(y) + 0.5);
                    let gx = local.x / width * f64::from(grid_w);
                    let gy = local.y / height * f64::from(grid_h);
                    if gx < 0.0 || gy < 0.0 || gx >= f64::from(grid_w) || gy >= f64::from(grid_h) {
                        return;
                    }
                    let add = u32::from(hidden[(gy as u32 * grid_w + gx as u32) as usize]);
                    let old = u32::from(pixel[3]);
                    pixel[3] = (old + add - old * add / 255) as u8;
                });
                node.mask = Some(mask);
                changed = true;
            });
            changed
        });
    }
}
