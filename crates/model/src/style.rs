//! How objects are painted.

use kurbo::{BezPath, PathEl, Point, Shape as _, Vec2};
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
    /// Colors in one of the other gradient shapes.
    Shaped {
        /// Which shape.
        shape: crate::GradientShape,
        /// The center.
        from: Point,
        /// The end of the main handle.
        to: Point,
        /// The other handle's length as a multiple of the main one's.
        cross: f64,
        /// The colors.
        stops: Vec<GradientStop>,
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

/// Which side of a closed outline the line lies on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StrokeAlign {
    /// Half on each side.
    #[default]
    Center,
    /// All of it within the shape.
    Inside,
    /// All of it around the shape.
    Outside,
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
    /// Where the line lies. An open path has no inside, so its line is always centred.
    #[serde(default)]
    pub align: StrokeAlign,
    /// An arrowhead where an open path starts.
    #[serde(default)]
    pub start_arrow: bool,
    /// An arrowhead where an open path ends.
    #[serde(default)]
    pub end_arrow: bool,
    /// A grain that eats into the line.
    #[serde(default)]
    pub texture: Option<Texture>,
    /// How soft the edges are, from 0 (sharp) to 1 (fading from the middle outward).
    #[serde(default)]
    pub soft: f64,
    /// A brush tip stamped along the path instead of a plain line.
    #[serde(default)]
    pub tip: Option<crate::Brush>,
}

/// The built-in grains.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TextureKind {
    /// Fine specks.
    #[default]
    Grain,
    /// Soft patches with specks.
    Chalk,
    /// A woven cloth.
    Canvas,
    /// Rough paper.
    Paper,
    /// Fine crossing threads.
    Linen,
    /// Coarse grains.
    Sand,
    /// Courses of bricks.
    Brick,
    /// Round dots.
    Dots,
    /// Slanted stripes.
    Stripes,
    /// Lines crossing both ways at a slant.
    Crosshatch,
    /// A square net.
    Mesh,
    /// Wavy grain.
    Wood,
}

impl TextureKind {
    /// The texture a name in small letters stands for.
    pub fn named(name: &str) -> Option<TextureKind> {
        serde_json::from_value(name.into()).ok()
    }
}

/// A grain over a line.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Texture {
    /// Which one.
    pub kind: TextureKind,
    /// From 0 (none) to 1 (as strong as it gets).
    pub amount: f64,
}

/// Side of a texture tile in document pixels.
pub const TEXTURE_SIDE: u32 = 64;

/// A repeatable value from 0 to 1 for a place.
fn noise(x: u32, y: u32) -> f64 {
    let mut v = x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77);
    v ^= v >> 15;
    v = v.wrapping_mul(0x2c1b_3c6d);
    v ^= v >> 13;
    f64::from(v & 0xffff) / 65535.0
}

impl Texture {
    /// One tile, row by row: how much of the line each pixel takes away. It repeats without
    /// seams.
    pub fn tile(&self) -> Vec<u8> {
        let amount = self.amount.clamp(0.0, 1.0);
        let at = |x: u32, y: u32| {
            let value = match self.kind {
                TextureKind::Grain => noise(x, y),
                TextureKind::Chalk => {
                    // Noise on a coarse grid, blended between its points.
                    const CELL: u32 = 8;
                    let cells = TEXTURE_SIDE / CELL;
                    let (cx, cy) = (x / CELL, y / CELL);
                    let (fx, fy) = (
                        f64::from(x % CELL) / f64::from(CELL),
                        f64::from(y % CELL) / f64::from(CELL),
                    );
                    let corner = |dx, dy| noise((cx + dx) % cells + 101, (cy + dy) % cells + 57);
                    let top = corner(0, 0) * (1.0 - fx) + corner(1, 0) * fx;
                    let bottom = corner(0, 1) * (1.0 - fx) + corner(1, 1) * fx;
                    (top * (1.0 - fy) + bottom * fy) * 0.65 + noise(x, y) * 0.35
                }
                // Each pattern repeats a whole number of times across the tile.
                TextureKind::Paper => {
                    let fibre = noise(x / 4, y) * 0.5 + noise(x, y / 3 + 71) * 0.5;
                    (fibre - 0.5) * 1.4 + 0.45
                }
                TextureKind::Linen => {
                    let warp = if x.is_multiple_of(4) { 0.7 } else { 0.0 };
                    let weft = if y.is_multiple_of(4) { 0.7 } else { 0.0 };
                    f64::max(warp, weft) + noise(x, y) * 0.3
                }
                TextureKind::Sand => noise(x / 2, y / 2).powi(2),
                TextureKind::Brick => {
                    let course = y / 16;
                    let shifted = (x + if course.is_multiple_of(2) { 0 } else { 16 }) % 32;
                    if y % 16 < 2 || shifted < 2 {
                        1.0
                    } else {
                        noise(x, y) * 0.2
                    }
                }
                TextureKind::Dots => {
                    let (dx, dy) = (f64::from(x % 8) - 3.5, f64::from(y % 8) - 3.5);
                    (3.0 - dx.hypot(dy)).clamp(0.0, 1.0)
                }
                TextureKind::Stripes => f64::from(u8::from((x + y) % 8 < 3)),
                TextureKind::Crosshatch => {
                    f64::from(u8::from((x + y) % 8 < 1 || (x + 64 - y) % 8 < 1))
                }
                TextureKind::Mesh => f64::from(u8::from(x % 8 < 2 || y % 8 < 2)),
                TextureKind::Wood => {
                    let turn = std::f64::consts::TAU / 64.0;
                    let bend = (f64::from(x) * turn).sin() * 3.0;
                    let rings = ((f64::from(y) + bend) * turn * 6.0).sin();
                    0.5 + rings * 0.35 + (noise(x / 8, y) - 0.5) * 0.3
                }
                TextureKind::Canvas => {
                    let thread = |v: u32| (f64::from(v) * std::f64::consts::TAU / 8.0).sin();
                    0.5 + thread(x) * thread(y) * 0.4 + (noise(x, y) - 0.5) * 0.2
                }
            };
            (value.clamp(0.0, 1.0) * amount * 255.0).round() as u8
        };
        (0..TEXTURE_SIDE)
            .flat_map(|y| (0..TEXTURE_SIDE).map(move |x| at(x, y)))
            .collect()
    }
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
            align: StrokeAlign::default(),
            start_arrow: false,
            end_arrow: false,
            texture: None,
            soft: 0.0,
            tip: None,
        }
    }

    /// The width to draw and the spread of the blur that give the soft edge.
    pub fn softened(&self) -> (f64, f64) {
        let soft = if self.soft.is_finite() {
            self.soft.clamp(0.0, 1.0)
        } else {
            0.0
        };
        (self.width * (1.0 - soft * 0.5), self.width * soft / 6.0)
    }

    /// Where the line lies on this path: centred unless every run is closed.
    pub fn align_on(&self, path: &BezPath) -> StrokeAlign {
        let mut open = false;
        for element in path.elements() {
            match element {
                PathEl::MoveTo(_) if open => return StrokeAlign::Center,
                PathEl::MoveTo(_) => {}
                PathEl::ClosePath => open = false,
                _ => open = true,
            }
        }
        if open {
            StrokeAlign::Center
        } else {
            self.align
        }
    }

    /// The line to draw along the path before cutting one side away for `align`. It is twice
    /// as wide, with dashes that leave the same gaps; round ends would swell with the width
    /// and close them, so dash ends are cut flat.
    pub fn drawn(&self, align: StrokeAlign) -> Stroke {
        let mut line = self.clone();
        if align == StrokeAlign::Center {
            return line;
        }
        line.width *= 2.0;
        // Round and square ends reach half the width past each end of a dash.
        let ends = if self.cap == Cap::Butt {
            0.0
        } else {
            self.width
        };
        line.dash = self
            .dash
            .map(|[on, off]| [on + ends, off - ends])
            .filter(|&[_, off]| off > 0.0);
        line.cap = Cap::Butt;
        line
    }

    /// How far beyond the path the line and its arrowheads can reach.
    pub fn reach(&self) -> f64 {
        let width = self.width.max(0.0);
        let arrows = if self.start_arrow || self.end_arrow {
            arrow_size(width)
        } else {
            0.0
        };
        // A line outside the path is all on one side, so it goes twice as far.
        let sides = if self.align == StrokeAlign::Outside {
            4.0
        } else {
            2.0
        };
        let tip = self.tip.map_or(0.0, |t| t.reach(width));
        (width * sides).max(arrows).max(tip) + self.softened().1 * 3.0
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
    /// Turns what is behind to its negative; the object's own colors are not used.
    Invert,
    /// Cuts through to the canvas color.
    Erase,
    Average,
    Negation,
    Additive,
    Subtractive,
}

/// A live effect: drawn from the object every time, so the object stays editable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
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
        /// How far the shape is grown before softening.
        #[serde(default)]
        spread: f64,
    },
    /// A soft halo around the object.
    Glow {
        /// Softness.
        blur: f64,
        /// Halo color.
        color: Color,
        /// How far the shape is grown before softening.
        #[serde(default)]
        spread: f64,
    },
    /// The object itself out of focus.
    Blur {
        /// Amount.
        radius: f64,
    },
    /// A soft shade just inside the edge; with no offset, a glow inward.
    InnerShadow {
        /// Offset to the right.
        dx: f64,
        /// Offset down.
        dy: f64,
        /// Softness.
        blur: f64,
        /// Shade color.
        color: Color,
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
    /// A raised edge around the outside, in its own color.
    OuterBevel {
        /// How far out it reaches.
        width: f64,
        /// From 0 to 1.
        strength: f64,
        /// Where the light comes from, in degrees anticlockwise from the right.
        angle: f64,
        /// The edge's color.
        color: Color,
    },
    /// Light and shade just outside, as if pressed out of the background or into it.
    Emboss {
        /// Depth.
        width: f64,
        /// From 0 to 1.
        strength: f64,
        /// Where the light comes from.
        angle: f64,
        /// Pressed in rather than raised.
        inset: bool,
    },
    /// The outline drawn out in one direction, as a solid side.
    SolidShadow {
        /// The direction, in degrees anticlockwise from the right.
        angle: f64,
        /// Length.
        distance: f64,
        /// Color of the side.
        color: Color,
    },
    /// Every color turned to its negative.
    Invert,
    /// Colors turned around the color wheel, made richer or lighter.
    HueSaturation {
        /// Degrees around the wheel, -180 to 180. With `colorize`, the hue to use.
        hue: f64,
        /// -1 to 1.
        saturation: f64,
        /// -1 to 1.
        lightness: f64,
        /// One hue for everything.
        colorize: bool,
    },
    /// Stretches and bends brightness, overall and per channel.
    Levels {
        /// All channels.
        rgb: Tones,
        /// Red alone.
        red: Tones,
        /// Green alone.
        green: Tones,
        /// Blue alone.
        blue: Tones,
    },
    /// Levels chosen from the picture, so that it uses the whole range.
    AutoLevels,
    /// Brightness mapped through curves given as points from 0 to 255.
    Curves {
        /// All channels.
        rgb: Vec<[u8; 2]>,
        /// Red alone.
        red: Vec<[u8; 2]>,
        /// Green alone.
        green: Vec<[u8; 2]>,
        /// Blue alone.
        blue: Vec<[u8; 2]>,
    },
    /// The object's shape in one color. The color's alpha says how much.
    ColorFill {
        /// The color.
        color: Color,
        /// How it mixes with the object's own colors.
        blend: Blend,
    },
    /// Dark parts stay and light parts become see-through.
    ConvertToAlpha,
    /// Only the edges, dark on light.
    FindEdges,
    /// Streaks in one direction.
    MotionBlur {
        /// Length.
        distance: f64,
        /// Direction in degrees.
        angle: f64,
    },
    /// Spun around the middle.
    RadialBlur {
        /// Degrees of spin.
        amount: f64,
    },
    /// Streaks out from the middle.
    ZoomBlur {
        /// Percent of the distance from the middle.
        amount: f64,
    },
    /// Edges made crisper (unsharp mask).
    Sharpen {
        /// Strength; 1 is 100%.
        amount: f64,
        /// How wide an edge.
        radius: f64,
        /// Differences smaller than this, 0 to 255, are left alone.
        threshold: f64,
    },
    /// A line along the edge of whatever the object shows.
    Outline {
        /// Line width.
        width: f64,
        /// Inside, centred on or outside the edge.
        position: StrokeAlign,
        /// Line color.
        color: Color,
    },
    /// A two-color fade laid over the object.
    GradientOverlay {
        /// The color at the start.
        from: Color,
        /// The color at the end.
        to: Color,
        /// Direction in degrees anticlockwise from the right.
        angle: f64,
        /// How it mixes with the object.
        blend: Blend,
    },
    /// A woven or grainy cloth over the object.
    PatternOverlay {
        /// Which texture.
        texture: TextureKind,
        /// From 0 to 1.
        amount: f64,
    },
    /// Soft folds of light inside the shape, as on satin.
    Satin {
        /// Color of the folds; its alpha says how strong.
        color: Color,
        /// How far the two copies of the shape are set apart.
        distance: f64,
        /// Softness.
        blur: f64,
        /// Direction in degrees.
        angle: f64,
    },
    /// Random specks.
    Noise {
        /// 0 to 1.
        amount: f64,
        /// Colored specks rather than gray ones.
        color: bool,
    },
}

/// One channel's levels: input from `low` to `high` is stretched, bent by `gamma`, and put
/// into the range `out_low` to `out_high`. All but `gamma` are from 0 to 255.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Tones {
    /// Input black.
    pub low: f64,
    /// Input white.
    pub high: f64,
    /// Middle tones: above 1 lightens.
    pub gamma: f64,
    /// Output black.
    pub out_low: f64,
    /// Output white.
    pub out_high: f64,
}

impl Default for Tones {
    fn default() -> Self {
        Tones {
            low: 0.0,
            high: 255.0,
            gamma: 1.0,
            out_low: 0.0,
            out_high: 255.0,
        }
    }
}

impl Effect {
    /// How far outside the object the effect can paint.
    pub fn reach(&self) -> f64 {
        match *self {
            Effect::Shadow {
                dx,
                dy,
                blur,
                spread,
                ..
            } => dx.abs().max(dy.abs()) + blur.abs() * 3.0 + spread.abs(),
            Effect::Glow { blur, spread, .. } => blur.abs() * 3.0 + spread.abs(),
            Effect::Outline { width, .. } => width.abs(),
            Effect::Blur { radius } => radius.abs() * 3.0,
            Effect::OuterBevel { width, .. } | Effect::Emboss { width, .. } => width.abs() * 2.0,
            Effect::SolidShadow { distance, .. } => distance.abs(),
            Effect::MotionBlur { distance, .. } => distance.abs(),
            Effect::RadialBlur { .. } => 64.0,
            Effect::ZoomBlur { .. } => 64.0,
            _ => 0.0,
        }
    }

    /// Whether the effect can only be worked out on the object's own pixels, as opposed to
    /// being painted while the object is drawn.
    pub fn needs_pixels(&self) -> bool {
        // Spreading needs the pixels; a plain shadow or glow does not.
        if let Effect::Shadow { spread, .. } | Effect::Glow { spread, .. } = self {
            return *spread != 0.0;
        }
        !matches!(
            self,
            Effect::Shadow { .. }
                | Effect::Glow { .. }
                | Effect::Blur { .. }
                | Effect::InnerShadow { .. }
                | Effect::Bevel { .. }
                | Effect::Adjust { .. }
        )
    }

    /// How to paint an effect that lies on the inside of the object.
    pub fn inner(&self) -> Option<Inner> {
        match *self {
            Effect::Bevel {
                width,
                strength,
                angle,
            } if width != 0.0 => Some(Inner {
                sides: bevel_sides(width, strength, angle).to_vec(),
                blur: width.abs() / 2.0,
                reach: width.abs(),
                turns: true,
            }),
            Effect::InnerShadow {
                dx,
                dy,
                blur,
                color,
            } => Some(Inner {
                sides: vec![(Vec2::new(dx, dy), color)],
                blur: blur.abs(),
                reach: dx.abs().max(dy.abs()) + blur.abs() * 3.0,
                turns: false,
            }),
            _ => None,
        }
    }
}

/// An effect painted inside the object: for each side, the object's surround is shifted,
/// painted in a color, blurred and clipped to the object.
#[derive(Debug, Clone)]
pub struct Inner {
    /// Shift and color of each pass.
    pub sides: Vec<(Vec2, Color)>,
    /// Softness.
    pub blur: f64,
    /// The farthest the shade comes in from the edge.
    pub reach: f64,
    /// Whether the shifts turn with the object. A shadow's do not.
    pub turns: bool,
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
