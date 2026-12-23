use super::*;
use flare_model::kurbo::{Point, Shape as _};
use flare_model::{Geometry, ImageAsset, ImageSpec, Stroke, StrokeAlign};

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
        stroke: Some(Stroke::new(Paint::solid(RED), 4.0)),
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
        nine: None,
    };
    add(&mut d, Content::Image { image: spec }, 0.0, 0.0);
    let mut r = Renderer::new();
    draw(&mut r, Some(&d), ONE, &Screen::default());
    assert_eq!(r.pixel(5.0, 5.0), Some(Color([0, 0, 255, 255])));
}

fn shape(d: &mut Document, width: f64, height: f64, style: Style, x: f64, y: f64) -> u64 {
    add(
        d,
        Content::shape(
            Geometry::Rect {
                width,
                height,
                radius: 0.0,
            },
            style,
        ),
        x,
        y,
    );
    d.layers[0].children().last().unwrap().id
}

fn red() -> Style {
    Style {
        fill: Some(Paint::solid(RED)),
        stroke: None,
    }
}

#[test]
fn shadows_follow_the_zoom() {
    use flare_model::Effect;
    let mut d = Document::new(40.0, 40.0);
    let id = shape(&mut d, 8.0, 8.0, red(), 4.0, 4.0);
    d.update(id, |n| {
        n.effects = vec![Effect::Shadow {
            dx: 12.0,
            dy: 0.0,
            blur: 0.0,
            color: Color::BLACK,
            spread: 0.0,
        }]
    });
    for scale in [1.0, 2.0] {
        let mut r = Renderer::new();
        let view = View {
            scale,
            tx: 0.0,
            ty: 0.0,
        };
        r.render(Some(&d), &mut NoText, view, 80, 80, &Screen::default());
        let at = |x: f64, y: f64| r.pixel(x * scale, y * scale).unwrap();
        assert_eq!(at(8.0, 8.0), RED, "object at {scale}");
        assert_eq!(at(20.0, 8.0), Color::BLACK, "shadow at {scale}");
        assert_eq!(at(30.0, 8.0), Color::WHITE, "beyond at {scale}");
    }
}

#[test]
fn blur_softens_and_blend_mixes() {
    use flare_model::{Blend, Effect};
    let mut d = Document::new(40.0, 40.0);
    d.background = Color([0, 255, 0, 255]);
    let id = shape(&mut d, 20.0, 20.0, red(), 10.0, 10.0);
    let mut r = Renderer::new();
    d.update(id, |n| n.blend = Blend::Screen);
    draw(&mut r, Some(&d), ONE, &Screen::default());
    assert_eq!(
        r.pixel(20.0, 20.0),
        Some(Color([255, 255, 0, 255])),
        "red screened on green"
    );
    d.update(id, |n| {
        n.blend = Blend::Normal;
        n.effects = vec![Effect::Blur { radius: 3.0 }];
    });
    draw(&mut r, Some(&d), ONE, &Screen::default());
    let edge = r.pixel(10.0, 20.0).unwrap().0;
    assert!(edge[0] > 40 && edge[0] < 215, "{edge:?}");
}

#[test]
fn adjustments_change_colors_without_changing_the_object() {
    use flare_model::Effect;
    let mut d = Document::new(20.0, 20.0);
    let id = shape(&mut d, 20.0, 20.0, red(), 0.0, 0.0);
    d.update(id, |n| {
        n.effects = vec![Effect::Adjust {
            brightness: 0.0,
            contrast: 0.0,
            saturation: -1.0,
        }];
    });
    let mut r = Renderer::new();
    draw(&mut r, Some(&d), ONE, &Screen::default());
    assert_eq!(r.pixel(5.0, 5.0), Some(Color([54, 54, 54, 255])));
    assert_eq!(
        d.node(id).unwrap().style().unwrap().fill,
        Some(Paint::solid(RED))
    );
}

#[test]
fn draws_dashes_and_arrowheads() {
    use flare_model::{Anchor, Cap, Path};
    let mut d = Document::new(40.0, 40.0);
    let line = Path::single(
        vec![
            Anchor::corner(Point::new(0.0, 0.0)),
            Anchor::corner(Point::new(30.0, 0.0)),
        ],
        false,
    );
    let stroke = Stroke {
        dash: Some([5.0, 5.0]),
        cap: Cap::Butt,
        end_arrow: true,
        ..Stroke::new(Paint::solid(RED), 2.0)
    };
    add(
        &mut d,
        Content::shape(
            Geometry::Path { path: line },
            Style {
                fill: None,
                stroke: Some(stroke),
            },
        ),
        2.0,
        20.0,
    );
    let mut r = Renderer::new();
    draw(&mut r, Some(&d), ONE, &Screen::default());
    assert_eq!(r.pixel(4.0, 20.0), Some(RED), "dash");
    assert_eq!(r.pixel(9.0, 20.0), Some(Color::WHITE), "gap");
    assert_eq!(
        r.pixel(28.0, 21.0),
        Some(RED),
        "arrowhead is wider than the line"
    );
}

#[test]
fn a_pattern_repeats_the_picture_across_the_fill() {
    let mut d = Document::new(20.0, 20.0);
    // Two pixels: red, then blue.
    let rgba = vec![255, 0, 0, 255, 0, 0, 255, 255];
    let image = d.add_image(ImageAsset {
        bytes: Vec::new(),
        width: 2,
        height: 1,
        rgba,
    });
    let style = Style {
        fill: Some(Paint::Pattern { image, scale: 4.0 }),
        stroke: None,
    };
    shape(&mut d, 20.0, 20.0, style, 0.0, 0.0);
    let mut r = Renderer::new();
    draw(&mut r, Some(&d), ONE, &Screen::default());
    let red_at = |x: f64| r.pixel(x, 10.0).unwrap().0[0] > 200;
    assert!(red_at(2.0) && !red_at(6.0) && red_at(10.0) && !red_at(14.0));
}

#[test]
fn nine_slice_pieces_leave_no_seams_at_odd_zooms() {
    let mut d = Document::new(100.0, 100.0);
    let image = d.add_image(ImageAsset {
        bytes: Vec::new(),
        width: 3,
        height: 3,
        rgba: RED.0.repeat(9),
    });
    let spec = ImageSpec {
        image,
        width: 80.0,
        height: 60.0,
        crop: Rect::new(0.0, 0.0, 3.0, 3.0),
        nine: Some([1.0; 4]),
    };
    add(&mut d, Content::Image { image: spec }, 10.3, 10.7);
    let mut r = Renderer::new();
    let view = View {
        scale: 0.567,
        tx: 0.21,
        ty: 0.43,
    };
    r.render(Some(&d), &mut NoText, view, 60, 60, &Screen::default());
    for y in 8..39 {
        for x in 8..50 {
            assert_eq!(r.pixel(f64::from(x), f64::from(y)), Some(RED), "{x} {y}");
        }
    }
}

#[test]
fn a_bevel_lights_one_side_and_shades_the_other() {
    let mut d = Document::new(40.0, 40.0);
    add(&mut d, red_box(30.0, 30.0), 5.0, 5.0);
    let id = d.layers[0].children()[0].id;
    d.update(id, |n| {
        n.effects = vec![Effect::Bevel {
            width: 5.0,
            strength: 0.8,
            angle: 135.0,
        }];
    });
    let mut r = Renderer::new();
    draw(&mut r, Some(&d), ONE, &Screen::default());
    let at = |x: f64, y: f64| r.pixel(x, y).unwrap().0;
    assert!(at(20.0, 6.0)[1] > 60, "lit at the top: {:?}", at(20.0, 6.0));
    assert!(
        at(20.0, 33.0)[0] < 200,
        "shaded at the bottom: {:?}",
        at(20.0, 33.0)
    );
    assert_eq!(at(20.0, 20.0), RED.0, "flat in the middle");
    assert_eq!(at(2.0, 2.0), Color::WHITE.0, "nothing outside");
}

#[test]
fn a_bitmap_mask_hides_what_is_painted_on_it_and_nothing_else() {
    let mut d = Document::new(40.0, 40.0);
    add(&mut d, red_box(30.0, 30.0), 5.0, 5.0);
    add(&mut d, red_box(4.0, 4.0), 36.0, 36.0);
    let id = d.layers[0].children()[0].id;
    d.update(id, |n| {
        let base = n.own_box().unwrap();
        let mut mask = flare_model::Mask::new(base, 0.0).unwrap();
        mask.pixels
            .update(0, 0, 15, 30, |_, _, p| p.copy_from_slice(&[0, 0, 0, 255]));
        n.mask = Some(mask);
    });
    let mut r = Renderer::new();
    draw(&mut r, Some(&d), ONE, &Screen::default());
    assert_eq!(r.pixel(10.0, 20.0), Some(Color::WHITE), "hidden half");
    assert_eq!(r.pixel(30.0, 20.0), Some(RED), "shown half");
    assert_eq!(r.pixel(38.0, 38.0), Some(RED), "another object");
    // The mask stretches with its object.
    d.update(id, |n| {
        if let Content::Shape {
            geometry: Geometry::Rect { width, .. },
            ..
        } = &mut n.content
        {
            *width = 20.0;
        }
    });
    draw(&mut r, Some(&d), ONE, &Screen::default());
    assert_eq!(r.pixel(12.0, 20.0), Some(Color::WHITE));
    assert_eq!(r.pixel(18.0, 20.0), Some(RED));
}

#[test]
fn a_textured_line_is_broken_up_and_the_fill_is_not() {
    let mut d = Document::new(40.0, 40.0);
    add(&mut d, red_box(30.0, 30.0), 5.0, 5.0);
    let id = d.layers[0].children()[0].id;
    d.update(id, |n| {
        let mut stroke = Stroke::new(Paint::solid(Color::BLACK), 6.0);
        stroke.texture = Some(flare_model::Texture {
            kind: flare_model::TextureKind::Grain,
            amount: 1.0,
        });
        n.style_mut().unwrap().stroke = Some(stroke);
    });
    let mut r = Renderer::new();
    draw(&mut r, Some(&d), ONE, &Screen::default());
    let along: Vec<u8> = (8..32)
        .map(|x| r.pixel(f64::from(x), 3.0).unwrap().0[0])
        .collect();
    let (low, high) = (along.iter().min().unwrap(), along.iter().max().unwrap());
    assert!(*high - *low > 80, "uneven: {along:?}");
    assert_eq!(r.pixel(20.0, 20.0), Some(RED));
}

#[test]
fn a_line_can_lie_inside_or_outside_its_shape() {
    // A 20 by 20 box from 10,10 with a line 4 wide: one pixel on each side of its left edge.
    let at = |align, closed: bool| {
        let mut stroke = Stroke::new(Paint::solid(Color::BLACK), 4.0);
        stroke.align = align;
        let style = Style {
            fill: Some(Paint::solid(RED)),
            stroke: Some(stroke.clone()),
        };
        let geometry = Geometry::Rect {
            width: 20.0,
            height: 20.0,
            radius: 0.0,
        };
        let mut d = Document::new(40.0, 40.0);
        add(&mut d, Content::shape(geometry, style), 10.0, 10.0);
        let mut r = Renderer::new();
        draw(&mut r, Some(&d), ONE, &Screen::default());
        let mut path = flare_model::kurbo::Rect::new(10.0, 10.0, 30.0, 30.0).to_path(0.1);
        if !closed {
            path.pop();
        }
        let area = line_path(&path, &stroke);
        let found = [8.5, 11.5].map(|x| r.pixel(x, 20.0) == Some(Color::BLACK));
        assert_eq!(
            found,
            [8.5, 11.5].map(|x| area.winding(Point::new(x, 20.0)) != 0 || !closed && found[0]),
            "the outlined stroke covers what is drawn: {align:?}"
        );
        found
    };
    // Dots set inside a shape stay apart.
    let mut dotted = Stroke::new(Paint::solid(Color::BLACK), 4.0);
    dotted.dash = Some([0.0, 8.0]);
    dotted.align = StrokeAlign::Inside;
    let square = flare_model::kurbo::Rect::new(10.0, 10.0, 50.0, 50.0).to_path(0.1);
    let dots = line_path(&square, &dotted);
    let covered = (10..50)
        .filter(|x| dots.winding(Point::new(f64::from(*x) + 0.5, 12.0)) != 0)
        .count();
    assert!((10..30).contains(&covered), "{covered}");

    assert_eq!(at(StrokeAlign::Center, true), [true, true]);
    assert_eq!(at(StrokeAlign::Inside, true), [false, true]);
    assert_eq!(at(StrokeAlign::Outside, true), [true, false]);
}

#[test]
fn an_inner_shadow_shades_the_side_it_comes_from_and_stays_inside() {
    let mut d = Document::new(40.0, 40.0);
    add(&mut d, red_box(30.0, 30.0), 5.0, 5.0);
    let id = d.layers[0].children()[0].id;
    d.update(id, |n| {
        n.effects = vec![Effect::InnerShadow {
            dx: 0.0,
            dy: 6.0,
            blur: 1.0,
            color: Color::BLACK,
        }];
    });
    let mut r = Renderer::new();
    draw(&mut r, Some(&d), ONE, &Screen::default());
    assert!(r.pixel(20.0, 7.0).unwrap().0[0] < 60, "shaded at the top");
    assert_eq!(r.pixel(20.0, 30.0), Some(RED), "not at the bottom");
    assert_eq!(r.pixel(20.0, 3.0), Some(Color::WHITE), "not outside");
}

#[test]
fn a_soft_line_fades_at_its_edges() {
    let mut document = Document::new(60.0, 60.0);
    let mut stroke = Stroke::new(Paint::solid(Color::BLACK), 20.0);
    stroke.cap = Cap::Butt;
    let geometry = Geometry::Rect {
        width: 40.0,
        height: 40.0,
        radius: 0.0,
    };
    let mut node = document.new_node(
        "Box",
        Content::shape(
            geometry,
            Style {
                fill: None,
                stroke: Some(stroke),
            },
        ),
    );
    node.transform = Affine::translate((10.0, 10.0));
    let id = node.id;
    let layer = document.layers[0].id;
    document.insert(Some(layer), None, std::sync::Arc::new(node));
    let alpha = |document: &Document, x: u32| {
        let (w, _, rgba) = Renderer::new()
            .export(document, &mut NoText, 1.0, None)
            .unwrap();
        // Away from the white canvas: how dark the pixel is.
        255 - rgba[(30 * w + x) as usize * 4]
    };
    // Sharp: solid to the edge of the line, nothing beyond it.
    assert_eq!((alpha(&document, 2), alpha(&document, 10)), (255, 255));
    assert_eq!(alpha(&document, 22), 0);
    document.update(id, |n| {
        if let Some(s) = n.style_mut().and_then(|s| s.stroke.as_mut()) {
            s.soft = 1.0;
        }
    });
    let (edge, middle) = (alpha(&document, 2), alpha(&document, 10));
    assert!(edge > 0 && edge < 128, "{edge}");
    assert!(middle > 200, "{middle}");
}

#[test]
fn the_added_blend_modes_match_their_arithmetic() {
    let back = Color([60, 120, 200, 255]);
    let front = Color([100, 200, 50, 255]);
    let mixed = |blend: Blend| {
        let mut d = Document::new(10.0, 10.0);
        d.background = back;
        let style = Style {
            fill: Some(Paint::solid(front)),
            stroke: None,
        };
        let shape = Geometry::Rect {
            width: 8.0,
            height: 8.0,
            radius: 0.0,
        };
        let mut node = d.new_node("Box", Content::shape(shape, style));
        node.blend = blend;
        let layer = d.layers[0].id;
        d.insert(Some(layer), None, Arc::new(node));
        let (w, _, rgba) = Renderer::new().export(&d, &mut NoText, 1.0, None).unwrap();
        let at = |x: usize, y: usize| {
            let i = (y * w as usize + x) * 4;
            [rgba[i], rgba[i + 1], rgba[i + 2]]
        };
        assert_eq!(at(9, 9), [60, 120, 200], "{blend:?} stays inside the shape");
        at(4, 4)
    };
    let near = |got: [u8; 3], want: [u8; 3]| {
        assert!(
            got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 3),
            "{got:?} {want:?}"
        );
    };
    near(mixed(Blend::Invert), [195, 135, 55]);
    near(mixed(Blend::Erase), [60, 120, 200]);
    near(mixed(Blend::Average), [80, 160, 125]);
    near(mixed(Blend::Additive), [160, 255, 250]);
    near(mixed(Blend::Subtractive), [0, 65, 0]);
    near(mixed(Blend::Negation), [160, 190, 250]);
}

#[test]
fn a_pixel_effect_changes_only_its_object() {
    let mut d = Document::new(30.0, 30.0);
    add(&mut d, red_box(10.0, 10.0), 2.0, 2.0);
    add(&mut d, red_box(10.0, 10.0), 16.0, 16.0);
    let first = d.layers[0].children()[0].id;
    d.update(first, |n| n.effects = vec![Effect::Invert]);
    let (w, _, rgba) = Renderer::new().export(&d, &mut NoText, 1.0, None).unwrap();
    let at = |x: usize, y: usize| {
        let i = (y * w as usize + x) * 4;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    };
    assert_eq!(at(5, 5), [0, 255, 255]);
    assert_eq!(at(20, 20), [255, 0, 0]);
    assert_eq!(at(13, 5), [255, 255, 255]);
}

#[test]
fn shaped_gradients_follow_their_shape() {
    use flare_model::{GradientShape, GradientStop};
    let shade = |shape: GradientShape, x: usize, y: usize| {
        let mut d = Document::new(41.0, 41.0);
        let stops = vec![
            GradientStop {
                offset: 0.0,
                color: Color([0, 0, 0, 255]),
            },
            GradientStop {
                offset: 1.0,
                color: Color([255, 255, 255, 255]),
            },
        ];
        let paint = Paint::Shaped {
            shape,
            from: Point::new(0.5, 0.5),
            to: Point::new(1.0, 0.5),
            cross: 1.0,
            stops,
        };
        let geometry = Geometry::Rect {
            width: 41.0,
            height: 41.0,
            radius: 0.0,
        };
        let style = Style {
            fill: Some(paint),
            stroke: None,
        };
        add(&mut d, Content::shape(geometry, style), 0.0, 0.0);
        let (w, _, rgba) = Renderer::new().export(&d, &mut NoText, 1.0, None).unwrap();
        rgba[(y * w as usize + x) * 4]
    };
    // Near a corner the square shape is not yet at its end, where the round one is.
    assert!(shade(GradientShape::Ellipse, 36, 36) > 250);
    assert!(shade(GradientShape::Rectangle, 36, 36) < 220);
    // A cone is dark along its handle and light behind it.
    assert!(shade(GradientShape::Cone, 35, 20) < 20);
    assert!(shade(GradientShape::Cone, 5, 20) > 235);
    // A contour runs from the middle to the edge.
    assert!(shade(GradientShape::Contour, 20, 20) < 20);
    assert!(shade(GradientShape::Contour, 0, 20) > 225);
    for shape in [
        GradientShape::Satin,
        GradientShape::Starburst,
        GradientShape::Bars,
        GradientShape::Folds,
        GradientShape::Ripples,
        GradientShape::Waves,
        GradientShape::Pinch,
    ] {
        shade(shape, 10, 30);
    }
}

#[test]
fn kept_effect_results_follow_every_change() {
    let mut d = Document::new(60.0, 60.0);
    add(&mut d, red_box(20.0, 20.0), 20.0, 20.0);
    let id = d.layers[0].children()[0].id;
    let with = |d: &mut Document, effect: Effect| d.update(id, |n| n.effects = vec![effect]);
    let picture = |r: &mut Renderer, d: &Document| r.export(d, &mut NoText, 1.0, None).unwrap().2;
    // Whatever one renderer has kept, it draws what a new one draws.
    let mut used = Renderer::new();
    let streak = |distance| Effect::MotionBlur {
        distance,
        angle: 0.0,
    };
    let mut seen = Vec::new();
    for distance in [4.0, 4.0, 12.0, 4.0] {
        with(&mut d, streak(distance));
        let drawn = picture(&mut used, &d);
        assert_eq!(drawn, picture(&mut Renderer::new(), &d));
        seen.push(drawn);
    }
    assert_eq!(seen[0], seen[3]);
    assert_ne!(seen[0], seen[2]);
    // The same effect on an object that changed.
    d.update(id, |n| n.content = red_box(10.0, 20.0));
    let narrower = picture(&mut used, &d);
    assert_eq!(narrower, picture(&mut Renderer::new(), &d));
    assert_ne!(narrower, seen[0]);
}
