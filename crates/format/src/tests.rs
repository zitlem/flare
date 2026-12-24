use super::*;
use flare_model::{Color, sample};

fn preview() -> Pixels {
    Pixels {
        width: 2,
        height: 1,
        rgba: vec![255, 0, 0, 255, 0, 0, 255, 128],
    }
}

fn drawing() -> Document {
    let mut d = sample::scene(200.0, 100.0, 6);
    let bytes = png(&preview()).unwrap();
    let image = d.add_image(decode(bytes).unwrap());
    let spec = ImageSpec {
        image,
        width: 2.0,
        height: 1.0,
        crop: Rect::new(0.0, 0.0, 2.0, 1.0),
        nine: None,
    };
    let node = d.new_node("photo", Content::Image { image: spec });
    let layer = d.layers[0].id;
    d.insert(Some(layer), None, Arc::new(node));
    d
}

fn json(d: &Document) -> String {
    serde_json::to_string(d).unwrap()
}

#[test]
fn saves_and_opens_the_same_document_and_pictures() {
    let d = drawing();
    let file = save(&d, &preview()).unwrap();
    let opened = open(file.clone(), "a.fl.png").unwrap();
    assert_eq!((opened.kind, opened.warnings.len()), (Kind::Flare, 0));
    assert_eq!(json(&opened.document), json(&d));
    assert_eq!(opened.document.images[&1].bytes, d.images[&1].bytes);
    // Any viewer sees the preview.
    assert_eq!(decode(file).unwrap().rgba, preview().rgba);
}

#[test]
fn notices_a_changed_picture_and_a_stripped_document() {
    let file = save(&drawing(), &preview()).unwrap();
    let data = chunks(&file).find(|c| c.0 == CHUNK).unwrap().1.to_vec();
    let other = Pixels {
        rgba: vec![0; 8],
        ..preview()
    };
    let changed = png_with(&other, Some(&data)).unwrap();
    let opened = open(changed, "a.fl.png").unwrap();
    assert_eq!((opened.kind, opened.warnings.len()), (Kind::Flare, 1));
    let stripped = png(&preview()).unwrap();
    let opened = open(stripped, "a.fl.png").unwrap();
    assert_eq!((opened.kind, opened.warnings.len()), (Kind::Picture, 1));
}

#[test]
fn opens_fireworks_files_flat() {
    let mut file = png(&preview()).unwrap();
    // A stand-in Fireworks chunk before the end chunk.
    let end = file.split_off(file.len() - 12);
    let body = *b"mkBTdata";
    file.extend(4u32.to_be_bytes());
    file.extend(body);
    file.extend(crc32fast::hash(&body).to_be_bytes());
    file.extend(end);
    let opened = open(file, "button.png").unwrap();
    assert_eq!(opened.kind, Kind::Fireworks);
    assert_eq!(opened.document.canvas(), Rect::new(0.0, 0.0, 2.0, 1.0));
    assert_eq!(opened.document.background, Color::CLEAR);
}

#[test]
fn jpeg_keeps_the_size() {
    let out = jpeg(&preview(), 90).unwrap();
    let back = decode(out).unwrap();
    assert_eq!((back.width, back.height), (2, 1));
}

/// Damaged files must produce an error or a flat picture, never a crash.
#[test]
fn damaged_files_do_not_panic() {
    let file = save(&drawing(), &preview()).unwrap();
    let mut state = 0x1234_5678_u64;
    let mut next = |limit: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % limit as u64) as usize
    };
    let data = chunks(&file).find(|c| c.0 == CHUNK).unwrap().1.to_vec();
    for round in 0..400 {
        // Damage the whole file, or the document inside a file that is otherwise sound.
        let inner = round % 2 == 0;
        let mut bytes = if inner { data.clone() } else { file.clone() };
        for _ in 0..1 + next(4) {
            let at = next(bytes.len());
            bytes[at] ^= 1 << next(8);
        }
        if round % 5 == 0 {
            bytes.truncate(next(bytes.len()));
        }
        let bytes = if inner {
            png_with(&preview(), Some(&bytes)).unwrap()
        } else {
            bytes
        };
        let _ = open(bytes, "x.fl.png");
    }
}

#[test]
fn webp_and_gif_keep_the_size() {
    for out in [
        webp(&preview()).unwrap(),
        gif(&preview(), &Default::default()).unwrap(),
    ] {
        let back = decode(out).unwrap();
        assert_eq!((back.width, back.height), (2, 1));
    }
}

#[test]
fn svg_holds_shapes_gradients_effects_and_pictures() {
    use flare_model::Effect;
    let mut d = drawing();
    let id = d.layers[0].children()[0].id;
    d.update(id, |n| {
        n.effects = vec![Effect::Blur { radius: 2.0 }];
        n.opacity = 0.5;
    });
    let out = svg(&d, &mut flare_render::NoText).unwrap();
    assert!(out.starts_with("<svg xmlns"));
    for part in [
        "linearGradient",
        "feGaussianBlur",
        "data:image/png;base64,",
        "opacity=\"0.5\"",
    ] {
        assert!(out.contains(part), "{part}");
    }
    assert_eq!(out.matches("<g").count(), out.matches("</g>").count());
}

#[test]
fn css_describes_a_box() {
    let d = sample::scene(200.0, 100.0, 1);
    let out = css(&d.layers[0].children()[0]);
    for part in [
        "width: ",
        "border-radius: ",
        "background: linear-gradient(90deg, ",
        "border: 3px solid ",
    ] {
        assert!(out.contains(part), "{part} in {out}");
    }
}

#[test]
fn bitmaps_are_saved_with_the_document() {
    use flare_model::Raster;
    let mut d = Document::new(10.0, 10.0);
    let mut pixels = Raster::new(4, 4);
    pixels.update(1, 1, 3, 3, |_, _, p| p.copy_from_slice(&[1, 2, 3, 255]));
    let node = d.new_node(
        "b",
        Content::Bitmap {
            width: 4,
            height: 4,
            pixels,
        },
    );
    let id = node.id;
    let layer = d.layers[0].id;
    d.insert(Some(layer), None, Arc::new(node));
    let opened = open(save(&d, &preview()).unwrap(), "a.fl.png").unwrap();
    assert!(opened.warnings.len() <= 1, "{:?}", opened.warnings);
    let Content::Bitmap { pixels, .. } = &opened.document.node(id).unwrap().content else {
        unreachable!("not a bitmap")
    };
    assert_eq!(
        (pixels.get(2, 2), pixels.get(0, 0)),
        ([1, 2, 3, 255], [0; 4])
    );
}

#[test]
fn masks_survive_saving() {
    let mut document = sample::scene(100.0, 100.0, 3);
    let id = document.layers[0].children()[0].id;
    document.update(id, |n| {
        let mut mask = flare_model::Mask::new(n.own_box().unwrap(), 2.0).unwrap();
        mask.pixels
            .update(1, 1, 5, 5, |_, _, p| p.copy_from_slice(&[0, 0, 0, 200]));
        n.mask = Some(mask);
    });
    let preview = Pixels {
        width: 1,
        height: 1,
        rgba: vec![0; 4],
    };
    let opened = open(save(&document, &preview).unwrap(), "a.fl.png").unwrap();
    let mask = opened.document.node(id).unwrap().mask.as_ref().unwrap();
    assert_eq!(mask.pixels.get(2, 2), [0, 0, 0, 200]);
    assert_eq!(mask.pixels.get(0, 0), [0; 4]);
}

#[test]
fn an_animation_keeps_its_frames_and_delays() {
    use image::AnimationDecoder as _;
    let frame = |v: u8| Pixels {
        width: 4,
        height: 4,
        rgba: [v, 0, 0, 255].repeat(16),
    };
    let out = animation(&[(frame(0), 100), (frame(255), 250)], &Default::default()).unwrap();
    let decoder = image::codecs::gif::GifDecoder::new(Cursor::new(out)).unwrap();
    let frames = decoder.into_frames().collect_frames().unwrap();
    let delays: Vec<u32> = frames
        .iter()
        .map(|f| f.delay().numer_denom_ms().0)
        .collect();
    assert_eq!(delays, [100, 250]);
    assert_eq!(frames[1].buffer().get_pixel(0, 0).0, [255, 0, 0, 255]);
}

#[test]
fn states_survive_saving() {
    let mut d = sample::scene(50.0, 50.0, 2);
    d.add_state();
    d.delay = 400;
    let opened = open(save(&d, &preview()).unwrap(), "a.fl.png").unwrap();
    let found = opened.document;
    assert_eq!(
        (found.state_count(), found.state_index(), found.delay),
        (2, 1, 400)
    );
}

#[test]
fn palettes_write_pictures_that_read_back() {
    use flare_model::{Optimize, Transparency};
    let pixels = Pixels {
        width: 5,
        height: 2,
        rgba: [
            [200, 0, 0, 255],
            [0, 200, 0, 255],
            [0, 0, 200, 128],
            [0; 4],
            [9, 9, 9, 255],
        ]
        .repeat(2)
        .concat(),
    };
    let mut options = Optimize {
        colors: 8,
        ..Optimize::default()
    };
    let back = decode(crate::png8(&pixels, &options).unwrap()).unwrap();
    assert_eq!(back.rgba, pixels.rgba, "partial transparency is kept");
    options.transparency = Transparency::Index;
    let back = decode(crate::gif(&pixels, &options).unwrap()).unwrap();
    assert_eq!(&back.rgba[8..12], &[0, 0, 200, 255]);
    assert_eq!(back.rgba[15], 0);
    options.transparency = Transparency::None;
    options.colors = 2;
    let back = decode(crate::png8(&pixels, &options).unwrap()).unwrap();
    assert!(back.rgba.chunks(4).all(|p| p[3] == 255));
}

#[test]
fn paint_over_a_picture_is_saved() {
    let mut pixels = flare_model::Raster::new(4, 4);
    pixels.update(1, 1, 2, 2, |_, _, p| p.copy_from_slice(&[0, 9, 0, 255]));
    let mut document = Document::new(10.0, 10.0);
    let spec = flare_model::PaintLayer::new(Rect::new(0.0, 0.0, 4.0, 4.0), pixels);
    let layer = document.layers[0].id;
    let mut node = document.new_node("Picture", Content::layer(Vec::new()));
    node.paint = Some(spec);
    let id = node.id;
    document.insert(Some(layer), None, std::sync::Arc::new(node));
    let back = open(save(&document, &preview()).unwrap(), "a.fl.png").unwrap();
    let paint = back.document.node(id).unwrap().paint.clone().unwrap();
    assert_eq!(paint.pixels.get(1, 1), [0, 9, 0, 255]);
}

#[test]
fn a_button_becomes_a_rollover_in_html() {
    use flare_edit::{Command, Modifiers, Session, Tool};
    use flare_model::kurbo::Point;
    let mut s = Session::new(Document::new(60.0, 40.0));
    s.set_tool(Tool::Rect);
    let mods = Modifiers::default();
    s.pointer_down(Point::new(10.0, 10.0), mods, 1.0);
    s.pointer_move(Point::new(40.0, 30.0), mods, 1.0);
    s.pointer_up(Point::new(40.0, 30.0), mods, 1.0);
    s.run(Command::MakeButton { name: "Go".into() });
    s.run(Command::SetButton {
        link: Some("https://example.com".into()),
        alt: None,
        target: Some("_blank".into()),
    });
    let mut drawn = 0;
    let files = crate::prototype(s.document(), |page| {
        drawn += 1;
        Ok(Pixels {
            width: page.width as u32,
            height: page.height as u32,
            rgba: vec![0; (page.width * page.height) as usize * 4],
        })
    })
    .unwrap();
    let names: Vec<&str> = files.iter().map(|f| f.0.as_str()).collect();
    for name in [
        "index.html",
        "index-button1-up.png",
        "index-button1-over.png",
        "index-button1-down.png",
    ] {
        assert!(names.contains(&name), "{name} in {names:?}");
    }
    let html = files.iter().find(|f| f.0 == "index.html").unwrap();
    let html = String::from_utf8(html.1.clone()).unwrap();
    assert!(html.contains("class=\"roll\" href=\"https://example.com\""));
    assert!(html.contains("target=\"_blank\""));
}

#[test]
fn saving_again_reuses_only_unchanged_bitmaps() {
    use flare_model::Raster;
    let mut document = drawing();
    let mut pixels = Raster::new(200, 200);
    pixels.update(0, 0, 200, 200, |x, _, p| {
        p.copy_from_slice(&[x as u8, 0, 0, 255])
    });
    let node = document.new_node(
        "Bitmap",
        Content::Bitmap {
            width: 200,
            height: 200,
            pixels: pixels.clone(),
        },
    );
    let id = node.id;
    let layer = document.layers[0].id;
    document.insert(Some(layer), None, Arc::new(node));

    let mut encoded = Encoded::default();
    let first = save_with(&document, &preview(), &mut encoded).unwrap();
    assert_eq!(first, save(&document, &preview()).unwrap());
    assert_eq!(
        first,
        save_with(&document, &preview(), &mut encoded).unwrap()
    );

    pixels.update(0, 0, 4, 4, |_, _, p| p.copy_from_slice(&[0, 255, 0, 255]));
    document.set_bitmap(id, pixels);
    let changed = save_with(&document, &preview(), &mut encoded).unwrap();
    assert_eq!(changed, save(&document, &preview()).unwrap());
    assert_ne!(changed, first);
}

#[test]
fn an_animated_png_holds_every_frame() -> Result<(), Box<dyn std::error::Error>> {
    let frame = |value| Pixels {
        width: 2,
        height: 2,
        rgba: vec![value; 16],
    };
    let frames = [(frame(10), 100), (frame(200), 300)];
    let bytes = animation_png(&frames, &Optimize::default())?;
    let reader = ::png::Decoder::new(std::io::Cursor::new(&bytes)).read_info()?;
    let control = reader.info().animation_control.ok_or("not animated")?;
    assert_eq!((control.num_frames, control.num_plays), (2, 0));
    Ok(())
}
