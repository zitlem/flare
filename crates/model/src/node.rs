//! One thing in the document.

use crate::{
    Blend, BoolOp, Cache, Effect, Geometry, NodeId, Path, Raster, Shown, StrokeAlign, Style,
};
use kurbo::{Affine, BezPath, ParamCurveNearest as _, Point, Rect, Shape as _};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Horizontal alignment of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextAlign {
    /// Aligned left.
    #[default]
    Left,
    /// Centered.
    Center,
    /// Aligned right.
    Right,
    /// Lines stretched to fill the box.
    Justify,
}

/// How vertical text's columns are ordered, or that lines run across as usual.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Vertical {
    /// Lines across.
    #[default]
    Off,
    /// Columns from the right.
    RightToLeft,
    /// Columns from the left.
    LeftToRight,
}

/// How letter edges are drawn, by Fireworks' names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Smoothing {
    /// Ordinary anti-aliasing.
    #[default]
    Smooth,
    /// No anti-aliasing.
    None,
    /// Fitted to whole pixels.
    Crisp,
    /// A little heavier.
    Strong,
}

/// The settings of a text that are not needed to name its letters.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TextOptions {
    /// Leave pairs of letters at their plain distance.
    pub no_kerning: bool,
    /// Distance from one line to the next in pixels, in place of the multiple of the size.
    pub leading: Option<f64>,
    /// Upright letters in columns.
    pub vertical: Vertical,
    /// Edges.
    pub smoothing: Smoothing,
}

/// Where something clicked leads.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Link {
    /// A page name or an address.
    pub link: String,
    /// Words for those who cannot see it.
    pub alt: String,
    /// Where it opens.
    pub target: String,
}

/// Text that can always be retyped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextSpec {
    /// The characters.
    pub text: String,
    /// Font family name.
    pub font: String,
    /// Weight, 100 to 900.
    pub weight: u16,
    /// Slanted.
    pub italic: bool,
    /// Size in pixels.
    pub size: f64,
    /// Line height as a multiple of the size.
    pub line_height: f64,
    /// Extra space between letters in pixels.
    pub spacing: f64,
    /// Alignment.
    pub align: TextAlign,
    /// A line under the letters.
    #[serde(default)]
    pub underline: bool,
    /// Wrap width for box text; `None` for point text.
    pub width: Option<f64>,
    /// A path the first line follows, in the text's own coordinates.
    #[serde(default)]
    pub along: Option<Path>,
    /// Parts styled differently from the rest.
    #[serde(default)]
    pub runs: Vec<crate::TextRun>,
    /// Size of the laid out text, filled in by whoever lays it out.
    #[serde(default)]
    pub measured: (f64, f64),
    /// Kerning, leading, direction and edges.
    #[serde(default)]
    pub options: TextOptions,
}

impl TextSpec {
    /// The distance from one line to the next.
    pub fn leading(&self) -> f64 {
        let asked = self.options.leading.filter(|v| v.is_finite() && *v > 0.0);
        asked
            .unwrap_or(self.size * self.line_height)
            .clamp(1.0, 100_000.0)
    }
}

/// A placed picture. The original is never altered; only the part shown changes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ImageSpec {
    /// Which stored picture.
    pub image: u32,
    /// Shown width on the canvas.
    pub width: f64,
    /// Shown height on the canvas.
    pub height: f64,
    /// Part of the original shown, in its pixels.
    pub crop: Rect,
    /// Nine-slice borders in pixels of the original: left, top, right, bottom. When resized,
    /// the corners keep their size and only the middle stretches.
    #[serde(default)]
    pub nine: Option<[f64; 4]>,
}

/// What a node is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Content {
    /// A drawn shape or path.
    Shape {
        /// Outline settings.
        geometry: Geometry,
        /// Paint.
        style: Style,
    },
    /// Text.
    Text {
        /// Characters and settings.
        text: TextSpec,
        /// Paint.
        style: Style,
    },
    /// A picture.
    Image {
        /// Which picture and how much of it.
        image: ImageSpec,
    },
    /// Pixels that can be painted on.
    Bitmap {
        /// Width in pixels.
        width: u32,
        /// Height in pixels.
        height: u32,
        /// The pixels, saved as their own file.
        #[serde(skip)]
        pixels: Raster,
    },
    /// Shapes combined into one outline with one paint.
    Boolean {
        /// How they are combined.
        op: BoolOp,
        /// The originals, back to front.
        children: Vec<Arc<Node>>,
        /// Paint of the result.
        style: Style,
        /// The computed outline.
        #[serde(skip)]
        cache: Cache,
    },
    /// A symbol shown here.
    Instance {
        /// Which symbol.
        symbol: u32,
        /// The symbol's layers.
        #[serde(skip)]
        shown: Shown,
    },
    /// Several nodes handled as one. A layer is a group at the top.
    Group {
        /// Back to front.
        children: Vec<Arc<Node>>,
        /// Shown as a layer.
        layer: bool,
    },
}

impl Content {
    /// A shape.
    pub fn shape(geometry: Geometry, style: Style) -> Self {
        Content::Shape { geometry, style }
    }

    /// A layer.
    pub fn layer(children: Vec<Arc<Node>>) -> Self {
        Content::Group {
            children,
            layer: true,
        }
    }
}

/// An object, group or layer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    /// Number within the document.
    pub id: NodeId,
    /// Name shown in the layer list.
    pub name: String,
    /// Drawn.
    pub visible: bool,
    /// Cannot be selected or changed on the canvas.
    pub locked: bool,
    /// 0 to 1.
    pub opacity: f64,
    /// Placement within the parent.
    pub transform: Affine,
    /// How it mixes with what is behind it.
    #[serde(default)]
    pub blend: Blend,
    /// Live effects, applied in order.
    #[serde(default)]
    pub effects: Vec<Effect>,
    /// For a group: the front child cuts out the others instead of being painted.
    #[serde(default)]
    pub clip: bool,
    /// Parts hidden by painting.
    #[serde(default)]
    pub mask: Option<crate::Mask>,
    /// Set on an instance that is a button: where it leads.
    #[serde(default)]
    pub button: Option<Link>,
    /// Paint over a placed picture.
    #[serde(default)]
    pub paint: Option<crate::PaintLayer>,
    /// The saved style this look came from.
    #[serde(default)]
    pub style_id: Option<u32>,
    /// How it looked before it was recolored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<Box<Original>>,
    /// Set on a group that is a placeholder or a sticker sheet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holder: Option<crate::Holder>,
    /// A scene covering the page, which the next scene takes the place of.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub backdrop: bool,
    /// What it is.
    pub content: Content,
}

/// The look a recolored node had, to go back to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Original {
    /// Its paint.
    pub style: Style,
    /// Whether it was drawn.
    pub visible: bool,
    /// Its opacity.
    pub opacity: f64,
}

impl Node {
    /// A visible, unlocked, opaque node at the origin.
    pub fn new(id: NodeId, name: &str, content: Content) -> Self {
        Node {
            id,
            name: name.into(),
            visible: true,
            locked: false,
            opacity: 1.0,
            transform: Affine::IDENTITY,
            blend: Blend::default(),
            effects: Vec::new(),
            clip: false,
            mask: None,
            paint: None,
            button: None,
            style_id: None,
            original: None,
            holder: None,
            backdrop: false,
            content,
        }
    }

    /// Children of a group; empty for anything else.
    pub fn children(&self) -> &[Arc<Node>] {
        match &self.content {
            Content::Group { children, .. } | Content::Boolean { children, .. } => children,
            _ => &[],
        }
    }

    /// Children of a group, to change.
    pub fn children_mut(&mut self) -> Option<&mut Vec<Arc<Node>>> {
        match &mut self.content {
            Content::Group { children, .. } | Content::Boolean { children, .. } => Some(children),
            _ => None,
        }
    }

    /// Paint, for shapes and text.
    pub fn style(&self) -> Option<&Style> {
        match &self.content {
            Content::Shape { style, .. }
            | Content::Text { style, .. }
            | Content::Boolean { style, .. } => Some(style),
            _ => None,
        }
    }

    /// Paint, to change.
    pub fn style_mut(&mut self) -> Option<&mut Style> {
        match &mut self.content {
            Content::Shape { style, .. }
            | Content::Text { style, .. }
            | Content::Boolean { style, .. } => Some(style),
            _ => None,
        }
    }

    /// The outline of a shape or of combined shapes, in the node's own coordinates.
    pub fn outline(&self) -> Option<BezPath> {
        match &self.content {
            Content::Shape { geometry, .. } => Some(geometry.outline()),
            Content::Boolean {
                op,
                children,
                cache,
                ..
            } => Some(cache.get(*op, children).clone()),
            _ => None,
        }
    }

    /// The outline that cuts out a clipping group, in the group's own coordinates.
    pub fn clip_path(&self) -> Option<BezPath> {
        if let Some(cut) = self.holder.and_then(|h| h.outline()) {
            return Some(cut);
        }
        let mask = self.children().last().filter(|_| self.clip)?;
        mask.outline().map(|o| mask.transform * o)
    }

    /// The children that are painted: all but the mask of a clipping group.
    pub fn painted_children(&self) -> &[Arc<Node>] {
        let all = self.children();
        // A placeholder is cut by its own outline, not by a child.
        if self.holder.is_none() && self.clip_path().is_some() {
            &all[..all.len() - 1]
        } else {
            all
        }
    }

    /// Forgets a computed outline, after something inside has changed.
    pub(crate) fn invalidate(&mut self) {
        if let Content::Boolean { cache, .. } = &mut self.content {
            *cache = Cache::default();
        }
    }

    /// The box of the content in the node's own coordinates; `None` for an empty group.
    pub fn local_box(&self) -> Option<Rect> {
        if let Some(holder) = &self.holder {
            return Some(holder.area());
        }
        match &self.content {
            Content::Shape { geometry, .. } => Some(geometry.local_box()),
            Content::Text { text, .. } if text.along.is_some() => {
                // Letters stand on either side of the path.
                text.along
                    .as_ref()
                    .map(|p| p.to_bez().bounding_box().inflate(text.size, text.size))
            }
            Content::Text { text, .. } => {
                // A column text's box width limits the height of its columns instead.
                let fixed = text
                    .width
                    .filter(|_| text.options.vertical == Vertical::Off);
                let width = fixed.unwrap_or(text.measured.0).max(1.0);
                let height = text.measured.1.max(text.leading());
                Some(Rect::new(0.0, 0.0, width, height))
            }
            Content::Image { image } => Some(Rect::new(0.0, 0.0, image.width, image.height)),
            Content::Bitmap { width, height, .. } => {
                Some(Rect::new(0.0, 0.0, f64::from(*width), f64::from(*height)))
            }
            Content::Boolean { .. } => self.outline().map(|o| o.bounding_box()),
            Content::Instance { shown, .. } => shown
                .0
                .iter()
                .filter_map(|c| c.bounds(Affine::IDENTITY))
                .reduce(|a, b| a.union(b)),
            Content::Group { .. } if self.clip_path().is_some() => {
                self.clip_path().map(|p| p.bounding_box())
            }
            Content::Group { children, .. } => children
                .iter()
                .filter_map(|c| c.bounds(Affine::IDENTITY))
                .reduce(|a, b| a.union(b)),
        }
    }

    /// Box after placing the node with `parent` as the outer transform.
    pub fn bounds(&self, parent: Affine) -> Option<Rect> {
        let to_world = parent * self.transform;
        if let Some(holder) = &self.holder {
            return Some(to_world.transform_rect_bbox(holder.area()));
        }
        match &self.content {
            // Exact for curves: transform the outline, not its box.
            Content::Shape { .. } | Content::Boolean { .. } => {
                self.outline().map(|o| (to_world * o).bounding_box())
            }
            Content::Group { .. } if self.clip_path().is_some() => {
                self.clip_path().map(|p| (to_world * p).bounding_box())
            }
            Content::Instance { shown, .. } => shown
                .0
                .iter()
                .filter_map(|c| c.bounds(to_world))
                .reduce(|a, b| a.union(b)),
            Content::Group { children, .. } => children
                .iter()
                .filter_map(|c| c.bounds(to_world))
                .reduce(|a, b| a.union(b)),
            _ => self.local_box().map(|b| to_world.transform_rect_bbox(b)),
        }
    }

    /// True if the document point touches what the node paints.
    pub fn hit(&self, point: Point, tolerance: f64, parent: Affine) -> bool {
        let to_world = parent * self.transform;
        // All of a placeholder can be clicked, filled or empty.
        // An empty one lets a click through to what is under it.
        if let Some(outline) = self.holder.and_then(|h| h.outline()) {
            return !self.children().is_empty() && (to_world * outline).winding(point) != 0;
        }
        match &self.content {
            Content::Shape { style, .. } | Content::Boolean { style, .. } => {
                let Some(outline) = self.outline() else {
                    return false;
                };
                let outline = to_world * outline;
                let scale = to_world.determinant().abs().sqrt();
                let inside = outline.winding(point) != 0;
                // How far the line reaches on the side of the outline the point is on.
                let width = style.stroke.as_ref().map_or(0.0, |s| {
                    let width = s.width * scale;
                    match s.align_on(&outline) {
                        StrokeAlign::Center => width / 2.0,
                        StrokeAlign::Inside if inside => width,
                        StrokeAlign::Outside if !inside => width,
                        StrokeAlign::Inside | StrokeAlign::Outside => 0.0,
                    }
                });
                let reach = width + tolerance;
                if !outline.bounding_box().inflate(reach, reach).contains(point) {
                    return false;
                }
                (style.fill.is_some() && inside)
                    || outline
                        .segments()
                        .any(|s| s.nearest(point, 0.1).distance_sq <= reach * reach)
            }
            Content::Group { .. } => {
                // Nothing outside the mask can be touched.
                if self
                    .clip_path()
                    .is_some_and(|p| (to_world * p).winding(point) == 0)
                {
                    return false;
                }
                self.painted_children()
                    .iter()
                    .any(|c| c.visible && c.hit(point, tolerance, to_world))
            }
            Content::Instance { shown, .. } => shown
                .0
                .iter()
                .any(|c| c.visible && c.hit(point, tolerance, to_world)),
            _ => {
                if to_world.determinant().abs() < 1e-12 {
                    return false;
                }
                let local = to_world.inverse() * point;
                self.local_box().is_some_and(|b| b.contains(local))
            }
        }
    }
}

impl ImageSpec {
    /// The pieces to draw: a part of the original and where it goes in the node's box.
    pub fn parts(&self) -> Vec<(Rect, Rect)> {
        let whole = Rect::new(0.0, 0.0, self.width, self.height);
        let Some([left, top, right, bottom]) = self.nine else {
            return vec![(self.crop, whole)];
        };
        let c = self.crop;
        // Borders cannot cross, and shrink together if the box is smaller than they are.
        let fit = |a: f64, b: f64, length: f64| {
            let (a, b) = (a.max(0.0), b.max(0.0));
            let k = if a + b > length {
                length / (a + b)
            } else {
                1.0
            };
            (a * k, b * k)
        };
        let (sl, sr) = fit(left, right, c.width());
        let (st, sb) = fit(top, bottom, c.height());
        let (dl, dr) = fit(sl, sr, self.width);
        let (dt, db) = fit(st, sb, self.height);
        let xs = [
            (c.x0, c.x0 + sl, 0.0, dl),
            (c.x0 + sl, c.x1 - sr, dl, self.width - dr),
            (c.x1 - sr, c.x1, self.width - dr, self.width),
        ];
        let ys = [
            (c.y0, c.y0 + st, 0.0, dt),
            (c.y0 + st, c.y1 - sb, dt, self.height - db),
            (c.y1 - sb, c.y1, self.height - db, self.height),
        ];
        let mut out = Vec::new();
        for (sx0, sx1, dx0, dx1) in xs {
            for (sy0, sy1, dy0, dy1) in ys {
                if sx1 > sx0 && sy1 > sy0 && dx1 > dx0 && dy1 > dy0 {
                    out.push((Rect::new(sx0, sy0, sx1, sy1), Rect::new(dx0, dy0, dx1, dy1)));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nine_slice_corners_keep_their_size() {
        let spec = ImageSpec {
            image: 1,
            width: 100.0,
            height: 60.0,
            crop: Rect::new(0.0, 0.0, 30.0, 30.0),
            nine: Some([10.0; 4]),
        };
        let parts = spec.parts();
        assert_eq!(parts.len(), 9);
        assert_eq!(
            parts[0],
            (
                Rect::new(0.0, 0.0, 10.0, 10.0),
                Rect::new(0.0, 0.0, 10.0, 10.0)
            )
        );
        assert_eq!(
            parts[4],
            (
                Rect::new(10.0, 10.0, 20.0, 20.0),
                Rect::new(10.0, 10.0, 90.0, 50.0)
            )
        );
    }
}
