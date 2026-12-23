//! Against drawings made in Fireworks CS6, one change in each.

#![allow(clippy::panic)]

use super::*;
use crate::{Kind, open};

fn drawing(name: &str) -> (Document, Vec<String>) {
    let path = format!(
        "{}/tests/fireworks/{name}.fw.png",
        env!("CARGO_MANIFEST_DIR")
    );
    let bytes = std::fs::read(path).unwrap();
    let opened = open(bytes, &format!("{name}.fw.png")).unwrap();
    assert_eq!(opened.kind, Kind::Fireworks);
    (opened.document, opened.warnings)
}

/// Every object of the current page's layers, back to front.
fn objects(document: &Document) -> Vec<&Node> {
    document
        .layers
        .iter()
        .flat_map(|l| l.children())
        .map(|n| &**n)
        .collect()
}

fn summary(name: &str) -> String {
    let (document, warnings) = drawing(name);
    let mut out = format!(
        "== {name}: {}x{}, {} page(s), {} state(s)\n",
        document.width,
        document.height,
        document.page_count(),
        document.state_count()
    );
    for layer in &document.layers {
        out += &format!(" layer {:?} visible={}\n", layer.name, layer.visible);
        for node in layer.children() {
            let area = node.bounds(Affine::IDENTITY).unwrap_or_default();
            out += &format!(
                "  {:?} {:.0},{:.0} {:.0}x{:.0}",
                node.name,
                area.x0,
                area.y0,
                area.width(),
                area.height()
            );
            if node.opacity < 1.0 {
                out += &format!(" opacity={:.2}", node.opacity);
            }
            if node.blend != Blend::Normal {
                out += &format!(" {:?}", node.blend);
            }
            if let Some(style) = node.style() {
                match &style.fill {
                    Some(Paint::Solid { color }) => out += &format!(" fill={:02x?}", color.0),
                    Some(Paint::Linear { stops, .. }) => out += &format!(" linear×{}", stops.len()),
                    Some(Paint::Radial { stops, .. }) => out += &format!(" radial×{}", stops.len()),
                    _ => {}
                }
                if let Some(s) = &style.stroke {
                    out += &format!(" line={}", s.width);
                    if let Some(d) = s.dash {
                        out += &format!(" dash={d:?}");
                    }
                }
            }
            for effect in &node.effects {
                out += match effect {
                    Effect::Shadow { .. } => " shadow",
                    Effect::Glow { .. } => " glow",
                    _ => " effect",
                };
            }
            if !node.children().is_empty() {
                out += &format!(" children={}", node.children().len());
            }
            out.push('\n');
        }
    }
    for w in warnings {
        out += &format!(" warning: {w}\n");
    }
    out
}

#[test]
fn a_rectangle_stays_a_rectangle() {
    let (document, warnings) = drawing("02-rect");
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!((document.width, document.height), (200.0, 150.0));
    let all = objects(&document);
    let Content::Shape { geometry, style } = &all[0].content else {
        panic!("not a shape");
    };
    assert!(matches!(
        geometry,
        Geometry::Rect { width, height, radius }
            if (*width, *height, *radius) == (100.0, 60.0, 0.0)
    ));
    assert_eq!(all[0].transform, Affine::translate((20.0, 30.0)));
    assert_eq!(style.fill, Some(Paint::solid(Color([0xcc, 0, 0, 255]))));
}

#[test]
fn rounding_and_turning_stay_editable() {
    let (document, _) = drawing("24-rotated-rounded");
    let all = objects(&document);
    assert!(matches!(
        all[0].content,
        Content::Shape { geometry: Geometry::Rect { radius, .. }, .. } if (radius - 12.0).abs() < 0.01
    ));
    assert!(all[0].transform.as_coeffs()[1] > 0.4);
}

#[test]
fn text_keeps_its_characters_and_styles() {
    let (document, _) = drawing("17-text-runs");
    let all = objects(&document);
    let Content::Text { text, .. } = &all[0].content else {
        panic!("not text");
    };
    assert_eq!(text.text, "Big bold\nsecond line");
    assert_eq!((text.font.as_str(), text.size), ("Myriad Pro", 24.0));
    assert_eq!(text.runs.len(), 2);
    assert_eq!(text.runs[0].style.weight, Some(700));
    assert_eq!(text.runs[1].style.italic, Some(true));
}

#[test]
fn objects_stack_in_the_same_order() {
    let (document, _) = drawing("35-three");
    let names: Vec<&str> = objects(&document).iter().map(|n| n.name.as_str()).collect();
    assert_eq!(names, ["first", "second", "third"]);
}

#[test]
fn pages_and_states_come_over() {
    let (mut pages, _) = drawing("13-pages");
    assert_eq!(pages.page_count(), 2);
    assert_eq!(objects(&pages).len(), 1);
    assert!(pages.go_to_page(1));
    assert_eq!(objects(&pages).len(), 1);
    let (mut states, _) = drawing("39-states");
    assert_eq!(states.state_count(), 2);
    let first = objects(&states)[0].bounds(Affine::IDENTITY).unwrap();
    assert!(states.go_to_state(1));
    assert_ne!(objects(&states)[0].bounds(Affine::IDENTITY).unwrap(), first);
}

#[test]
fn bitmap_tiles_are_put_back_together() {
    let (document, _) = drawing("41-bitmap-tiles");
    let all = objects(&document);
    let Content::Bitmap {
        width,
        height,
        pixels,
    } = &all[0].content
    else {
        panic!("not a bitmap: {}", summary("41-bitmap-tiles"));
    };
    assert_eq!((*width, *height), (180, 130));
    // Canvas position less the bitmap's corner at 10,10.
    assert_eq!(pixels.get(40, 30), [0xcc, 0, 0, 255]);
    assert_eq!(pixels.get(150, 30), [0, 0x33, 0xcc, 255]);
    assert_eq!(pixels.get(40, 125), [0, 0xaa, 0, 255]);
    assert_eq!(pixels.get(150, 100)[3], 0);
}

#[test]
fn every_drawing_imports() {
    let folder = format!("{}/tests/fireworks", env!("CARGO_MANIFEST_DIR"));
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .filter_map(|e| {
            let name = e.unwrap().file_name().into_string().unwrap();
            name.strip_suffix(".fw.png").map(str::to_owned)
        })
        .collect();
    names.sort();
    let all: String = names.iter().map(|n| summary(n)).collect();
    assert!(!all.contains("could not be read"), "{all}");
    println!("{all}");
}

/// Damaged files may be refused or come in oddly, but must not stop the program.
#[test]
fn survives_damaged_files() {
    let folder = format!("{}/tests/fireworks", env!("CARGO_MANIFEST_DIR"));
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n.max(1) as u64) as usize
    };
    for name in ["13-pages", "17-text-runs", "29-fade", "41-bitmap-tiles"] {
        let file = std::fs::read(format!("{folder}/{name}.fw.png")).unwrap();
        let chunks: Vec<([u8; 4], Vec<u8>)> =
            crate::chunks(&file).map(|(n, d)| (n, d.to_vec())).collect();
        for _ in 0..60 {
            let mut damaged = chunks.clone();
            let (kind, data) = loop {
                let at = random(damaged.len());
                if matches!(&damaged[at].0, b"mkTS" | b"mkBT") {
                    break (damaged[at].0, &mut damaged[at].1);
                }
            };
            if kind == *b"mkTS" {
                // Change the tree itself, then pack it again.
                let mut tree = Vec::new();
                flate2::read::ZlibDecoder::new(&data[..])
                    .read_to_end(&mut tree)
                    .unwrap();
                for _ in 0..1 + random(40) {
                    let at = random(tree.len());
                    tree[at] = b"0123456789abcdef-{}"[random(19)];
                }
                let mut packed =
                    flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
                std::io::Write::write_all(&mut packed, &tree).unwrap();
                *data = packed.finish().unwrap();
            } else {
                data.truncate(random(data.len()));
            }
            import(damaged.iter().map(|(n, d)| (*n, d.as_slice())));
        }
    }
}

#[test]
fn lines_keep_their_side_of_the_shape() {
    for (name, expected) in [
        ("31-stroke-inside", StrokeAlign::Inside),
        ("32-stroke-outside", StrokeAlign::Outside),
    ] {
        let (document, warnings) = drawing(name);
        let found: Vec<StrokeAlign> = objects(&document)
            .iter()
            .filter_map(|n| Some(n.style()?.stroke.as_ref()?.align))
            .collect();
        assert_eq!(found, [expected], "{name}");
        assert!(warnings.is_empty(), "{name}: {warnings:?}");
    }
}

#[test]
fn an_inner_shadow_comes_over() {
    let (document, warnings) = drawing("37-inner-shadow");
    let effects: Vec<&Effect> = objects(&document).iter().flat_map(|n| &n.effects).collect();
    assert!(
        matches!(effects[..], [Effect::InnerShadow { dx, dy, .. }] if *dx > 0.0 && *dy > 0.0),
        "{effects:?}"
    );
    // The sample's line has a soft brush, which is warned about; the effect is not.
    assert!(!warnings.join(" ").contains("effect"), "{warnings:?}");
}

#[test]
fn symbols_stay_symbols() {
    let (mut document, warnings) = drawing("50-symbol");
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(document.symbols(), [(1, "Badge".to_owned())]);
    let corners: Vec<(f64, f64)> = objects(&document)
        .iter()
        .filter(|n| matches!(n.content, Content::Instance { symbol: 1, .. }))
        .filter_map(|n| n.bounds(Affine::IDENTITY))
        .map(|b| (b.x0.round(), b.y0.round()))
        .collect();
    assert_eq!(corners, [(20.0, 20.0), (110.0, 70.0)]);
    // The symbol itself is there to edit.
    assert!(document.go_to_page(1));
    assert_eq!((document.width, document.height), (50.0, 40.0));
}

#[test]
fn a_scaled_instance_keeps_its_size() {
    let (document, _) = drawing("51-symbol-scaled");
    let bounds = objects(&document)[0].bounds(Affine::IDENTITY).unwrap();
    assert_eq!(
        (bounds.width().round(), bounds.height().round()),
        (105.0, 90.0)
    );
}

#[test]
fn hotspots_and_slices_become_slices() {
    for (name, expected) in [("52-hotspots", "Hotspot 1"), ("53-slices", "Slice 1")] {
        let (document, warnings) = drawing(name);
        let found: Vec<(&str, Rect)> = document
            .slices
            .iter()
            .map(|s| (s.name.as_str(), s.area))
            .collect();
        assert_eq!(
            found,
            [(expected, Rect::new(20.0, 20.0, 90.0, 60.0))],
            "{name}"
        );
        assert!(warnings.join(" ").contains("links"), "{name}: {warnings:?}");
    }
}

#[test]
fn both_kinds_of_mask_come_over() {
    let (vector, _) = drawing("54-vector-mask");
    assert!(objects(&vector)[0].clip);
    let (image, _) = drawing("55-bitmap-mask");
    let group = objects(&image)[0];
    assert!(group.mask.is_some() && group.children().len() == 1);
}

#[test]
fn the_named_face_decides_the_weight() {
    for (name, weight) in [
        ("PlaypenSans-Light", Some(300)),
        ("PlaypenSans-ExtraBold", Some(800)),
        ("PlaypenSans-SemiBold", Some(600)),
        ("CaskaydiaCoveNerdFontComplete-Regular", None),
        ("Arial-BoldItalicMT", Some(700)),
        ("Arial-ItalicMT", None),
        ("ArialMT", None),
    ] {
        assert_eq!(super::face_weight(name), weight, "{name}");
    }
}

#[test]
fn soft_brush_edges_are_carried_over() {
    let (document, warnings) = drawing("33-soft-stroke");
    let soft: Vec<f64> = objects(&document)
        .iter()
        .filter_map(|n| n.style()?.stroke.as_ref().map(|s| s.soft))
        .collect();
    assert!(soft.iter().any(|&s| s > 0.0), "{soft:?}");
    assert!(!warnings.iter().any(|w| w.contains("soft brush")));
}

#[test]
fn the_fireworks_only_blend_modes_come_over() {
    let (document, _) = drawing("20-blends");
    let modes: Vec<Blend> = objects(&document).iter().map(|n| n.blend).collect();
    for mode in [
        Blend::Invert,
        Blend::Erase,
        Blend::Average,
        Blend::Negation,
        Blend::Additive,
        Blend::Subtractive,
    ] {
        assert!(modes.contains(&mode), "{mode:?} in {modes:?}");
    }
}

#[test]
fn every_native_filter_is_read_by_name() {
    let settings = [tree::Field {
        tag: *b"DCE",
        value: tree::Value::List(Vec::new()),
    }];
    let values = HashMap::from([("Color", "#ff0000")]);
    for name in [
        "Brightness/Contrast...",
        "Invert",
        "Hue/Saturation...",
        "Auto Levels",
        "Levels...",
        "Curves...",
        "Color Fill",
        "Convert to Alpha",
        "Find Edges",
        "Blur",
        "Blur More",
        "Gaussian Blur...",
        "Radial Blur...",
        "Motion Blur...",
        "Zoom Blur...",
        "Sharpen",
        "Sharpen More",
        "Unsharp Mask...",
        "Add Noise...",
    ] {
        assert!(
            adjustment(name, &values, List(&settings)).is_some(),
            "{name}"
        );
    }
}
