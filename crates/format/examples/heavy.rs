//! Writes the heavy test drawings that `ui/scripts/bench.mjs` times. They are the same on
//! every run.
//!
//!     cargo run --release -p flare-format --example heavy -- target/bench

use flare_format::{Pixels, save};
use flare_model::kurbo::{Affine, Point};
use flare_model::{
    Color, Content, Document, Effect, Geometry, Node, Paint, Raster, Stroke, Style, TextAlign,
    TextSpec, sample,
};
use std::error::Error;
use std::sync::Arc;

const W: f64 = 2400.0;
const H: f64 = 1600.0;

/// Where the timing script presses to drag something: a plain square on top of each drawing.
const HANDLE: (f64, f64, f64) = (100.0, 100.0, 300.0);

fn add(document: &mut Document, name: &str, content: Content, at: (f64, f64)) -> Node {
    let mut node = document.new_node(name, content);
    node.transform = Affine::translate(at);
    node
}

fn put(document: &mut Document, node: Node) {
    let layer = document.layers[0].id;
    document.insert(Some(layer), None, Arc::new(node));
}

fn square(document: &mut Document) {
    let (x, y, side) = HANDLE;
    let content = Content::shape(
        Geometry::Rect {
            width: side,
            height: side,
            radius: 0.0,
        },
        Style {
            fill: Some(Paint::solid(Color([230, 120, 40, 255]))),
            stroke: None,
        },
    );
    let node = add(document, "Handle", content, (x, y));
    put(document, node);
}

fn words(document: &mut Document, i: usize, at: (f64, f64)) -> Node {
    let text = TextSpec {
        text: format!("Label {i}: the quick brown fox"),
        font: "Helvetica".into(),
        weight: 400,
        italic: false,
        size: 18.0,
        line_height: 1.2,
        spacing: 0.0,
        align: TextAlign::Left,
        underline: false,
        width: None,
        along: None,
        runs: Vec::new(),
        measured: (220.0, 22.0),
        options: Default::default(),
    };
    let style = Style {
        fill: Some(Paint::solid(Color::BLACK)),
        stroke: None,
    };
    add(document, "Text", Content::Text { text, style }, at)
}

/// Thousands of shapes, and some text.
fn shapes() -> Document {
    let mut document = sample::scene(W, H, 5000);
    for i in 0..200 {
        let at = (
            40.0 + (i % 10) as f64 * 235.0,
            40.0 + (i / 10) as f64 * 78.0,
        );
        let node = words(&mut document, i, at);
        put(&mut document, node);
    }
    square(&mut document);
    document
}

fn grid(i: usize, columns: usize, step: (f64, f64)) -> (f64, f64) {
    (
        60.0 + (i % columns) as f64 * step.0,
        60.0 + (i / columns) as f64 * step.1,
    )
}

fn disc(document: &mut Document, i: usize, at: (f64, f64), effects: Vec<Effect>) {
    let content = Content::shape(
        Geometry::Ellipse {
            width: 90.0,
            height: 90.0,
        },
        Style {
            fill: Some(Paint::solid(Color([
                (i * 37 % 200) as u8 + 30,
                (i * 61 % 200) as u8 + 30,
                (i * 17 % 200) as u8 + 30,
                255,
            ]))),
            stroke: i
                .is_multiple_of(2)
                .then(|| Stroke::new(Paint::solid(Color::BLACK), 3.0)),
        },
    );
    let mut node = add(document, "Disc", content, at);
    node.effects = effects;
    put(document, node);
}

/// Many shadows and blurs, and the effects worked out on pixels.
fn effects() -> Document {
    let mut document = Document::new(W, H);
    let shade = Color([0, 0, 0, 140]);
    for i in 0..300 {
        let effect = match i % 5 {
            0 | 1 => Effect::Shadow {
                dx: 6.0,
                dy: 8.0,
                blur: 6.0,
                color: shade,
                spread: 0.0,
            },
            2 => Effect::Glow {
                blur: 8.0,
                color: Color([30, 120, 255, 200]),
                spread: 0.0,
            },
            3 => Effect::Blur { radius: 4.0 },
            _ => Effect::InnerShadow {
                dx: 4.0,
                dy: 4.0,
                blur: 5.0,
                color: shade,
            },
        };
        disc(&mut document, i, grid(i, 25, (92.0, 100.0)), vec![effect]);
    }
    for i in 0..60 {
        let effect = match i % 4 {
            0 => Effect::Shadow {
                dx: 5.0,
                dy: 5.0,
                blur: 5.0,
                color: shade,
                spread: 4.0,
            },
            1 => Effect::MotionBlur {
                distance: 20.0,
                angle: 30.0,
            },
            2 => Effect::Sharpen {
                amount: 1.0,
                radius: 3.0,
                threshold: 0.0,
            },
            _ => Effect::Outline {
                width: 5.0,
                position: flare_model::StrokeAlign::Outside,
                color: Color([200, 0, 80, 255]),
            },
        };
        let (x, y) = grid(i, 20, (115.0, 110.0));
        disc(&mut document, i, (x, y + 1220.0), vec![effect]);
    }
    square(&mut document);
    document
}

/// A repeatable picture with both flat parts and noise.
fn picture(width: u32, height: u32, seed: u64) -> Vec<u8> {
    let mut state = seed | 1;
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let noise = (state >> 58) as u8;
            let band = if (x / 200 + y / 200).is_multiple_of(2) {
                60
            } else {
                0
            };
            rgba.extend([
                (x * 255 / width) as u8,
                (y * 255 / height) as u8,
                120 + band + noise,
                255,
            ]);
        }
    }
    rgba
}

/// Large bitmaps and large placed pictures.
fn bitmaps() -> Result<Document, Box<dyn Error>> {
    let mut document = Document::new(4000.0, 3000.0);
    for i in 0..4u32 {
        let (width, height) = (2000, 1500);
        let pixels = Raster::from_rgba(width, height, &picture(width, height, u64::from(i) + 7));
        let content = Content::Bitmap {
            width,
            height,
            pixels,
        };
        let at = (f64::from(i % 2) * 2000.0, f64::from(i / 2) * 1500.0);
        let node = add(&mut document, "Bitmap", content, at);
        put(&mut document, node);
    }
    for i in 0..3u32 {
        let (width, height) = (1600, 1200);
        let png = flare_format::png(&Pixels {
            width,
            height,
            rgba: picture(width, height, u64::from(i) + 99),
        })?;
        let image = document.add_image(flare_format::decode(png)?);
        let spec = flare_model::ImageSpec {
            image,
            width: 800.0,
            height: 600.0,
            crop: flare_model::kurbo::Rect::new(0.0, 0.0, width.into(), height.into()),
            nine: None,
        };
        let at = (600.0 + f64::from(i) * 500.0, 700.0 + f64::from(i) * 300.0);
        let node = add(&mut document, "Picture", Content::Image { image: spec }, at);
        put(&mut document, node);
    }
    square(&mut document);
    Ok(document)
}

/// Fills the current layer with shapes of its own.
fn fill_page(document: &mut Document, count: usize, shift: f64) {
    let source = sample::scene(W, H, count);
    for node in source.layers[0].children() {
        let mut copy = document.duplicate(node);
        let c = copy.transform.translation();
        copy.transform = Affine::translate(Point::new(c.x + shift, c.y).to_vec2());
        put(document, copy);
    }
}

/// Several pages, each with several states.
fn pages() -> Document {
    let mut document = Document::new(W, H);
    for page in 0..6 {
        if page > 0 {
            document.add_page();
        }
        for state in 0..4 {
            if state > 0 {
                document.add_state();
            }
            // A new state may start with the one before it.
            let layer = document.layers[0].id;
            if let Some(children) = document.children_mut(Some(layer)) {
                children.clear();
            }
            fill_page(&mut document, 600, f64::from(state) * 15.0);
            square(&mut document);
        }
        document.go_to_state(0);
    }
    document.go_to_page(0);
    document
}

fn main() -> Result<(), Box<dyn Error>> {
    let folder = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "target/bench".into());
    std::fs::create_dir_all(&folder)?;
    let drawings = [
        ("shapes", shapes()),
        ("effects", effects()),
        ("bitmaps", bitmaps()?),
        ("pages", pages()),
    ];
    for (name, document) in drawings {
        // The timings replace the preview when they save, so a blank one will do.
        let preview = Pixels {
            width: 1,
            height: 1,
            rgba: vec![0; 4],
        };
        let bytes = save(&document, &preview)?;
        println!("{name}.fl.png: {} bytes", bytes.len());
        std::fs::write(format!("{folder}/{name}.fl.png"), bytes)?;
    }
    Ok(())
}
