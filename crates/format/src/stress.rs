//! Feeds drawings with absurd values through opening, drawing, export, editing and saving.
//! Nothing a file can say may crash the app.

use super::*;
use flare_edit::{Command, Session};
use flare_model::{
    Color, Effect, Mask, Node, NodeId, Raster, RunStyle, TextAlign, TextSpec, sample,
};
use flare_render::{Renderer, Screen, View};
use serde_json::{Value, json};
use std::io::{Read as _, Write as _};

/// A small repeatable random source.
struct Dice(u64);

impl Dice {
    fn next(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit.max(1) as u64) as usize
    }
}

/// A drawing using most of what a file can hold.
fn rich() -> Document {
    let mut d = sample::scene(120.0, 90.0, 8);
    let layer = d.layers[0].id;
    let ids: Vec<NodeId> = d.layers[0].children().iter().map(|n| n.id).collect();
    d.update(ids[0], |n| {
        n.effects = vec![
            Effect::Shadow {
                dx: 2.0,
                dy: 2.0,
                blur: 2.0,
                color: Color([0, 0, 0, 90]),
                spread: 0.0,
            },
            Effect::InnerShadow {
                dx: 1.0,
                dy: 1.0,
                blur: 2.0,
                color: Color([0, 0, 0, 90]),
            },
            Effect::Bevel {
                width: 4.0,
                strength: 0.5,
                angle: 135.0,
            },
        ];
    });
    d.update(ids[1], |n| {
        let mut mask = Mask::new(n.own_box().unwrap(), 1.0).unwrap();
        mask.pixels
            .update(0, 0, 9, 9, |_, _, p| p.copy_from_slice(&[0, 0, 0, 255]));
        n.mask = Some(mask);
    });
    let mut pixels = Raster::new(20, 20);
    pixels.update(2, 2, 9, 9, |_, _, p| p.copy_from_slice(&[9, 9, 9, 255]));
    let text = TextSpec {
        text: "ab שלום".into(),
        font: "Geneva".into(),
        weight: 400,
        italic: false,
        size: 14.0,
        line_height: 1.2,
        spacing: 1.0,
        align: TextAlign::Center,
        underline: false,
        width: Some(60.0),
        along: None,
        runs: Vec::new(),
        measured: (60.0, 17.0),
        options: Default::default(),
    };
    let mut styled = text.clone();
    styled.restyle(
        1,
        4,
        &RunStyle {
            size: Some(22.0),
            color: Some(Color([200, 0, 0, 255])),
            ..RunStyle::default()
        },
    );
    let asset = decode(
        png(&Pixels {
            width: 3,
            height: 3,
            rgba: vec![128; 36],
        })
        .unwrap(),
    )
    .unwrap();
    let image = d.add_image(asset);
    for content in [
        Content::Bitmap {
            width: 20,
            height: 20,
            pixels,
        },
        Content::Text {
            text: styled,
            style: Default::default(),
        },
        Content::Image {
            image: ImageSpec {
                image,
                width: 30.0,
                height: 20.0,
                crop: Rect::new(0.0, 0.0, 3.0, 3.0),
                nine: Some([1.0; 4]),
            },
        },
    ] {
        let node = d.new_node("extra", content);
        d.insert(Some(layer), None, Arc::new(node));
    }
    d
}

/// Changes one value somewhere inside the document.
fn damage(value: &mut Value, dice: &mut Dice) {
    let numbers = [
        json!(0),
        json!(-1),
        json!(1),
        json!(1e-300),
        json!(1e300),
        json!(-1e300),
        json!(100_000),
        json!(4_294_967_295u32),
    ];
    match value {
        Value::Object(map) if !map.is_empty() => {
            let key = map.keys().nth(dice.next(map.len())).cloned().unwrap();
            if dice.next(30) == 0 {
                map.remove(&key);
            } else {
                damage(map.get_mut(&key).unwrap(), dice);
            }
        }
        Value::Array(list) if !list.is_empty() => {
            let at = dice.next(list.len());
            match dice.next(20) {
                0 => {
                    list.remove(at);
                }
                1 => list.push(list[at].clone()),
                _ => damage(&mut list[at], dice),
            }
        }
        Value::Number(_) => *value = numbers[dice.next(numbers.len())].clone(),
        Value::String(text) => match dice.next(4) {
            0 => text.clear(),
            1 => text.push_str(&"é\n".repeat(50)),
            _ => *value = numbers[dice.next(numbers.len())].clone(),
        },
        Value::Bool(flag) => *flag = !*flag,
        other => *other = numbers[dice.next(numbers.len())].clone(),
    }
}

/// The saved file with its document replaced.
fn with_document(file: &[u8], document: &[u8], preview: &Pixels) -> Vec<u8> {
    let data = chunks(file).find(|c| c.0 == CHUNK).unwrap().1;
    let mut from = zip::ZipArchive::new(Cursor::new(data)).unwrap();
    let mut to = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    for i in 0..from.len() {
        let mut entry = from.by_index(i).unwrap();
        let name = entry.name().map(|n| n.into_owned()).unwrap();
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).unwrap();
        to.start_file(&name, options).unwrap();
        let bytes: &[u8] = if name == "document.json" {
            document
        } else {
            &bytes
        };
        to.write_all(bytes).unwrap();
    }
    png_with(preview, Some(&to.finish().unwrap().into_inner())).unwrap()
}

fn every(node: &Node, each: &mut impl FnMut(&Node)) {
    each(node);
    node.children().iter().for_each(|c| every(c, each));
}

/// What a person might do with an opened file.
fn use_it(document: Document, renderer: &mut Renderer, dice: &mut Dice) {
    let mut text = flare_text::TextEngine::new();
    if let Ok(font) = std::fs::read("/System/Library/Fonts/Geneva.ttf") {
        text.add_font(font);
    }
    let preview = Pixels {
        width: 1,
        height: 1,
        rgba: vec![0; 4],
    };
    let view = View {
        scale: 0.7,
        tx: 3.0,
        ty: 2.0,
    };
    renderer.render(
        Some(&document),
        &mut text,
        view,
        100,
        80,
        &Screen::default(),
    );
    let _ = svg(&document, &mut text);
    for layer in &document.layers {
        every(layer, &mut |n| {
            let _ = css(n);
        });
    }
    let _ = save(&document, &preview);
    let mut session = Session::new(document);
    let commands = [
        r#"{"cmd":"selectAll"}"#,
        r#"{"cmd":"nudge","dx":3,"dy":-2}"#,
        r#"{"cmd":"rotate","degrees":33}"#,
        r#"{"cmd":"flip","vertical":true}"#,
        r#"{"cmd":"skew","x":12,"y":0}"#,
        r#"{"cmd":"group"}"#,
        r#"{"cmd":"duplicate"}"#,
        r#"{"cmd":"ungroup"}"#,
        r#"{"cmd":"combine","op":"union"}"#,
        r#"{"cmd":"outlineStroke"}"#,
        r#"{"cmd":"join"}"#,
        r#"{"cmd":"makeMask"}"#,
        r#"{"cmd":"addMask"}"#,
        r#"{"cmd":"align","to":"left"}"#,
        r#"{"cmd":"trimCanvas"}"#,
        r#"{"cmd":"undo"}"#,
        r#"{"cmd":"redo"}"#,
    ];
    for _ in 0..8 {
        let text = commands[dice.next(commands.len())];
        if let Ok(command) = serde_json::from_str::<Command>(text) {
            session.run(command);
        }
    }
    let _ = session.state();
    let _ = session.marks(1.0);
    renderer.render(
        Some(session.document()),
        &mut text,
        view,
        100,
        80,
        &Screen::default(),
    );
}

#[test]
fn absurd_values_in_a_file_crash_nothing() {
    let preview = Pixels {
        width: 1,
        height: 1,
        rgba: vec![0; 4],
    };
    let original = rich();
    let file = save(&original, &preview).unwrap();
    let base: Value = serde_json::to_value(&original).unwrap();
    let rounds: u64 = std::env::var("FLARE_STRESS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(150);
    let mut failures = std::collections::BTreeMap::new();
    let mut opened = 0;
    for seed in 1..=rounds {
        let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let mut document = base.clone();
        for _ in 0..1 + dice.next(3) {
            damage(&mut document, &mut dice);
        }
        let bytes = with_document(&file, document.to_string().as_bytes(), &preview);
        let outcome = std::panic::catch_unwind(move || {
            let Ok(found) = open(bytes, "x.fl.png") else {
                return false;
            };
            use_it(found.document, &mut Renderer::new(), &mut dice);
            true
        });
        match outcome {
            Ok(used) => opened += u64::from(used),
            Err(why) => {
                let why = why
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| why.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_default();
                failures.entry(why).or_insert(seed);
            }
        }
    }
    assert!(failures.is_empty(), "panics (first seed): {failures:#?}");
    assert!(opened > rounds / 4, "only {opened} of {rounds} opened");
}
