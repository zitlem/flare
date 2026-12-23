use super::*;
use flare_model::kurbo::{Affine, Point, Rect};
use flare_model::{
    Color, Content, Document, Geometry, GradientStop, ImageAsset, ImageSpec, Node, Paint, Stroke,
    Style,
};
use flare_render::{NoText, Renderer};
use std::sync::Arc;

fn drawing() -> Document {
    let mut d = Document::new(200.0, 100.0);
    d.ppi = 72.0;
    let layer = d.layers[0].id;
    d.update(layer, |n| n.name = "Shapes".into());
    let add = |d: &mut Document, geometry, style, x: f64, y: f64| {
        let mut node = d.new_node("Box", Content::shape(geometry, style));
        node.transform = Affine::translate((x, y));
        d.insert(Some(layer), None, Arc::new(node));
    };
    let rect = Geometry::Rect {
        width: 40.0,
        height: 20.0,
        radius: 0.0,
    };
    let style = Style {
        fill: Some(Paint::solid(Color([255, 0, 0, 255]))),
        stroke: Some(Stroke::new(Paint::solid(Color([0, 0, 255, 255])), 3.0)),
    };
    add(&mut d, rect.clone(), style, 10.0, 15.0);
    let stop = |offset, v| GradientStop {
        offset,
        color: Color([v, v, v, 255]),
    };
    let style = Style {
        fill: Some(Paint::Linear {
            from: Point::new(0.0, 0.5),
            to: Point::new(1.0, 0.5),
            stops: vec![stop(0.0, 0), stop(0.4, 200), stop(1.0, 255)],
        }),
        stroke: None,
    };
    add(&mut d, rect, style, 80.0, 50.0);
    let image = d.add_image(ImageAsset {
        bytes: Vec::new(),
        width: 4,
        height: 4,
        rgba: [0, 200, 0, 255].repeat(16),
    });
    let spec = ImageSpec {
        image,
        width: 20.0,
        height: 20.0,
        crop: Rect::new(0.0, 0.0, 4.0, 4.0),
        nine: None,
    };
    let mut picture = d.new_node("Picture", Content::Image { image: spec });
    picture.transform = Affine::translate((150.0, 60.0));
    d.insert(Some(layer), None, Arc::new(picture));
    d
}

fn pixels(d: &Document) -> Vec<u8> {
    let (_, _, rgba) = Renderer::new().export(d, &mut NoText, 1.0, None).unwrap();
    rgba
}

#[test]
fn what_is_written_reads_back_the_same_to_look_at() {
    let mut original = drawing();
    original.add_page();
    original.go_to_page(0);
    let bytes = write_pdf(&mut Renderer::new(), &mut NoText, &original).unwrap();
    let (back, warnings) = import_pdf(&bytes).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
        (back.width, back.height, back.page_count()),
        (200.0, 100.0, 2)
    );
    assert_eq!(back.layers.len(), 1);
    assert_eq!(back.layers[0].name, "Shapes");
    let objects: Vec<&Arc<Node>> = back.layers[0].children().iter().collect();
    assert!(!objects.is_empty());
    let (a, b) = (pixels(&original), pixels(&back));
    let different = a
        .chunks(4)
        .zip(b.chunks(4))
        .filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 24))
        .count();
    assert!(different < 120, "{different} pixels differ");
}

#[test]
fn text_stays_text() {
    let content = b"BT /F1 12 Tf 10 80 Td (Hello) Tj 0 -14 Td (World) Tj ET";
    let file = format!(
        "%PDF-1.4\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
         2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n\
         3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] /Contents 4 0 R \
         /Resources << /Font << /F1 5 0 R >> >> >> endobj\n\
         4 0 obj << /Length {} >>\nstream\n{}\nendstream endobj\n\
         5 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >> endobj\n",
        content.len(),
        String::from_utf8_lossy(content)
    );
    let (d, _) = import_pdf(file.as_bytes()).unwrap();
    let [node] = d.layers[0].children() else {
        unreachable!("one text")
    };
    let Content::Text { text, .. } = &node.content else {
        unreachable!("text")
    };
    assert_eq!(
        (text.text.as_str(), text.font.as_str()),
        ("Hello\nWorld", "Helvetica")
    );
    assert_eq!((text.size, text.weight), (12.0, 700));
    let at = node.transform * Point::ORIGIN;
    assert!(
        (at.x - 10.0).abs() < 0.01 && (at.y - (20.0 - 11.4)).abs() < 0.01,
        "{at:?}"
    );
}

#[test]
fn damaged_files_are_refused_or_survive() {
    let good = write_pdf(&mut Renderer::new(), &mut NoText, &drawing()).unwrap();
    for at in (0..good.len()).step_by(3) {
        for with in [0u8, b'(', b'<', b'[', b'9', b'-', b'/', 0xff] {
            let mut bad = good.clone();
            bad[at] = with;
            let _ = import_pdf(&bad);
        }
        let _ = import_pdf(&good[..at]);
    }
    let odd = b"%PDF-1.4\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
        2 0 obj << /Type /Pages /Kids [2 0 R 3 0 R] >> endobj\n\
        3 0 obj << /Type /Page /MediaBox [0 0 1e99 5] /Contents 4 0 R >> endobj\n\
        4 0 obj << >> stream\nq q q Q Q Q Q 1 0 0 1 1e99 0 cm 0 0 9 9 re W n f Q EMC ET Tj /X Do [[[[ BI\nendstream endobj";
    let _ = import_pdf(odd);
    let deep = format!("%PDF-1.4\n1 0 obj {} endobj", "[".repeat(100_000));
    assert!(import_pdf(deep.as_bytes()).is_err());
    let loops = b"%PDF\n1 0 obj 1 0 R endobj\n2 0 obj << /Type /Catalog /Pages 1 0 R >> endobj";
    assert!(import_pdf(loops).is_err());
}

#[test]
fn an_exported_psd_reads_back_layer_by_layer() {
    let original = drawing();
    let bytes =
        crate::export(&mut Renderer::new(), &mut NoText, &original, "psd", 1.0, 90).unwrap();
    let (back, warnings) = crate::import_psd(&bytes).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let names: Vec<&str> = back.layers[0]
        .children()
        .iter()
        .map(|n| n.name.as_str())
        .collect();
    assert_eq!(names, ["Canvas", "Shapes"]);
    assert_eq!(back.layers[0].children()[1].children().len(), 3);
    let different = pixels(&original)
        .iter()
        .zip(&pixels(&back))
        .filter(|(a, b)| a.abs_diff(**b) > 8)
        .count();
    assert!(different < 200, "{different} channels differ");
}
