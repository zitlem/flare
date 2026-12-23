#![allow(clippy::panic)]

use super::*;

fn read(svg: &str) -> (Document, Vec<String>) {
    import_svg(svg.as_bytes()).unwrap()
}

fn objects(d: &Document) -> &[Arc<Node>] {
    d.layers[0].children()
}

#[test]
fn shapes_stay_shapes_and_keep_their_paint() {
    let (d, warnings) = read(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 50" width="200" height="100">
        <style>.hot { fill: #f00 } rect { stroke: blue; stroke-width: 2 }</style>
        <defs><linearGradient id="g"><stop offset="0" stop-color="white"/>
          <stop offset="100%" stop-color="black" stop-opacity=".5"/></linearGradient></defs>
        <rect id="box" class="hot" x="10" y="5" width="20" height="10" rx="3"/>
        <circle cx="50" cy="25" r="5" style="fill:url(#g);opacity:.5"/>
        <path d="M0 0 L10 0 10 10 Z" fill="none"/>
        <g transform="translate(5,5)"><text x="1" y="20" font-size="10">Hello</text></g>
        </svg>"##,
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!((d.width, d.height), (200.0, 100.0));
    let [rect, circle, path, group] = objects(&d) else {
        panic!("four objects")
    };
    assert_eq!(rect.name, "box");
    assert_eq!(
        rect.bounds(Affine::IDENTITY).map(|b| b.round()),
        Some(Rect::new(20.0, 10.0, 60.0, 30.0))
    );
    let style = rect.style().unwrap();
    assert_eq!(style.fill, Some(Paint::solid(Color([255, 0, 0, 255]))));
    assert_eq!(style.stroke.as_ref().unwrap().width, 2.0);
    assert!(matches!(
        rect.content,
        Content::Shape {
            geometry: Geometry::Rect { radius: 3.0, .. },
            ..
        }
    ));
    assert_eq!(circle.opacity, 0.5);
    assert!(matches!(
        circle.style().unwrap().fill,
        Some(Paint::Linear { ref stops, .. }) if stops.len() == 2
    ));
    assert!(path.style().unwrap().fill.is_none());
    assert!(matches!(
        &group.children()[0].content,
        Content::Text { text, .. } if text.text == "Hello" && text.size == 10.0
    ));
}

#[test]
fn reuse_and_clipping() {
    let (d, _) = read(
        r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="40" height="40">
        <defs><rect id="r" width="10" height="10"/><clipPath id="c"><circle cx="5" cy="5" r="5"/></clipPath></defs>
        <use xlink:href="#r" x="4" y="6"/>
        <rect width="20" height="20" clip-path="url(#c)"/>
        </svg>"##,
    );
    let [used, clipped] = objects(&d) else {
        panic!("two objects")
    };
    assert_eq!(
        used.bounds(Affine::IDENTITY),
        Some(Rect::new(4.0, 6.0, 14.0, 16.0))
    );
    assert!(clipped.clip);
    assert_eq!(
        clipped.bounds(Affine::IDENTITY).map(|b| b.width().round()),
        Some(10.0)
    );
}

#[test]
fn damaged_and_hostile_files_are_refused_or_survive() {
    let deep = format!(
        "<svg>{}{}</svg>",
        "<g>".repeat(100_000),
        "</g>".repeat(100_000)
    );
    assert!(import_svg(deep.as_bytes()).is_err());
    let cycle = r##"<svg xmlns="http://www.w3.org/2000/svg"><g id="a"><use href="#a"/><use href="#a"/></g>
        <linearGradient id="g" href="#g"/><rect width="5" height="5" fill="url(#g)"/></svg>"##;
    assert!(import_svg(cycle.as_bytes()).is_ok());
    let odd = r##"<svg width="1e400" height="-5" viewBox="0 0 0 0"><rect width="nan" height="1e999"/>
        <path d="M0 0 C garbage"/><polygon points="1"/><text/><image href="x.png" width="3"/></svg>"##;
    assert!(import_svg(odd.as_bytes()).is_ok());
    let good = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9"><g transform="rotate(4 1 1) scale(2)"><path d="M1 1 a3 3 0 0 1 4 4 q1 2 3 4 z" fill="rgb(1,2,3)" stroke-dasharray="1 2" stroke="red"/><text x="2" y="3" text-anchor="middle">ab<tspan y="9">cd</tspan></text></g></svg>"##;
    // Every single byte changed, several ways.
    for at in 0..good.len() {
        for with in [0u8, b'<', b'"', b'9', b'-', b'e', b'#', 0xff] {
            let mut bad = good.to_vec();
            bad[at] = with;
            if let Ok((d, _)) = import_svg(&bad) {
                let _ = serde_json::to_string(&d).unwrap();
            }
        }
        let _ = import_svg(&good[..at]);
    }
}
