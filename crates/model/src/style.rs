//! How objects are painted.

use kurbo::{BezPath, Point, Shape as _, Vec2};
use serde::{Deserialize, Serialize};

/// Straight (not premultiplied) RGBA.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color(pub [u8; 4]);

impl Color {
    /// Opaque white.
    pub const WHITE: Color = Color([255; 4]);
    /// Opaque black.
    pub const BLACK: Color = Color([0, 0, 0, 255]);
    /// Fully transparent.
    pub const CLEAR: Color = Color([0; 4]);
}

/// One color of a gradient.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GradientStop {
    /// Position from 0 to 1.
    pub offset: f64,
    /// Color there.
    pub color: Color,
}

/// What fills an area or a line. Gradient points are fractions of the object's box, so a
/// gradient follows the object when it is resized.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Paint {
    /// One color.
    Solid {
        /// The color.
        color: Color,
    },
    /// Colors along a line.
    Linear {
        /// Where offset 0 is.
        from: Point,
        /// Where offset 1 is.
        to: Point,
        /// The colors.
        stops: Vec<GradientStop>,
    },
    /// A picture repeated.
    Pattern {
        /// Which stored picture.
        image: u32,
        /// Size of one tile as a multiple of the picture.
        scale: f64,
    },
    /// Colors spreading from a center.
    Radial {
        /// Where offset 0 is.
        from: Point,
        /// A point where offset 1 is; its distance from `from` is the radius.
        to: Point,
        /// The colors.
        stops: Vec<GradientStop>,
    },
}

impl Paint {
    /// A single color.
    pub fn solid(color: Color) -> Self {
        Paint::Solid { color }
    }
}

/// How the ends of an open line look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cap {
    /// Cut off at the end.
    Butt,
    /// Rounded.
    #[default]
    Round,
    /// Squared, reaching past the end.
    Square,
}

/// How corners of a line look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Join {
    /// Sharp.
    Miter,
    /// Rounded.
    #[default]
    Round,
    /// Cut off.
    Bevel,
}

/// The outline of an object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    /// Line color or gradient.
    pub paint: Paint,
    /// Line width in document pixels.
    pub width: f64,
    /// Lengths of dash and gap; solid when absent.
    #[serde(default)]
    pub dash: Option<[f64; 2]>,
    /// Ends of open lines and of dashes.
    #[serde(default)]
    pub cap: Cap,
    /// Corners.
    #[serde(default)]
    pub join: Join,
    /// An arrowhead where an open path starts.
    #[serde(default)]
    pub start_arrow: bool,
    /// An arrowhead where an open path ends.
    #[serde(default)]
    pub end_arrow: bool,
}

impl Stroke {
    /// A solid line with round ends and corners.
    pub fn new(paint: Paint, width: f64) -> Self {
        Stroke {
            paint,
            width,
            dash: None,
            cap: Cap::default(),
            join: Join::default(),
            start_arrow: false,
            end_arrow: false,
        }
    }

    /// How far beyond the path the line and its arrowheads can reach.
    pub fn reach(&self) -> f64 {
        let width = self.width.max(0.0);
        let arrows = if self.start_arrow || self.end_arrow {
            arrow_size(width)
        } else {
            0.0
        };
        (width * 2.0).max(arrows)
    }
}

/// Length of an arrowhead for a line width.
pub fn arrow_size(width: f64) -> f64 {
    (width * 4.0).max(8.0)
}

/// How an object mixes with what is behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[allow(missing_docs)]
pub enum Blend {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

/// A live effect: drawn from the object every time, so the object stays editable.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Effect {
    /// A soft copy offset behind the object.
    Shadow {
        /// Offset to the right.
        dx: f64,
        /// Offset down.
        dy: f64,
        /// Softness.
        blur: f64,
        /// Shadow color.
        color: Color,
    },
    /// A soft halo around the object.
    Glow {
        /// Softness.
        blur: f64,
        /// Halo color.
        color: Color,
    },
    /// The object itself out of focus.
    Blur {
        /// Amount.
        radius: f64,
    },
    /// A raised edge: light along one side of the inside and shade along the other.
    Bevel {
        /// How far in from the edge it reaches.
        width: f64,
        /// From 0 (none) to 1 (pure white and black).
        strength: f64,
        /// Where the light comes from, in degrees anticlockwise from the right.
        angle: f64,
    },
    /// Changes to the object's colors, each from -1 to 1 with 0 leaving them alone.
    Adjust {
        /// Darker or lighter.
        brightness: f64,
        /// Flatter or stronger.
        contrast: f64,
        /// Grayer or richer.
        saturation: f64,
    },
}

impl Effect {
    /// How far outside the object the effect can paint.
    pub fn reach(&self) -> f64 {
        match *self {
            Effect::Shadow { dx, dy, blur, .. } => dx.abs().max(dy.abs()) + blur.abs() * 3.0,
            Effect::Glow { blur, .. } => blur.abs() * 3.0,
            Effect::Blur { radius } => radius.abs() * 3.0,
            Effect::Adjust { .. } | Effect::Bevel { .. } => 0.0,
        }
    }
}

/// One side of a bevel: what to shift the object's surround by, and its color. Painted with
/// [`surround`], blurred and clipped to the object, the surround shows as a soft inner edge.
pub fn bevel_sides(width: f64, strength: f64, angle: f64) -> [(Vec2, Color); 2] {
    let (sin, cos) = angle.to_radians().sin_cos();
    let toward_light = Vec2::new(cos, -sin) * width.abs();
    let a = (strength.clamp(0.0, 1.0) * 255.0).round() as u8;
    [
        (-toward_light, Color([255, 255, 255, a])),
        (toward_light, Color([0, 0, 0, a])),
    ]
}

/// A large box with the outline cut out of it (fill with the even-odd rule).
pub fn surround(outline: &BezPath, width: f64) -> BezPath {
    let margin = width.abs() * 4.0 + 8.0;
    let mut path = outline.bounding_box().inflate(margin, margin).to_path(0.1);
    path.extend(outline.iter());
    path
}

/// Fill and outline.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Style {
    /// Inside paint.
    pub fill: Option<Paint>,
    /// Outline.
    pub stroke: Option<Stroke>,
}
