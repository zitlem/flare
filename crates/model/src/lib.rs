//! The document: objects that stay editable. It knows nothing about drawing or the interface.

pub mod sample;

pub use kurbo;
use kurbo::{BezPath, Rect, Shape as _};

/// Straight (not premultiplied) RGBA.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color(pub [u8; 4]);

impl Color {
    /// Opaque white.
    pub const WHITE: Color = Color([255; 4]);
}

/// How the inside of an object is painted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fill {
    /// One color.
    Solid(Color),
    /// Linear gradient from the left to the right edge of the object.
    Linear(Color, Color),
}

/// The outline of an object.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    /// Line color.
    pub color: Color,
    /// Line width in document pixels.
    pub width: f64,
}

/// One drawn thing: a path and how it looks.
#[derive(Debug, Clone)]
pub struct Object {
    path: BezPath,
    fill: Option<Fill>,
    stroke: Option<Stroke>,
    geometry: Rect,
    bounds: Rect,
}

impl Object {
    /// Creates an object from its path and appearance.
    pub fn new(path: BezPath, fill: Option<Fill>, stroke: Option<Stroke>) -> Self {
        let geometry = path.bounding_box();
        // Sharp corners can reach past half the width: allow for the miter limit of 4.
        let reach = stroke.map_or(0.0, |s| s.width.max(0.0) * 2.0);
        Object {
            path,
            fill,
            stroke,
            geometry,
            bounds: geometry.inflate(reach, reach),
        }
    }

    /// The editable outline.
    pub fn path(&self) -> &BezPath {
        &self.path
    }

    /// Inside paint, if any.
    pub fn fill(&self) -> Option<Fill> {
        self.fill
    }

    /// Outline, if any.
    pub fn stroke(&self) -> Option<Stroke> {
        self.stroke
    }

    /// Box around the path itself.
    pub fn geometry(&self) -> Rect {
        self.geometry
    }

    /// Box around everything the object can paint.
    pub fn bounds(&self) -> Rect {
        self.bounds
    }
}

/// A canvas and the objects on it, back to front.
#[derive(Debug, Clone)]
pub struct Document {
    width: f64,
    height: f64,
    background: Color,
    objects: Vec<Object>,
}

impl Document {
    /// An empty white canvas. Sizes are kept between 1 and 100,000 pixels.
    pub fn new(width: f64, height: f64) -> Self {
        let size = |v: f64| {
            if v.is_finite() {
                v.clamp(1.0, 100_000.0)
            } else {
                1.0
            }
        };
        Document {
            width: size(width),
            height: size(height),
            background: Color::WHITE,
            objects: Vec::new(),
        }
    }

    /// The canvas rectangle, with its top left at the origin.
    pub fn canvas(&self) -> Rect {
        Rect::new(0.0, 0.0, self.width, self.height)
    }

    /// Canvas color.
    pub fn background(&self) -> Color {
        self.background
    }

    /// Objects, back to front.
    pub fn objects(&self) -> &[Object] {
        &self.objects
    }

    /// Adds an object in front of the others.
    pub fn push(&mut self, object: Object) {
        self.objects.push(object);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bad_sizes_are_made_usable() {
        assert_eq!(
            Document::new(f64::NAN, -5.0).canvas(),
            Rect::new(0.0, 0.0, 1.0, 1.0)
        );
    }

    #[test]
    fn bounds_include_the_stroke() {
        let stroke = Stroke {
            color: Color::WHITE,
            width: 2.0,
        };
        let object = Object::new(
            Rect::new(10.0, 10.0, 20.0, 20.0).to_path(0.1),
            None,
            Some(stroke),
        );
        assert_eq!(object.geometry(), Rect::new(10.0, 10.0, 20.0, 20.0));
        assert_eq!(object.bounds(), Rect::new(6.0, 6.0, 24.0, 24.0));
    }

    #[test]
    fn sample_is_the_same_every_time() {
        let paths = |d: Document| {
            d.objects()
                .iter()
                .map(|o| o.path().to_svg())
                .collect::<Vec<_>>()
        };
        let first = paths(sample::scene(4000.0, 3000.0, 40));
        assert_eq!(first.len(), 40);
        assert_eq!(first, paths(sample::scene(4000.0, 3000.0, 40)));
    }
}
