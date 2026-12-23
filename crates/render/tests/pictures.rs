//! Draws reference scenes and compares them with stored pictures, so that a change in how
//! things look is noticed. After an intended change, run with `FLARE_PICTURES=update` and look
//! at the new pictures before committing them.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use flare_model::kurbo::{Affine, Point};
use flare_model::{
    Blend, Color, Content, Document, Effect, Geometry, GradientStop, Mask, Paint, Stroke, Style,
    sample,
};
use flare_render::{NoText, Renderer};
use std::path::PathBuf;
use std::sync::Arc;

/// Channel difference that rounding on another processor may cause.
const SLACK: u8 = 3;

fn add(d: &mut Document, geometry: Geometry, style: Style, x: f64, y: f64) -> u64 {
    let mut node = d.new_node("shape", Content::shape(geometry, style));
    node.transform = Affine::translate((x, y));
    let id = node.id;
    let layer = d.layers[0].id;
    d.insert(Some(layer), None, Arc::new(node));
    id
}

fn filled(paint: Paint) -> Style {
    Style {
        fill: Some(paint),
        stroke: None,
    }
}

fn square(side: f64) -> Geometry {
    Geometry::Rect {
        width: side,
        height: side,
        radius: 8.0,
    }
}

/// Gradients, strokes and every kind of effect.
fn appearance() -> Document {
    let mut d = Document::new(240.0, 160.0);
    let blue = Paint::solid(Color([50, 110, 220, 255]));
    let stops = vec![
        GradientStop {
            offset: 0.0,
            color: Color([255, 200, 0, 255]),
        },
        GradientStop {
            offset: 1.0,
            color: Color([200, 0, 90, 255]),
        },
    ];
    let (from, to) = (Point::new(0.0, 0.5), Point::new(1.0, 0.5));
    add(
        &mut d,
        square(60.0),
        filled(Paint::Linear {
            from,
            to,
            stops: stops.clone(),
        }),
        10.0,
        10.0,
    );
    let ring = Style {
        fill: Some(Paint::Radial {
            from: Point::new(0.5, 0.5),
            to: Point::new(1.0, 0.5),
            stops,
        }),
        stroke: Some(Stroke {
            dash: Some([9.0, 6.0]),
            ..Stroke::new(Paint::solid(Color::BLACK), 4.0)
        }),
    };
    let round = Geometry::Ellipse {
        width: 60.0,
        height: 60.0,
    };
    add(&mut d, round, ring, 90.0, 10.0);
    let effects = [
        Effect::Shadow {
            dx: 5.0,
            dy: 5.0,
            blur: 3.0,
            color: Color([0, 0, 0, 140]),
            spread: 0.0,
        },
        Effect::Glow {
            blur: 4.0,
            color: Color([0, 200, 120, 255]),
            spread: 0.0,
        },
        Effect::Blur { radius: 2.0 },
        Effect::Bevel {
            width: 10.0,
            strength: 0.7,
            angle: 135.0,
        },
        Effect::Adjust {
            brightness: 0.3,
            contrast: 0.0,
            saturation: -0.6,
        },
    ];
    for (i, effect) in effects.into_iter().enumerate() {
        let id = add(
            &mut d,
            square(34.0),
            filled(blue.clone()),
            10.0 + 45.0 * i as f64,
            90.0,
        );
        d.update(id, |n| n.effects = vec![effect]);
    }
    let star = Geometry::Star {
        width: 60.0,
        height: 60.0,
        points: 5,
        inner: 0.45,
    };
    let id = add(&mut d, star, filled(blue), 170.0, 10.0);
    d.update(id, |n| {
        n.blend = Blend::Multiply;
        n.opacity = 0.8;
        let mut mask = Mask::new(n.own_box().unwrap(), 0.0).unwrap();
        mask.pixels
            .update(0, 0, 60, 24, |_, _, p| p.copy_from_slice(&[0, 0, 0, 180]));
        n.mask = Some(mask);
    });
    d
}

fn stored(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/pictures")
        .join(format!("{name}.png"))
}

fn write(path: &PathBuf, width: u32, height: u32, rgba: &[u8]) {
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(file, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(rgba)
        .unwrap();
}

fn read(path: &PathBuf) -> (u32, u32, Vec<u8>) {
    let file = std::io::BufReader::new(std::fs::File::open(path).expect("missing picture"));
    let mut reader = png::Decoder::new(file).read_info().unwrap();
    let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgba).unwrap();
    (info.width, info.height, rgba)
}

fn check(name: &str, document: &Document) {
    let (width, height, rgba) = Renderer::new()
        .export(document, &mut NoText, 1.0, None)
        .expect("too large");
    let path = stored(name);
    if std::env::var("FLARE_PICTURES").is_ok_and(|v| v == "update") {
        write(&path, width, height, &rgba);
        return;
    }
    let (w, h, expected) = read(&path);
    assert_eq!((w, h), (width, height), "{name}: size");
    let wrong = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(expected.as_chunks::<4>().0)
        .filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > SLACK))
        .count();
    if wrong > 0 {
        let seen = std::env::temp_dir().join(format!("flare-{name}.png"));
        write(&seen, width, height, &rgba);
        panic!(
            "{name}: {wrong} pixels differ; drawn picture in {}",
            seen.display()
        );
    }
}

#[test]
fn appearance_looks_as_before() {
    check("appearance", &appearance());
}

#[test]
fn many_shapes_look_as_before() {
    check("shapes", &sample::scene(240.0, 160.0, 14));
}
