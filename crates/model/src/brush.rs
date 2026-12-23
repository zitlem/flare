//! Brush tips: a stroke drawn as a run of stamps along its path. The stamps are worked out from
//! the path every time, so the path stays editable. Every "random" choice comes from the
//! stamp's number, so a drawing always looks the same.

use crate::{Color, Stroke, Texture, TextureKind};
use kurbo::{Affine, BezPath, Circle, Ellipse, PathEl, Point, Rect, Shape as _, Vec2};
use serde::{Deserialize, Serialize};
use std::f64::consts::{PI, TAU};

/// Most stamps along one path.
const MOST: usize = 4000;

/// What one stamp looks like.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[allow(missing_docs)]
pub enum Tip {
    #[default]
    Round,
    Square,
    /// Several hairs side by side.
    Bristles,
    /// Drops of different sizes around the path.
    Splatter,
    /// Small turned squares around the path.
    Confetti,
    /// Short strands sticking out.
    Fur,
    /// Loops of thread.
    Yarn,
    /// Rings, for a line with a hollow middle.
    Rings,
    // The image hose.
    Stars,
    Leaves,
    Hearts,
    Bubbles,
    Arrows,
    /// A picture of the person's own.
    Picture,
}

/// The settings of a brush tip.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Brush {
    /// The stamp.
    pub tip: Tip,
    /// Distance between stamps as a fraction of the line width.
    pub spacing: f64,
    /// Thickness across the stamp's angle as a fraction of its length; 1 is as long as wide.
    pub aspect: f64,
    /// The stamp's angle in degrees.
    pub angle: f64,
    /// Turn each stamp with the path.
    pub follow: bool,
    /// Turn each stamp a chance amount.
    pub spin: bool,
    /// How far stamps stray from the path, as a fraction of the width.
    pub scatter: f64,
    /// How much stamp sizes differ, 0 to 1.
    pub jitter: f64,
    /// The stored picture, for a picture tip.
    pub picture: Option<u32>,
}

impl Default for Brush {
    fn default() -> Self {
        Brush {
            tip: Tip::Round,
            spacing: 0.15,
            aspect: 1.0,
            angle: 0.0,
            follow: false,
            spin: false,
            scatter: 0.0,
            jitter: 0.0,
            picture: None,
        }
    }
}

/// Where one stamp goes.
#[derive(Debug, Clone, Copy)]
pub struct Stamp {
    /// Its middle.
    pub at: Point,
    /// Its turn in radians.
    pub angle: f64,
    /// Its size.
    pub size: f64,
    /// Its number along the path.
    pub number: u32,
}

/// A repeatable value from 0 to 1.
fn chance(number: u32, salt: u32) -> f64 {
    let mut v = number.wrapping_mul(0x9e37_79b1) ^ salt.wrapping_mul(0x85eb_ca77) ^ 0x5bd1_e995;
    v ^= v >> 15;
    v = v.wrapping_mul(0x2c1b_3c6d);
    v ^= v >> 13;
    f64::from(v & 0xffff) / 65535.0
}

fn within(v: f64, low: f64, high: f64, or: f64) -> f64 {
    if v.is_finite() {
        v.clamp(low, high)
    } else {
        or
    }
}

impl Brush {
    /// How far past the line's own width the stamps can reach.
    pub fn reach(&self, width: f64) -> f64 {
        width * (within(self.scatter, 0.0, 5.0, 0.0) + 1.0)
    }

    /// The places of the stamps along a path, evenly spaced.
    pub fn stamps(&self, path: &BezPath, width: f64) -> Vec<Stamp> {
        let width = within(width, 0.0, 2000.0, 0.0);
        let mut out = Vec::new();
        if width <= 0.0 {
            return out;
        }
        let step = (width * within(self.spacing, 0.02, 20.0, 0.2)).max(0.5);
        let mut runs: Vec<Vec<Point>> = Vec::new();
        kurbo::flatten(path, 0.25, |element| match element {
            PathEl::MoveTo(p) => runs.push(vec![p]),
            PathEl::LineTo(p) => {
                if let Some(run) = runs.last_mut() {
                    run.push(p);
                }
            }
            PathEl::ClosePath => {
                if let Some(run) = runs.last_mut()
                    && let Some(&first) = run.first()
                {
                    run.push(first);
                }
            }
            PathEl::QuadTo(..) | PathEl::CurveTo(..) => {}
        });
        let mut number = 0u32;
        for run in runs {
            // Distance into the current segment of the next stamp.
            let mut next = 0.0;
            for pair in run.windows(2) {
                let along = pair[1] - pair[0];
                let length = along.hypot();
                if !(length > 1e-9 && length.is_finite()) {
                    continue;
                }
                let direction = along / length;
                while next <= length && out.len() < MOST {
                    let across = Vec2::new(-direction.y, direction.x);
                    let scatter = within(self.scatter, 0.0, 5.0, 0.0) * width;
                    let offset = across * ((chance(number, 1) - 0.5) * 2.0 * scatter)
                        + direction * ((chance(number, 2) - 0.5) * scatter);
                    let mut angle = within(self.angle, -36000.0, 36000.0, 0.0).to_radians();
                    if self.follow {
                        angle += direction.atan2();
                    }
                    if self.spin {
                        angle += chance(number, 3) * TAU;
                    }
                    let jitter = within(self.jitter, 0.0, 1.0, 0.0);
                    out.push(Stamp {
                        at: pair[0] + direction * next + offset,
                        angle,
                        size: width * (1.0 - jitter * chance(number, 4)),
                        number,
                    });
                    number += 1;
                    next += step;
                }
                next -= length;
            }
            // A lone point still leaves a mark.
            if run.len() == 1 && out.len() < MOST {
                out.push(Stamp {
                    at: run[0],
                    angle: 0.0,
                    size: width,
                    number,
                });
            }
        }
        out
    }

    /// All the stamps as one outline to fill. Empty for a picture tip.
    pub fn outline(&self, path: &BezPath, width: f64) -> BezPath {
        let mut out = BezPath::new();
        if self.tip == Tip::Picture {
            return out;
        }
        let aspect = within(self.aspect, 0.02, 1.0, 1.0);
        for stamp in self.stamps(path, width) {
            let shape = one(self.tip, stamp.size, aspect, stamp.number);
            let place = Affine::translate(stamp.at.to_vec2()) * Affine::rotate(stamp.angle);
            out.extend((place * shape).iter());
        }
        out
    }
}

fn star(radius: f64) -> BezPath {
    let mut path = BezPath::new();
    for i in 0..10 {
        let r = if i % 2 == 0 { radius } else { radius * 0.45 };
        let a = f64::from(i) * PI / 5.0 - PI / 2.0;
        let p = Point::new(a.cos() * r, a.sin() * r);
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    path.close_path();
    path
}

/// One stamp of a tip around the origin. Every shape winds the same way, so that overlapping
/// stamps fill as one.
fn one(tip: Tip, size: f64, aspect: f64, number: u32) -> BezPath {
    let r = size / 2.0;
    let circle = |x: f64, y: f64, r: f64| Circle::new((x, y), r).to_path(0.1);
    let mut out = BezPath::new();
    match tip {
        Tip::Round | Tip::Picture => {
            out = Ellipse::new(Point::ZERO, (r, r * aspect), 0.0).to_path(0.1);
        }
        Tip::Square => out = Rect::new(-r, -r * aspect, r, r * aspect).to_path(0.1),
        Tip::Bristles => {
            for i in 0..7u32 {
                let x = (chance(i, 7) - 0.5) * size;
                let y = (f64::from(i) / 6.0 - 0.5) * size * 0.9;
                out.extend(circle(x * 0.15, y, size * 0.05).iter());
            }
        }
        Tip::Splatter => {
            for i in 0..4u32 {
                let a = chance(number, 10 + i) * TAU;
                let d = chance(number, 20 + i) * r;
                let drop = size * 0.02 + chance(number, 30 + i).powi(3) * size * 0.16;
                out.extend(circle(a.cos() * d, a.sin() * d, drop).iter());
            }
        }
        Tip::Confetti => {
            let side = size * 0.18;
            let square = Rect::new(-side, -side * 0.6, side, side * 0.6).to_path(0.1);
            out = Affine::rotate(chance(number, 5) * TAU) * square;
        }
        Tip::Fur => {
            for i in 0..3u32 {
                let a = chance(number, 40 + i) * TAU;
                let end = Point::new(a.cos() * r, a.sin() * r);
                let side = Vec2::new(-a.sin(), a.cos()) * (size * 0.03);
                out.move_to(side.to_point());
                out.line_to(end);
                out.line_to((-side).to_point());
                out.close_path();
            }
        }
        Tip::Yarn | Tip::Rings => {
            let outer = if tip == Tip::Yarn { r * 0.8 } else { r };
            let inner = outer * if tip == Tip::Yarn { 0.8 } else { 0.55 };
            out = circle(0.0, 0.0, outer);
            // The other way round, to leave a hole.
            out.extend(circle(0.0, 0.0, inner).reverse_subpaths().iter());
        }
        Tip::Stars => out = star(r),
        Tip::Leaves => {
            out.move_to((-r, 0.0));
            out.curve_to((-r * 0.3, -r * 0.8), (r * 0.5, -r * 0.6), (r, 0.0));
            out.curve_to((r * 0.5, r * 0.6), (-r * 0.3, r * 0.8), (-r, 0.0));
            out.close_path();
        }
        Tip::Hearts => {
            out.move_to((0.0, r * 0.9));
            out.curve_to((-r * 1.6, -r * 0.2), (-r * 0.6, -r * 1.3), (0.0, -r * 0.4));
            out.curve_to((r * 0.6, -r * 1.3), (r * 1.6, -r * 0.2), (0.0, r * 0.9));
            out.close_path();
        }
        Tip::Bubbles => {
            out = circle(0.0, 0.0, r);
            out.extend(circle(0.0, 0.0, r * 0.85).reverse_subpaths().iter());
            out.extend(circle(-r * 0.35, -r * 0.35, r * 0.18).iter());
        }
        Tip::Arrows => {
            out.move_to((r, 0.0));
            out.line_to((0.0, r * 0.7));
            out.line_to((0.0, r * 0.25));
            out.line_to((-r, r * 0.25));
            out.line_to((-r, -r * 0.25));
            out.line_to((0.0, -r * 0.25));
            out.line_to((0.0, -r * 0.7));
            out.close_path();
        }
    }
    out
}

/// The brush presets, by the categories Fireworks uses.
pub const PRESETS: &[(&str, &[&str])] = &[
    (
        "Pencil",
        &["1-Pixel Hard", "1-Pixel Soft", "Colored Pencil", "Graphite"],
    ),
    (
        "Basic",
        &["Hard Line", "Hard Rounded", "Soft Line", "Soft Rounded"],
    ),
    ("Air Brush", &["Basic", "Textured"]),
    (
        "Calligraphy",
        &["Bamboo", "Basic", "Quill", "Ribbon", "Wet"],
    ),
    ("Charcoal", &["Creamy", "Pastel", "Soft", "Textured"]),
    ("Crayon", &["Basic", "Rake", "Thick"]),
    (
        "Felt Tip",
        &["Dark Marker", "Highlighter", "Light Marker", "Thin"],
    ),
    (
        "Oil",
        &[
            "Bristle",
            "Broad Splatter",
            "Splatter",
            "Strands",
            "Textured Bristle",
        ],
    ),
    ("Watercolor", &["Heavy", "Strands", "Thick", "Thin"]),
    ("Random", &["Confetti", "Dots", "Fur", "Squares", "Yarn"]),
    (
        "Unnatural",
        &[
            "3D",
            "3D Glow",
            "Chameleon",
            "Fluid Splatter",
            "Outline",
            "Paint Splatter",
            "Toothpaste",
            "Viscous Alien",
        ],
    ),
    (
        "Image Hose",
        &["Arrows", "Bubbles", "Hearts", "Leaves", "Stars"],
    ),
];

fn alpha(stroke: &mut Stroke, part: f64) {
    let scale = |c: &mut Color| c.0[3] = (f64::from(c.0[3]) * part).round() as u8;
    match &mut stroke.paint {
        crate::Paint::Solid { color } => scale(color),
        other => other
            .stops_mut()
            .into_iter()
            .flatten()
            .for_each(|s| scale(&mut s.color)),
    }
}

/// Gives a stroke a preset's look, keeping its width and color. False if there is no such
/// preset.
pub fn apply_preset(stroke: &mut Stroke, category: &str, name: &str) -> bool {
    let known = PRESETS
        .iter()
        .any(|(c, names)| *c == category && names.contains(&name));
    if !known {
        return false;
    }
    let grain = |kind, amount| Some(Texture { kind, amount });
    let tip = |tip, spacing| Brush {
        tip,
        spacing,
        ..Brush::default()
    };
    let flat = |aspect, angle| Brush {
        aspect,
        angle,
        spacing: 0.08,
        ..Brush::default()
    };
    let scattered = |tip, spacing, scatter, jitter| Brush {
        tip,
        spacing,
        scatter,
        jitter,
        ..Brush::default()
    };
    stroke.tip = None;
    stroke.soft = 0.0;
    stroke.texture = None;
    stroke.dash = None;
    match (category, name) {
        ("Pencil", "1-Pixel Hard" | "1-Pixel Soft") => stroke.width = 1.0,
        ("Pencil", "Colored Pencil") => stroke.texture = grain(TextureKind::Grain, 0.4),
        ("Pencil", _) => stroke.texture = grain(TextureKind::Grain, 0.7),
        ("Basic", "Hard Line") => stroke.cap = crate::Cap::Square,
        ("Basic", "Hard Rounded") => stroke.cap = crate::Cap::Round,
        ("Basic", "Soft Line") => {
            stroke.cap = crate::Cap::Square;
            stroke.soft = 0.5;
        }
        ("Basic", _) => {
            stroke.cap = crate::Cap::Round;
            stroke.soft = 0.5;
        }
        ("Air Brush", _) => {
            stroke.soft = 1.0;
            if name == "Textured" {
                stroke.texture = grain(TextureKind::Sand, 0.6);
            }
        }
        ("Calligraphy", "Bamboo") => stroke.tip = Some(flat(0.45, 20.0)),
        ("Calligraphy", "Basic") => stroke.tip = Some(flat(0.3, 45.0)),
        ("Calligraphy", "Quill") => {
            stroke.tip = Some(flat(0.2, 45.0));
            stroke.soft = 0.15;
        }
        ("Calligraphy", "Ribbon") => stroke.tip = Some(flat(0.1, 90.0)),
        ("Calligraphy", _) => {
            stroke.tip = Some(flat(0.4, 40.0));
            stroke.soft = 0.3;
        }
        ("Charcoal", "Creamy") => stroke.texture = grain(TextureKind::Chalk, 0.35),
        ("Charcoal", "Pastel") => stroke.texture = grain(TextureKind::Chalk, 0.65),
        ("Charcoal", "Soft") => {
            stroke.soft = 0.5;
            stroke.texture = grain(TextureKind::Grain, 0.5);
        }
        ("Charcoal", _) => {
            stroke.soft = 0.3;
            stroke.texture = grain(TextureKind::Sand, 0.85);
        }
        ("Crayon", "Basic") => stroke.texture = grain(TextureKind::Paper, 0.8),
        ("Crayon", "Rake") => {
            stroke.tip = Some(tip(Tip::Bristles, 0.1));
            stroke.texture = grain(TextureKind::Paper, 0.5);
        }
        ("Crayon", _) => stroke.texture = grain(TextureKind::Canvas, 0.7),
        ("Felt Tip", "Highlighter") => {
            stroke.cap = crate::Cap::Butt;
            stroke.tip = Some(flat(0.4, 90.0));
            alpha(stroke, 0.45);
        }
        ("Felt Tip", "Light Marker") => alpha(stroke, 0.7),
        ("Felt Tip", "Dark Marker") => stroke.soft = 0.08,
        ("Felt Tip", _) => {}
        ("Oil", "Bristle") => stroke.tip = Some(tip(Tip::Bristles, 0.08)),
        ("Oil", "Broad Splatter") => stroke.tip = Some(scattered(Tip::Splatter, 0.5, 0.8, 0.5)),
        ("Oil", "Splatter") => stroke.tip = Some(scattered(Tip::Splatter, 0.35, 0.3, 0.3)),
        ("Oil", "Strands") => {
            stroke.tip = Some(Brush {
                follow: true,
                ..tip(Tip::Bristles, 0.08)
            });
        }
        ("Oil", _) => {
            stroke.tip = Some(Brush {
                follow: true,
                ..tip(Tip::Bristles, 0.08)
            });
            stroke.texture = grain(TextureKind::Canvas, 0.6);
        }
        ("Watercolor", _) => {
            stroke.soft = if name == "Thin" { 0.2 } else { 0.55 };
            if name == "Strands" {
                stroke.tip = Some(tip(Tip::Bristles, 0.08));
            }
            alpha(stroke, if name == "Heavy" { 0.75 } else { 0.55 });
        }
        ("Random", "Confetti") => stroke.tip = Some(scattered(Tip::Confetti, 0.25, 0.6, 0.4)),
        ("Random", "Dots") => stroke.tip = Some(scattered(Tip::Round, 0.9, 0.6, 0.7)),
        ("Random", "Fur") => stroke.tip = Some(scattered(Tip::Fur, 0.1, 0.1, 0.4)),
        ("Random", "Squares") => {
            stroke.tip = Some(Brush {
                spin: true,
                ..scattered(Tip::Square, 0.8, 0.5, 0.6)
            });
        }
        ("Random", _) => stroke.tip = Some(scattered(Tip::Yarn, 0.3, 0.35, 0.3)),
        ("Unnatural", "3D") => stroke.tip = Some(tip(Tip::Rings, 0.2)),
        ("Unnatural", "3D Glow") => {
            stroke.tip = Some(tip(Tip::Rings, 0.2));
            stroke.soft = 0.5;
        }
        ("Unnatural", "Chameleon") => stroke.texture = grain(TextureKind::Mesh, 0.7),
        ("Unnatural", "Fluid Splatter") => {
            stroke.tip = Some(scattered(Tip::Splatter, 0.25, 0.2, 0.2));
            stroke.soft = 0.2;
        }
        ("Unnatural", "Outline") => stroke.tip = Some(tip(Tip::Rings, 0.06)),
        ("Unnatural", "Paint Splatter") => {
            stroke.tip = Some(scattered(Tip::Splatter, 0.2, 0.5, 0.6));
        }
        ("Unnatural", "Toothpaste") => stroke.soft = 0.35,
        ("Unnatural", _) => stroke.tip = Some(scattered(Tip::Yarn, 0.15, 0.2, 0.5)),
        _ => {
            let shape = match name {
                "Arrows" => Tip::Arrows,
                "Bubbles" => Tip::Bubbles,
                "Hearts" => Tip::Hearts,
                "Leaves" => Tip::Leaves,
                _ => Tip::Stars,
            };
            stroke.tip = Some(Brush {
                follow: matches!(shape, Tip::Arrows | Tip::Leaves),
                spin: matches!(shape, Tip::Stars),
                jitter: 0.35,
                scatter: if shape == Tip::Arrows { 0.0 } else { 0.25 },
                ..tip(shape, 1.1)
            });
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Paint;

    fn line() -> BezPath {
        let mut p = BezPath::new();
        p.move_to((0.0, 0.0));
        p.line_to((100.0, 0.0));
        p
    }

    #[test]
    fn stamps_are_evenly_spaced_and_repeatable() {
        let brush = Brush {
            spacing: 0.5,
            ..Brush::default()
        };
        let stamps = brush.stamps(&line(), 20.0);
        assert_eq!(stamps.len(), 11);
        assert_eq!(stamps[3].at, Point::new(30.0, 0.0));
        let scattered = Brush {
            scatter: 1.0,
            ..brush
        };
        assert_eq!(
            scattered.outline(&line(), 20.0),
            scattered.outline(&line(), 20.0)
        );
    }

    #[test]
    fn every_preset_draws_something() {
        for (category, names) in PRESETS {
            for name in *names {
                let mut stroke = Stroke::new(Paint::solid(Color::BLACK), 12.0);
                assert!(apply_preset(&mut stroke, category, name));
                if let Some(tip) = stroke.tip {
                    let outline = tip.outline(&line(), stroke.width);
                    assert!(outline.elements().len() > 10, "{category} {name}");
                }
            }
        }
        let mut stroke = Stroke::new(Paint::solid(Color::BLACK), 2.0);
        assert!(!apply_preset(&mut stroke, "Basic", "Nothing"));
        let huge = Brush {
            spacing: 0.0,
            scatter: f64::NAN,
            ..Brush::default()
        };
        assert!(huge.stamps(&line(), f64::INFINITY).is_empty());
    }
}
