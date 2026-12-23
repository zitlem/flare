//! Changing the colors of a finished drawing. Shades of one color are handled together: each
//! keeps its distance from the parent color, so folds and highlights survive a change.

use crate::Color;

/// Hue in degrees, saturation and lightness from 0 to 1.
#[derive(Clone, Copy, Debug)]
pub struct Hsl {
    /// Hue.
    pub h: f64,
    /// Saturation.
    pub s: f64,
    /// Lightness.
    pub l: f64,
}

/// A color as hue, saturation and lightness.
pub fn hsl(color: Color) -> Hsl {
    let [r, g, b] = [0, 1, 2].map(|i| f64::from(color.0[i]) / 255.0);
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    let l = (high + low) / 2.0;
    let span = high - low;
    if span < 1e-9 {
        return Hsl { h: 0.0, s: 0.0, l };
    }
    let s = span / (1.0 - (2.0 * l - 1.0).abs()).max(1e-9);
    let h = if high == r {
        ((g - b) / span).rem_euclid(6.0)
    } else if high == g {
        (b - r) / span + 2.0
    } else {
        (r - g) / span + 4.0
    };
    Hsl {
        h: h * 60.0,
        s: s.min(1.0),
        l,
    }
}

fn rgb(c: Hsl, alpha: u8) -> Color {
    let chroma = (1.0 - (2.0 * c.l - 1.0).abs()) * c.s;
    let h = c.h.rem_euclid(360.0) / 60.0;
    let x = chroma * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = c.l - chroma / 2.0;
    let byte = |v: f64| ((v + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color([byte(r), byte(g), byte(b), alpha])
}

/// Whites, greys and blacks, which have no hue to speak of.
fn neutral(c: Hsl) -> bool {
    c.s < 0.14 || c.l > 0.95 || c.l < 0.08
}

/// Light, warm colors that faces and hands are drawn in. Hair and wood share their hue, and
/// recoloring those must leave skin alone.
fn skin(c: Hsl) -> bool {
    (10.0..=40.0).contains(&c.h) && c.l > 0.55 && c.l < 0.93 && c.s > 0.3
}

/// Whether two colors are shades of one another.
pub fn same_family(a: Color, b: Color) -> bool {
    let (a, b) = (hsl(a), hsl(b));
    match (neutral(a), neutral(b)) {
        (true, true) => (a.l - b.l).abs() < 0.22,
        (false, false) => {
            let turn = (a.h - b.h).abs();
            // Folds and highlights run from very dark to nearly white.
            let apart = (a.l - b.l).abs();
            let same_side = skin(a) == skin(b) || apart <= 0.22;
            turn.min(360.0 - turn) <= 22.0 && apart <= 0.62 && same_side
        }
        _ => false,
    }
}

/// The most colors a drawing is said to have.
pub const MOST_FAMILIES: usize = 16;

/// The parent colors of a drawing, the most used first, from its colors and how much of the
/// drawing each covers.
pub fn families(colors: &[(Color, f64)]) -> Vec<Color> {
    let mut sorted: Vec<(Color, f64)> = colors.to_vec();
    sorted.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.0.cmp(&b.0.0)));
    let mut parents: Vec<(Color, f64)> = Vec::new();
    for (color, weight) in sorted {
        match parents.iter_mut().find(|p| same_family(p.0, color)) {
            Some(parent) => parent.1 += weight,
            None => parents.push((color, weight)),
        }
    }
    parents.sort_by(|a, b| b.1.total_cmp(&a.1));
    parents
        .into_iter()
        .take(MOST_FAMILIES)
        .map(|p| p.0)
        .collect()
}

/// `color`, a shade of `parent`, as the same shade of `to`.
pub fn shade(color: Color, parent: Color, to: Color) -> Color {
    let (c, p, t) = (hsl(color), hsl(parent), hsl(to));
    // A shade as far from black or white, in proportion, as it was.
    let l = if c.l <= p.l {
        t.l * c.l / p.l.max(1e-9)
    } else {
        t.l + (1.0 - t.l) * (c.l - p.l) / (1.0 - p.l).max(1e-9)
    };
    let (h, s) = if neutral(p) {
        (t.h, t.s)
    } else {
        (t.h + c.h - p.h, (t.s * c.s / p.s).min(1.0))
    };
    rgb(Hsl { h, s, l }, color.0[3])
}

#[cfg(test)]
mod tests {
    use super::*;

    const PINK: Color = Color([255, 111, 168, 255]);
    const DARK_PINK: Color = Color([200, 60, 120, 255]);
    const BLUE: Color = Color([60, 130, 230, 255]);
    const BROWN: Color = Color([122, 74, 43, 255]);
    const SKIN: Color = Color([255, 217, 189, 255]);
    const LIGHT_PINK: Color = Color([255, 228, 241, 255]);

    #[test]
    fn shades_group_and_different_things_do_not() {
        let found = families(&[
            (PINK, 10.0),
            (DARK_PINK, 3.0),
            (LIGHT_PINK, 2.0),
            (BROWN, 5.0),
            (SKIN, 4.0),
        ]);
        assert_eq!(found, vec![PINK, BROWN, SKIN]);
    }

    #[test]
    fn a_shade_stays_as_far_from_its_parent() {
        assert_eq!(shade(PINK, PINK, BLUE), BLUE);
        let dark = shade(DARK_PINK, PINK, BLUE);
        assert!(hsl(dark).l < hsl(BLUE).l);
        assert!((hsl(dark).h - hsl(BLUE).h).abs() < 25.0);
        // Alpha is kept, and white and black survive as targets.
        let faint = Color([255, 111, 168, 90]);
        assert_eq!(shade(faint, PINK, BLUE).0[3], 90);
        assert_eq!(shade(PINK, PINK, Color::WHITE), Color::WHITE);
        assert_eq!(shade(PINK, PINK, Color::BLACK), Color::BLACK);
    }
}
