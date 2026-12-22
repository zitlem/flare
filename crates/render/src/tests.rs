use super::*;
use flare_model::{Geometry, ImageAsset, Stroke};

const RED: Color = Color([255, 0, 0, 255]);
const ONE: View = View {
    scale: 1.0,
    tx: 0.0,
    ty: 0.0,
};

fn add(d: &mut Document, content: Content, x: f64, y: f64) {
    let mut node = d.new_node("test", content);
    node.transform = Affine::translate((x, y));
    let layer = d.layers[0].id;
    d.insert(Some(layer), None, Arc::new(node));
}

fn red_box(width: f64, height: f64) -> Content {
    let style = Style {
        fill: Some(Paint::solid(RED)),
        stroke: None,
    };
    Content::shape(
        Geometry::Rect {
            width,
            height,
            radius: 0.0,
        },
        style,
    )
}

/// A 20 by 20 canvas with a box hanging over its right edge.
fn document() -> Document {
    let mut d = Document::new(20.0, 20.0);
    add(&mut d, red_box(20.0, 10.0), 10.0, 5.0);
    d
}

fn draw(r: &mut Renderer, d: Option<&Document>, view: View, screen: &Screen) -> u32 {
    r.render(d, &mut NoText, view, 40, 40, screen)
}

#[test]
fn draws_canvas_objects_and_surround() {
    let mut r = Renderer::new();
    assert_eq!(draw(&mut r, Some(&document()), ONE, &Screen::default()), 1);
    assert_eq!(r.pixel(2.0, 2.0), Some(Color::WHITE));
    assert_eq!(r.pixel(15.0, 10.0), Some(RED));
    assert_eq!(r.pixel(35.0, 35.0), Some(PASTEBOARD));
    assert_eq!(
        r.pixel(25.0, 10.0),
        Some(PASTEBOARD),
        "clipped to the canvas"
    );
    assert_eq!(r.pixel(40.0, 0.0), None);
}

#[test]
fn follows_the_view_with_and_without_pixel_preview() {
    let view = View {
        scale: 2.0,
        tx: -10.0,
        ty: 0.0,
    };
    for pixel_preview in [false, true] {
        let mut r = Renderer::new();
        draw(
            &mut r,
            Some(&document()),
            view,
            &Screen {
                pixel_preview,
                ..Screen::default()
            },
        );
        assert_eq!(r.pixel(15.0, 20.0), Some(RED), "{pixel_preview}");
        assert_eq!(r.pixel(5.0, 2.0), Some(Color::WHITE), "{pixel_preview}");
    }
}

#[test]
fn skips_what_is_off_screen_or_hidden() {
    let view = View {
        scale: 1.0,
        tx: 0.0,
        ty: -18.0,
    };
    assert_eq!(
        draw(
            &mut Renderer::new(),
            Some(&document()),
            view,
            &Screen::default()
        ),
        0
    );
    let mut d = document();
    let id = d.layers[0].id;
    d.update(id, |n| n.visible = false);
    assert_eq!(
        draw(&mut Renderer::new(), Some(&d), ONE, &Screen::default()),
        0
    );
}

#[test]
fn bad_input_draws_only_the_surround() {
    let mut r = Renderer::new();
    let view = View {
        scale: f64::NAN,
        ..ONE
    };
    assert_eq!(
        r.render(
            Some(&document()),
            &mut NoText,
            view,
            0,
            0,
            &Screen::default()
        ),
        0
    );
    assert_eq!(r.pixel(0.0, 0.0), Some(PASTEBOARD));
}

#[test]
fn exports_at_scale_with_transparency_or_a_matte() {
    let mut d = document();
    d.background = Color::CLEAR;
    let mut r = Renderer::new();
    let (w, h, pixels) = r.export(&d, &mut NoText, 2.0, None).unwrap();
    assert_eq!((w, h), (40, 40));
    let at = |p: &[u8], x: usize, y: usize| p[(y * 40 + x) * 4..][..4].to_vec();
    assert_eq!(at(&pixels, 2, 2), [0, 0, 0, 0]);
    assert_eq!(at(&pixels, 30, 20), [255, 0, 0, 255]);
    let (.., pixels) = r.export(&d, &mut NoText, 2.0, Some(Color::WHITE)).unwrap();
    assert_eq!(at(&pixels, 2, 2), [255, 255, 255, 255]);
    assert!(r.export(&d, &mut NoText, 10_000.0, None).is_none());
    assert!(
        r.export(&Document::new(10_000.0, 10_000.0), &mut NoText, 1.0, None)
            .is_none()
    );
}

#[test]
fn opacity_applies_to_the_object_as_a_whole() {
    let mut d = Document::new(20.0, 20.0);
    let style = Style {
        fill: Some(Paint::solid(RED)),
        stroke: Some(Stroke {
            paint: Paint::solid(RED),
            width: 4.0,
        }),
    };
    let geometry = Geometry::Rect {
        width: 10.0,
        height: 10.0,
        radius: 0.0,
    };
    add(&mut d, Content::shape(geometry, style), 5.0, 5.0);
    let id = d.layers[0].children()[0].id;
    d.update(id, |n| n.opacity = 0.5);
    let mut r = Renderer::new();
    draw(&mut r, Some(&d), ONE, &Screen::default());
    // Where line and fill overlap looks the same as the fill alone.
    assert_eq!(r.pixel(6.0, 6.0), r.pixel(10.0, 10.0));
}

#[test]
fn draws_the_cropped_part_of_a_picture() {
    let mut d = Document::new(20.0, 20.0);
    // Two pixels: red, then blue.
    let rgba = vec![255, 0, 0, 255, 0, 0, 255, 255];
    let image = d.add_image(ImageAsset {
        bytes: Vec::new(),
        width: 2,
        height: 1,
        rgba,
    });
    let spec = ImageSpec {
        image,
        width: 10.0,
        height: 10.0,
        crop: Rect::new(1.0, 0.0, 2.0, 1.0),
    };
    add(&mut d, Content::Image { image: spec }, 0.0, 0.0);
    let mut r = Renderer::new();
    draw(&mut r, Some(&d), ONE, &Screen::default());
    assert_eq!(r.pixel(5.0, 5.0), Some(Color([0, 0, 255, 255])));
}
