use crate::{Command, Modifiers, Session, Tool};
use flare_model::kurbo::{Point, Rect};
use flare_model::{Content, Document, Geometry, NodeId};

const NONE: Modifiers = Modifiers {
    shift: false,
    alt: false,
    locked: false,
};

fn session() -> Session {
    let mut s = Session::new(Document::new(400.0, 300.0));
    s.settings.snap = false;
    s
}

fn drag(s: &mut Session, from: (f64, f64), to: (f64, f64)) {
    s.pointer_down(from.into(), NONE, 1.0);
    s.pointer_move(to.into(), NONE, 1.0);
    s.pointer_up(to.into(), NONE, 1.0);
}

fn draw(s: &mut Session, tool: Tool, from: (f64, f64), to: (f64, f64)) -> NodeId {
    s.set_tool(tool);
    drag(s, from, to);
    s.selection()[0]
}

fn bounds(s: &Session, id: NodeId) -> Rect {
    s.document().world_bounds(id).unwrap()
}

fn geometry(s: &Session, id: NodeId) -> Geometry {
    match &s.document().node(id).unwrap().content {
        Content::Shape { geometry, .. } => geometry.clone(),
        _ => unreachable!("not a shape"),
    }
}

#[test]
fn draws_moves_and_undoes() {
    let mut s = session();
    let id = draw(&mut s, Tool::Rect, (10.0, 20.0), (60.0, 50.0));
    assert_eq!(bounds(&s, id), Rect::new(10.0, 20.0, 60.0, 50.0));
    s.set_tool(Tool::Select);
    drag(&mut s, (30.0, 35.0), (50.0, 45.0));
    assert_eq!(bounds(&s, id), Rect::new(30.0, 30.0, 80.0, 60.0));
    s.undo();
    assert_eq!(bounds(&s, id), Rect::new(10.0, 20.0, 60.0, 50.0));
    s.undo();
    assert!(s.document().node(id).is_none());
    s.redo();
    s.redo();
    assert_eq!(bounds(&s, id), Rect::new(30.0, 30.0, 80.0, 60.0));
}

#[test]
fn a_click_with_a_shape_tool_draws_nothing() {
    let mut s = session();
    s.set_tool(Tool::Ellipse);
    drag(&mut s, (10.0, 10.0), (10.5, 10.0));
    assert!(s.document().layers[0].children().is_empty());
    assert_eq!(s.revision(), 0);
}

#[test]
fn resizing_by_a_handle_keeps_the_corner_radius() {
    let mut s = session();
    let id = draw(&mut s, Tool::Rect, (100.0, 100.0), (200.0, 160.0));
    s.run(Command::SetRadius { value: 8.0 });
    s.set_tool(Tool::Select);
    drag(&mut s, (200.0, 160.0), (300.0, 220.0));
    assert_eq!(
        geometry(&s, id),
        Geometry::Rect {
            width: 200.0,
            height: 120.0,
            radius: 8.0
        }
    );
    let close = |a: Rect, b: Rect| {
        (a.origin() - b.origin()).hypot() + (a.size().to_vec2() - b.size().to_vec2()).hypot() < 1e-6
    };
    assert!(close(bounds(&s, id), Rect::new(100.0, 100.0, 300.0, 220.0)));
    // Past the opposite side the shape mirrors and stays where it was dragged.
    drag(&mut s, (100.0, 160.0), (400.0, 160.0));
    assert!(
        close(bounds(&s, id), Rect::new(300.0, 100.0, 400.0, 220.0)),
        "{:?}",
        bounds(&s, id)
    );
}

#[test]
fn exact_values_apply() {
    let mut s = session();
    let id = draw(&mut s, Tool::Rect, (10.0, 10.0), (50.0, 30.0));
    s.run(Command::SetX { value: 100.0 });
    s.run(Command::SetWidth { value: 80.0 });
    assert_eq!(bounds(&s, id), Rect::new(100.0, 10.0, 180.0, 30.0));
    s.run(Command::SetAngle { value: 90.0 });
    let b = bounds(&s, id);
    assert!((b.width() - 20.0).abs() < 1e-6 && (b.height() - 80.0).abs() < 1e-6);
    let info = s.state().selection.unwrap();
    assert!((info.angle - 90.0).abs() < 1e-6 && (info.width - 80.0).abs() < 1e-6);
}

#[test]
fn groups_and_ungroups_without_moving_anything() {
    let mut s = session();
    let a = draw(&mut s, Tool::Rect, (0.0, 0.0), (10.0, 10.0));
    let b = draw(&mut s, Tool::Ellipse, (20.0, 0.0), (40.0, 10.0));
    s.set_tool(Tool::Select);
    s.run(Command::SelectAll);
    s.run(Command::Group);
    let group = s.selection()[0];
    assert_eq!(bounds(&s, group), Rect::new(0.0, 0.0, 40.0, 10.0));
    s.run(Command::SetX { value: 100.0 });
    s.run(Command::Ungroup);
    assert_eq!(bounds(&s, a), Rect::new(100.0, 0.0, 110.0, 10.0));
    assert_eq!(bounds(&s, b), Rect::new(120.0, 0.0, 140.0, 10.0));
}

#[test]
fn double_click_edits_inside_a_group() {
    let mut s = session();
    let a = draw(&mut s, Tool::Rect, (0.0, 0.0), (10.0, 10.0));
    draw(&mut s, Tool::Rect, (20.0, 0.0), (30.0, 10.0));
    s.set_tool(Tool::Select);
    s.run(Command::SelectAll);
    s.run(Command::Group);
    s.run(Command::Deselect);
    s.double_click(Point::new(5.0, 5.0), 1.0);
    assert_eq!(s.selection(), [a]);
    s.run(Command::Delete);
    assert!(s.document().node(a).is_none());
}

#[test]
fn aligns_distributes_and_orders() {
    let mut s = session();
    let a = draw(&mut s, Tool::Rect, (0.0, 0.0), (10.0, 10.0));
    let b = draw(&mut s, Tool::Rect, (20.0, 40.0), (30.0, 50.0));
    let c = draw(&mut s, Tool::Rect, (90.0, 80.0), (100.0, 90.0));
    s.set_tool(Tool::Select);
    s.run(Command::SelectAll);
    s.run(Command::Distribute { vertical: false });
    assert_eq!(bounds(&s, b).x0, 45.0);
    s.run(Command::Align {
        to: crate::Align::Top,
    });
    assert!([a, b, c].iter().all(|&id| bounds(&s, id).y0 == 0.0));
    s.run(Command::Select { id: a, add: false });
    s.run(Command::Arrange {
        to: crate::Arrange::Front,
    });
    let order: Vec<_> = s.document().layers[0]
        .children()
        .iter()
        .map(|n| n.id)
        .collect();
    assert_eq!(order, [b, c, a]);
}

#[test]
fn the_pen_builds_a_closed_path() {
    let mut s = session();
    s.set_tool(Tool::Pen);
    drag(&mut s, (10.0, 10.0), (10.0, 10.0));
    drag(&mut s, (60.0, 10.0), (80.0, 30.0));
    drag(&mut s, (30.0, 60.0), (30.0, 60.0));
    drag(&mut s, (10.0, 10.0), (10.0, 10.0));
    let id = s.selection()[0];
    let Geometry::Path { path } = geometry(&s, id) else {
        unreachable!("not a path")
    };
    assert!(path.subpaths[0].closed);
    assert_eq!(path.subpaths[0].anchors.len(), 3);
    assert!(path.subpaths[0].anchors[1].smooth);
}

#[test]
fn points_can_be_added_moved_and_removed() {
    let mut s = session();
    let id = draw(&mut s, Tool::Rect, (0.0, 0.0), (100.0, 100.0));
    s.set_tool(Tool::Points);
    // Press on the top edge adds a point; dragging it moves it.
    drag(&mut s, (50.0, 0.0), (50.0, -20.0));
    assert_eq!(bounds(&s, id), Rect::new(0.0, -20.0, 100.0, 100.0));
    s.run(Command::Delete);
    assert_eq!(bounds(&s, id), Rect::new(0.0, 0.0, 100.0, 100.0));
}

#[test]
fn freehand_becomes_a_path_with_few_points() {
    let mut s = session();
    s.set_tool(Tool::Pencil);
    s.pointer_down(Point::new(0.0, 0.0), NONE, 1.0);
    for i in 1..=100 {
        let x = f64::from(i) * 3.0;
        s.pointer_move(Point::new(x, (x / 40.0).sin() * 40.0), NONE, 1.0);
    }
    s.pointer_up(Point::new(300.0, (7.5f64).sin() * 40.0), NONE, 1.0);
    let Geometry::Path { path } = geometry(&s, s.selection()[0]) else {
        unreachable!("not a path")
    };
    let n = path.subpaths[0].anchors.len();
    assert!((4..30).contains(&n), "{n} anchors");
}

#[test]
fn moving_snaps_to_other_objects() {
    let mut s = session();
    draw(&mut s, Tool::Rect, (100.0, 100.0), (150.0, 150.0));
    let b = draw(&mut s, Tool::Rect, (10.0, 10.0), (40.0, 40.0));
    s.settings.snap = true;
    s.set_tool(Tool::Select);
    drag(&mut s, (25.0, 25.0), (116.0, 225.0));
    assert_eq!(bounds(&s, b).x0, 100.0);
}

#[test]
fn layers_hide_lock_and_reorder() {
    let mut s = session();
    let first = s.document().layers[0].id;
    let a = draw(&mut s, Tool::Rect, (0.0, 0.0), (10.0, 10.0));
    s.run(Command::AddLayer);
    let second = s.document().layers[1].id;
    s.run(Command::MoveNode {
        id: a,
        parent: Some(second),
        index: 0,
    });
    assert_eq!(s.document().parent_of(a), Some(second));
    s.run(Command::SetLocked {
        id: second,
        value: true,
    });
    s.set_tool(Tool::Select);
    drag(&mut s, (5.0, 5.0), (50.0, 50.0));
    assert_eq!(bounds(&s, a), Rect::new(0.0, 0.0, 10.0, 10.0));
    s.run(Command::MoveNode {
        id: second,
        parent: None,
        index: 0,
    });
    assert_eq!(s.document().layers[1].id, first);
}

#[test]
fn copy_and_paste_between_places() {
    let mut s = session();
    draw(&mut s, Tool::Rect, (0.0, 0.0), (10.0, 10.0));
    s.run(Command::Copy);
    s.run(Command::Paste);
    assert_eq!(s.document().layers[0].children().len(), 2);
}

#[test]
fn commands_are_readable_from_the_interface() {
    let command: Command = serde_json::from_str(r#"{"cmd":"setText","lineHeight":1.5}"#).unwrap();
    assert!(matches!(
        command,
        Command::SetText {
            kerning: None,
            leading: None,
            vertical: None,
            smoothing: None,
            line_height: Some(_),
            id: None,
            ..
        }
    ));
    serde_json::from_str::<Command>(r#"{"cmd":"setFill","paint":null}"#).unwrap();
}

#[test]
fn a_new_text_is_one_undo_step_and_an_empty_one_leaves_nothing() {
    let mut s = session();
    let typed = |s: &mut Session, words: &str, at: (f64, f64)| {
        s.set_tool(Tool::Text);
        drag(s, at, at);
        let id = s.state().edit_text.unwrap().id;
        s.run(Command::SetText {
            kerning: None,
            leading: None,
            vertical: None,
            smoothing: None,
            id: Some(id),
            text: Some(words.into()),
            font: None,
            weight: None,
            italic: None,
            size: None,
            line_height: None,
            spacing: None,
            align: None,
            underline: None,
        });
        id
    };
    let id = typed(&mut s, "Hello", (50.0, 50.0));
    assert_eq!(s.history.labels(), (vec!["Add text".to_string()], 1));
    s.undo();
    assert!(s.document().node(id).is_none());
    assert!(s.document().layers[0].children().is_empty());
    s.redo();
    let id = typed(&mut s, "", (200.0, 200.0));
    assert!(s.document().node(id).is_none());
    assert_eq!(s.history.labels().1, 1);
}

#[test]
fn combined_shapes_stay_editable() {
    let mut s = session();
    let a = draw(&mut s, Tool::Rect, (0.0, 0.0), (100.0, 100.0));
    let b = draw(&mut s, Tool::Rect, (50.0, 50.0), (150.0, 150.0));
    s.set_tool(Tool::Select);
    s.run(Command::SelectAll);
    s.run(Command::Combine {
        op: flare_model::BoolOp::Union,
    });
    let union = s.selection()[0];
    assert_eq!(bounds(&s, union), Rect::new(0.0, 0.0, 150.0, 150.0));
    // Moving an original inside changes the result.
    s.run(Command::Select { id: b, add: false });
    s.run(Command::SetX { value: 300.0 });
    assert!((bounds(&s, union).x1 - 400.0).abs() < 1e-6);
    s.undo();
    assert!((bounds(&s, union).x1 - 150.0).abs() < 1e-6);
    s.run(Command::Select {
        id: union,
        add: false,
    });
    s.run(Command::Ungroup);
    assert_eq!(s.selection(), [a, b]);
}

#[test]
fn outlining_a_stroke_and_converting_to_paths() {
    let mut s = session();
    let line = draw(&mut s, Tool::Line, (10.0, 10.0), (110.0, 10.0));
    s.run(Command::OutlineStroke);
    let outline = s.selection()[0];
    assert!(s.document().node(line).is_none());
    let b = bounds(&s, outline);
    assert!((b.height() - 2.0).abs() < 0.1 && b.width() > 101.0, "{b:?}");
    let circle = draw(&mut s, Tool::Ellipse, (0.0, 100.0), (50.0, 150.0));
    s.convert_to_paths(&mut flare_render::NoText);
    assert!(matches!(geometry(&s, circle), Geometry::Path { .. }));
}

#[test]
fn each_page_keeps_its_own_objects() {
    let mut s = session();
    let a = draw(&mut s, Tool::Rect, (0.0, 0.0), (10.0, 10.0));
    s.run(Command::AddPage);
    assert!(s.document().node(a).is_none());
    let b = draw(&mut s, Tool::Rect, (0.0, 0.0), (20.0, 20.0));
    s.run(Command::GoToPage { index: 0 });
    assert!(s.document().node(a).is_some() && s.selection().is_empty());
    // Undo goes back to where the undone change was made.
    s.undo();
    assert!(s.document().node(b).is_none());
    assert_eq!(s.document().page_index(), 1);
    s.undo();
    assert_eq!(s.document().page_count(), 1);
    assert!(s.document().node(a).is_some());
}

#[test]
fn symbols_are_made_placed_edited_and_broken_apart() {
    let mut s = session();
    let a = draw(&mut s, Tool::Rect, (20.0, 30.0), (40.0, 50.0));
    s.set_tool(Tool::Select);
    s.run(Command::MakeSymbol { name: "Box".into() });
    let first = s.selection()[0];
    assert_eq!(bounds(&s, first), Rect::new(20.0, 30.0, 40.0, 50.0));
    let symbol = s.document().symbols()[0].0;
    s.run(Command::PlaceSymbol { symbol });
    let second = s.selection()[0];
    // Double click opens the symbol; changing it changes both instances.
    s.double_click(s.document().world_bounds(first).unwrap().center(), 1.0);
    assert_eq!(s.document().symbol, Some(symbol));
    s.run(Command::Select { id: a, add: false });
    s.run(Command::SetWidth { value: 100.0 });
    s.run(Command::GoToPage { index: 0 });
    assert_eq!(bounds(&s, first).width(), 100.0);
    assert_eq!(bounds(&s, second).width(), 100.0);
    s.run(Command::Select {
        id: second,
        add: false,
    });
    s.run(Command::Ungroup);
    assert!(matches!(
        s.document().node(s.selection()[0]).unwrap().content,
        Content::Group { .. }
    ));
    assert_eq!(bounds(&s, s.selection()[0]).width(), 100.0);
}

#[test]
fn a_mask_hides_what_is_outside_it_in_one_step() {
    let mut s = session();
    draw(&mut s, Tool::Rect, (0.0, 0.0), (100.0, 100.0));
    draw(&mut s, Tool::Ellipse, (0.0, 0.0), (50.0, 50.0));
    s.set_tool(Tool::Select);
    s.run(Command::SelectAll);
    let steps = s.history.labels().1;
    s.run(Command::MakeMask);
    assert_eq!(s.history.labels().1, steps + 1);
    let group = s.selection()[0];
    assert_eq!(bounds(&s, group), Rect::new(0.0, 0.0, 50.0, 50.0));
    assert_eq!(s.document().hit(Point::new(75.0, 75.0), 1.0, None), None);
    s.run(Command::Ungroup);
    assert_eq!(s.selection().len(), 2);
}

#[test]
fn the_knife_cuts_shapes_and_lines() {
    let mut s = session();
    let square = draw(&mut s, Tool::Rect, (0.0, 0.0), (100.0, 100.0));
    s.set_tool(Tool::Knife);
    drag(&mut s, (50.0, -20.0), (50.0, 120.0));
    assert!(s.document().node(square).is_none());
    let halves: Vec<Rect> = s
        .selection()
        .to_vec()
        .iter()
        .map(|&id| bounds(&s, id))
        .collect();
    assert_eq!(halves.len(), 2);
    assert!(
        halves
            .iter()
            .all(|h| (h.width() - 50.0).abs() < 1e-3 && (h.height() - 100.0).abs() < 1e-3),
        "{halves:?}"
    );
    s.undo();
    assert!(s.document().node(square).is_some());
    s.run(Command::Delete);
    s.run(Command::SelectAll);
    s.run(Command::Delete);
    draw(&mut s, Tool::Line, (0.0, 200.0), (100.0, 200.0));
    s.run(Command::Deselect);
    s.set_tool(Tool::Knife);
    drag(&mut s, (30.0, 180.0), (30.0, 220.0));
    assert_eq!(s.selection().len(), 2);
    // Joining puts the two pieces back into one path.
    s.run(Command::Join);
    let Geometry::Path { path } = geometry(&s, s.selection()[0]) else {
        unreachable!("not a path")
    };
    assert_eq!(path.subpaths[0].anchors.len(), 3);
    assert_eq!(
        bounds(&s, s.selection()[0]),
        Rect::new(0.0, 200.0, 100.0, 200.0)
    );
}

#[test]
fn skew_slants_and_moving_shows_distances() {
    let mut s = session();
    let id = draw(&mut s, Tool::Rect, (100.0, 100.0), (200.0, 200.0));
    s.run(Command::Skew { x: 45.0, y: 0.0 });
    assert!((bounds(&s, id).width() - 200.0).abs() < 1e-6);
    s.undo();
    s.set_tool(Tool::Select);
    s.pointer_down(Point::new(150.0, 150.0), NONE, 1.0);
    s.pointer_move(Point::new(160.0, 150.0), NONE, 1.0);
    let gaps: Vec<f64> = s.state().measures.iter().map(|m| m.value).collect();
    assert_eq!(gaps, [110.0, 190.0, 100.0, 100.0]);
}

fn alpha(s: &Session, id: NodeId, x: u32, y: u32) -> u8 {
    s.raster(id).unwrap().get(x, y)[3]
}

#[test]
fn painting_erasing_and_undo() {
    let mut s = session();
    s.set_tool(Tool::Paint);
    drag(&mut s, (50.0, 50.0), (150.0, 50.0));
    let id = s.selection()[0];
    assert_eq!((alpha(&s, id, 100, 50), alpha(&s, id, 100, 100)), (255, 0));
    s.set_tool(Tool::Eraser);
    drag(&mut s, (100.0, 30.0), (100.0, 70.0));
    assert_eq!((alpha(&s, id, 100, 50), alpha(&s, id, 60, 50)), (0, 255));
    s.undo();
    assert_eq!(alpha(&s, id, 100, 50), 255);
    s.undo();
    assert!(
        s.document().node(id).is_none(),
        "the first stroke also made the bitmap"
    );
    assert_eq!(s.history.labels().0, ["Paint", "Erase"]);
}

#[test]
fn pixel_selections_limit_painting_filling_and_clearing() {
    let mut s = session();
    s.run(Command::NewBitmap);
    let id = s.selection()[0];
    s.set_tool(Tool::Marquee);
    drag(&mut s, (10.0, 10.0), (60.0, 60.0));
    s.set_tool(Tool::Bucket);
    drag(&mut s, (30.0, 30.0), (30.0, 30.0));
    assert_eq!((alpha(&s, id, 30, 30), alpha(&s, id, 80, 30)), (255, 0));
    // The wand finds the clear area around the square; together with the square, all of it.
    s.run(Command::ClearPixelSelection);
    s.set_tool(Tool::Wand);
    drag(&mut s, (80.0, 80.0), (80.0, 80.0));
    s.set_tool(Tool::Bucket);
    drag(&mut s, (80.0, 80.0), (80.0, 80.0));
    assert_eq!(alpha(&s, id, 200, 200), 255);
    s.run(Command::ClearPixelSelection);
    s.set_tool(Tool::Lasso);
    s.pointer_down(Point::new(100.0, 100.0), NONE, 1.0);
    for p in [(200.0, 100.0), (200.0, 200.0), (100.0, 200.0)] {
        s.pointer_move(p.into(), NONE, 1.0);
    }
    s.pointer_up(Point::new(100.0, 200.0), NONE, 1.0);
    s.run(Command::Feather { radius: 4.0 });
    s.run(Command::Delete);
    assert!(s.document().node(id).is_some(), "only the pixels go");
    assert_eq!(alpha(&s, id, 150, 150), 0);
    let edge = alpha(&s, id, 100, 150);
    assert!(edge > 60 && edge < 200, "soft edge: {edge}");
}

#[test]
fn text_goes_onto_a_path_and_comes_off_again() {
    let mut s = session();
    s.set_tool(Tool::Text);
    drag(&mut s, (20.0, 20.0), (20.0, 20.0));
    let text = s.state().edit_text.unwrap().id;
    s.run(Command::SetText {
        kerning: None,
        leading: None,
        vertical: None,
        smoothing: None,
        id: Some(text),
        text: Some("Round".into()),
        font: None,
        weight: None,
        italic: None,
        size: None,
        line_height: None,
        spacing: None,
        align: None,
        underline: None,
    });
    let circle = draw(&mut s, Tool::Ellipse, (100.0, 100.0), (200.0, 200.0));
    s.set_tool(Tool::Select);
    s.run(Command::SelectAll);
    s.run(Command::AttachText);
    assert_eq!(s.selection(), [text]);
    assert!(s.document().node(circle).is_none());
    // The box now surrounds the path.
    assert!(bounds(&s, text).contains(Point::new(150.0, 150.0)));
    s.run(Command::DetachText);
    let back = bounds(&s, s.selection()[1]);
    assert!(
        (back.x0 - 100.0).abs() < 0.1 && (back.width() - 100.0).abs() < 0.1,
        "{back:?}"
    );
}

#[test]
fn moving_snaps_to_equal_spacing() {
    let mut s = session();
    draw(&mut s, Tool::Rect, (10.0, 100.0), (30.0, 120.0));
    draw(&mut s, Tool::Rect, (130.0, 100.0), (150.0, 120.0));
    let c = draw(&mut s, Tool::Rect, (200.0, 200.0), (220.0, 220.0));
    s.settings.snap = true;
    s.set_tool(Tool::Select);
    // Halfway between the two: both gaps are 40.
    drag(&mut s, (210.0, 210.0), (83.0, 110.0));
    assert_eq!(bounds(&s, c).x0, 70.0);
    // Past the end, repeating the gap of 100 between the first two.
    s.settings.snap = false;
    drag(&mut s, (80.0, 110.0), (80.0, 250.0));
    s.run(Command::Delete);
    let d = draw(&mut s, Tool::Rect, (300.0, 200.0), (320.0, 220.0));
    s.settings.snap = true;
    s.set_tool(Tool::Select);
    drag(&mut s, (310.0, 210.0), (263.0, 110.0));
    assert_eq!(bounds(&s, d).x0, 250.0);
}

#[test]
fn painting_a_mask_hides_parts_and_leaves_the_object_alone() {
    let mut s = session();
    let id = draw(&mut s, Tool::Rect, (10.0, 10.0), (110.0, 110.0));
    s.run(Command::AddMask);
    let hidden = |s: &Session, x: u32, y: u32| {
        let mask = s.document().node(id).unwrap().mask.as_ref().unwrap();
        let at = mask.area.origin();
        mask.pixels
            .get((f64::from(x) - at.x) as u32, (f64::from(y) - at.y) as u32)[3]
    };
    assert_eq!(hidden(&s, 50, 50), 0);
    s.set_tool(Tool::Eraser);
    drag(&mut s, (60.0, 60.0), (60.0, 61.0));
    assert_eq!(hidden(&s, 50, 50), 255);
    s.set_tool(Tool::Paint);
    drag(&mut s, (60.0, 60.0), (60.0, 61.0));
    assert_eq!(hidden(&s, 50, 50), 0);
    s.run(Command::Undo);
    assert_eq!(hidden(&s, 50, 50), 255);
    s.run(Command::RemoveMask);
    assert!(s.document().node(id).unwrap().mask.is_none());
    assert_eq!(bounds(&s, id).x0, 10.0);
}

#[test]
fn reshape_pushes_the_outline_near_the_pointer_only() {
    let mut s = session();
    let id = draw(&mut s, Tool::Rect, (50.0, 100.0), (250.0, 200.0));
    s.set_tool(Tool::Reshape);
    drag(&mut s, (150.0, 100.0), (150.0, 70.0));
    let b = bounds(&s, id);
    assert!((b.y0 - 70.0).abs() < 1.0, "top pulled up: {b:?}");
    assert_eq!((b.x0, b.y1, b.x1), (50.0, 200.0, 250.0));
    s.run(Command::Undo);
    assert_eq!(bounds(&s, id).y0, 100.0);
}

#[test]
fn distort_moves_one_corner_at_a_time() {
    let mut s = session();
    let id = draw(&mut s, Tool::Rect, (100.0, 100.0), (200.0, 200.0));
    s.set_tool(Tool::Distort);
    drag(&mut s, (100.0, 100.0), (130.0, 100.0));
    drag(&mut s, (200.0, 100.0), (180.0, 90.0));
    let b = bounds(&s, id);
    assert!((b.x0 - 100.0).abs() < 1e-6 && (b.y0 - 90.0).abs() < 1e-6);
    assert!((b.x1 - 200.0).abs() < 1e-6 && (b.y1 - 200.0).abs() < 1e-6);
    // The top edge runs from the first moved corner to the second.
    let node = s.document().node(id).unwrap();
    let outline = s.document().world_transform(id) * node.outline().unwrap();
    use flare_model::kurbo::Shape as _;
    assert_eq!(outline.winding((110.0, 105.0).into()), 0);
    assert_ne!(outline.winding((150.0, 150.0).into()), 0);
    s.run(Command::Undo);
    s.run(Command::Undo);
    assert_eq!(bounds(&s, id).y0, 100.0);
}

#[test]
fn clone_copies_from_the_picked_point_and_tone_brushes_change_brightness() {
    let mut s = session();
    s.set_tool(Tool::Paint);
    s.run(Command::SetPaint {
        size: Some(20.0),
        hardness: Some(1.0),
        tolerance: None,
        reshape: None,
        retouch: None,
        strength: Some(1.0),
        heal: None,
    });
    drag(&mut s, (50.0, 50.0), (51.0, 50.0));
    let id = s.state().selection.map(|_| s.selection[0]).unwrap();
    let at = |s: &Session, x, y| s.raster(id).unwrap().get(x, y);
    let painted = at(&s, 50, 50);
    assert!(painted[3] == 255 && at(&s, 150, 50)[3] == 0);
    // Option-click the source, then paint 100 to the right of it.
    s.set_tool(Tool::Clone);
    let alt = Modifiers { alt: true, ..NONE };
    s.pointer_down((50.0, 50.0).into(), alt, 1.0);
    s.pointer_up((50.0, 50.0).into(), alt, 1.0);
    drag(&mut s, (150.0, 50.0), (151.0, 50.0));
    assert_eq!(at(&s, 150, 50), painted);
    s.set_tool(Tool::Retouch);
    drag(&mut s, (150.0, 50.0), (151.0, 50.0));
    let lighter = at(&s, 150, 50);
    assert!(lighter[0] > painted[0] && lighter[3] == 255, "{lighter:?}");
    s.run(Command::Undo);
    assert_eq!(at(&s, 150, 50), painted);
}

#[test]
fn canvas_size_keeps_the_anchored_part_in_place() {
    let mut s = session();
    let id = draw(&mut s, Tool::Rect, (10.0, 20.0), (60.0, 50.0));
    s.run(Command::AddGuide {
        vertical: true,
        position: 10.0,
    });
    s.run(Command::AddState);
    let resize = |s: &mut Session, width, height, anchor| {
        s.run(Command::SetCanvas {
            width,
            height,
            anchor: Some(anchor),
            all_pages: false,
            ppi: None,
        });
    };
    let at = |s: &Session| s.document().layers[0].bounds(flare_model::kurbo::Affine::IDENTITY);
    let before = at(&s).unwrap();
    for (anchor, by) in [
        ([0.0, 0.0], (0.0, 0.0)),
        ([0.5, 0.5], (50.0, 20.0)),
        ([1.0, 1.0], (100.0, 40.0)),
    ] {
        resize(&mut s, 500.0, 340.0, anchor);
        assert_eq!(
            at(&s).unwrap(),
            before + flare_model::kurbo::Vec2::from(by),
            "{anchor:?}"
        );
        assert_eq!(s.document().guides[0].position, 10.0 + by.0);
        // The state that is not showing moves too.
        s.run(Command::GoToState { index: 0 });
        assert_eq!(
            bounds(&s, id).origin(),
            Point::new(10.0 + by.0, 20.0 + by.1)
        );
        // Looking at another state is not a step, so one undo takes the resize back.
        s.run(Command::Undo);
        assert_eq!((s.document().width, at(&s).unwrap()), (400.0, before));
    }
}

#[test]
fn canvas_size_can_reach_every_page_and_sets_the_resolution() {
    let mut s = session();
    let id = draw(&mut s, Tool::Rect, (10.0, 20.0), (60.0, 50.0));
    s.run(Command::AddPage);
    s.run(Command::SetCanvas {
        width: 300.0,
        height: 300.0,
        anchor: Some([1.0, 0.0]),
        all_pages: true,
        ppi: Some(300.0),
    });
    assert_eq!(s.state().ppi, 300.0);
    s.run(Command::GoToPage { index: 0 });
    assert_eq!(s.document().width, 300.0);
    assert_eq!(bounds(&s, id).origin(), Point::new(-90.0, 20.0));
}

#[test]
fn image_size_stretches_everything_and_rewrites_line_widths() {
    let mut s = session();
    let ids = [
        draw(&mut s, Tool::Rect, (10.0, 20.0), (60.0, 50.0)),
        draw(&mut s, Tool::Ellipse, (100.0, 40.0), (180.0, 90.0)),
        draw(&mut s, Tool::Star, (200.0, 100.0), (300.0, 200.0)),
        draw(&mut s, Tool::Line, (20.0, 200.0), (120.0, 260.0)),
    ];
    s.set_tool(Tool::Select);
    s.run(Command::SelectAll);
    s.run(Command::SetStrokeWidth { value: 4.0 });
    s.run(Command::Group);
    s.run(Command::Rotate { degrees: 30.0 });
    s.run(Command::AddGuide {
        vertical: false,
        position: 30.0,
    });
    let before = ids.map(|id| bounds(&s, id));
    for (width, height) in [(800.0, 600.0), (800.0, 300.0)] {
        s.run(Command::ImageSize {
            width,
            height,
            all_pages: false,
            ppi: None,
        });
        let (kx, ky) = (width / 400.0, height / 300.0);
        for (id, was) in ids.iter().zip(before) {
            let now = bounds(&s, *id);
            let want = Rect::new(was.x0 * kx, was.y0 * ky, was.x1 * kx, was.y1 * ky);
            // The box of a turned curve is not exactly the stretched box.
            if kx == ky {
                for (a, b) in [(now.x0, want.x0), (now.y0, want.y0), (now.x1, want.x1)] {
                    assert!((a - b).abs() < 1e-6, "{now:?} {want:?}");
                }
            } else {
                assert!((now.center() - want.center()).hypot() < 5.0, "{now:?}");
            }
        }
        assert_eq!(s.document().guides[0].position, 30.0 * ky);
        let stroke = s
            .document()
            .node(ids[3])
            .and_then(|n| n.style()?.stroke.clone());
        assert!((stroke.unwrap().width - 4.0 * (kx * ky).sqrt()).abs() < 1e-9);
        s.run(Command::Undo);
        assert_eq!(s.document().width, 400.0);
    }
}

#[test]
fn the_wand_selects_in_a_placed_picture_and_delete_only_masks_it() {
    let mut s = session();
    // Left half red, right half blue.
    let (w, h) = (40u32, 20u32);
    let rgba: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            if i % w < 20 {
                [255, 0, 0, 255]
            } else {
                [0, 0, 255, 255]
            }
        })
        .collect();
    let mut document = s.document().clone();
    document.images.insert(
        1,
        std::sync::Arc::new(flare_model::ImageAsset {
            bytes: Vec::new(),
            width: w,
            height: h,
            rgba,
        }),
    );
    let mut node = document.new_node(
        "Picture",
        Content::Image {
            image: flare_model::ImageSpec {
                image: 1,
                width: 80.0,
                height: 40.0,
                crop: Rect::new(0.0, 0.0, 40.0, 20.0),
                nine: None,
            },
        },
    );
    node.transform = flare_model::kurbo::Affine::translate((100.0, 100.0));
    let id = node.id;
    let layer = document.layers[0].id;
    document.insert(Some(layer), None, std::sync::Arc::new(node));
    s = Session::new(document);
    s.set_tool(Tool::Wand);
    s.pointer_down((110.0, 110.0).into(), NONE, 1.0);
    s.pointer_up((110.0, 110.0).into(), NONE, 1.0);
    let ants = s.state().ants;
    assert_eq!(ants.len(), 1, "one closed line");
    let xs: Vec<f64> = ants[0].iter().step_by(2).copied().collect();
    assert_eq!(
        (
            xs.iter().copied().fold(f64::MAX, f64::min),
            xs.iter().copied().fold(f64::MIN, f64::max)
        ),
        (100.0, 140.0)
    );
    s.run(Command::Delete);
    let node = s.document().node(id).unwrap();
    assert!(
        matches!(node.content, Content::Image { .. }),
        "still the picture"
    );
    let mask = node.mask.as_ref().unwrap();
    assert_eq!(
        (mask.pixels.get(10, 10)[3], mask.pixels.get(70, 10)[3]),
        (255, 0)
    );
    s.run(Command::Undo);
    assert!(s.document().node(id).unwrap().mask.is_none());
}

#[test]
fn a_hotspot_takes_the_selection_and_keeps_its_link() {
    let mut s = Session::new(flare_model::Document::new(100.0, 100.0));
    s.run(Command::SetTool { tool: Tool::Rect });
    s.pointer_down(Point::new(10.0, 10.0), Modifiers::default(), 1.0);
    s.pointer_move(Point::new(40.0, 30.0), Modifiers::default(), 1.0);
    s.pointer_up(Point::new(40.0, 30.0), Modifiers::default(), 1.0);
    s.run(Command::SliceSelection { hotspot: true });
    s.run(Command::LinkSlice {
        over: None,
        index: 0,
        link: Some(" https://example.com ".into()),
        alt: Some("Home".into()),
        target: None,
        hotspot: None,
    });
    let slice = &s.document().slices[0];
    assert!(slice.hotspot);
    assert_eq!(
        (slice.link.as_str(), slice.alt.as_str()),
        ("https://example.com", "Home")
    );
    assert_eq!(slice.area.width(), 30.0);
}

/// A canvas with one red picture, 40 by 40, at (10, 10).
fn with_picture() -> (Session, flare_model::NodeId) {
    let mut d = flare_model::Document::new(100.0, 100.0);
    let image = d.add_image(flare_model::ImageAsset {
        bytes: Vec::new(),
        width: 40,
        height: 40,
        rgba: [255, 0, 0, 255].repeat(1600),
    });
    let spec = flare_model::ImageSpec {
        image,
        width: 40.0,
        height: 40.0,
        crop: flare_model::kurbo::Rect::new(0.0, 0.0, 40.0, 40.0),
        nine: None,
    };
    let mut node = d.new_node("Picture", flare_model::Content::Image { image: spec });
    node.transform = flare_model::kurbo::Affine::translate((10.0, 10.0));
    let id = node.id;
    let layer = d.layers[0].id;
    d.insert(Some(layer), None, std::sync::Arc::new(node));
    (Session::new(d), id)
}

fn stroke(s: &mut Session, from: (f64, f64), to: (f64, f64)) {
    let mods = Modifiers::default();
    s.pointer_down(Point::from(from), mods, 1.0);
    s.pointer_move(Point::from(to), mods, 1.0);
    s.pointer_up(Point::from(to), mods, 1.0);
}

#[test]
fn painting_and_erasing_leave_the_picture_itself_alone() {
    let (mut s, id) = with_picture();
    let original = s.document().images.clone();
    s.set_tool(Tool::Paint);
    stroke(&mut s, (20.0, 20.0), (30.0, 20.0));
    let node = s.document().node(id).unwrap();
    let paint = node.paint.as_ref().unwrap();
    assert_eq!(paint.pixels.get(15, 10)[3], 255);
    assert_eq!(paint.pixels.get(35, 35)[3], 0);
    s.set_tool(Tool::Eraser);
    stroke(&mut s, (20.0, 40.0), (30.0, 40.0));
    let node = s.document().node(id).unwrap();
    assert!(node.mask.as_ref().unwrap().pixels.get(15, 30)[3] > 200);
    assert_eq!(s.document().images[&1].rgba, original[&1].rgba);
    s.undo();
    s.undo();
    let node = s.document().node(id).unwrap();
    assert!(node.paint.is_none() && node.mask.is_none());
}

#[test]
fn filling_a_picture_paints_over_it() {
    let (mut s, id) = with_picture();
    s.set_tool(Tool::Bucket);
    stroke(&mut s, (20.0, 20.0), (20.0, 20.0));
    let paint = s.document().node(id).unwrap().paint.as_ref().unwrap();
    assert_ne!(paint.pixels.get(5, 5), [0; 4]);
}

#[test]
fn oval_and_polygon_selections() {
    let (mut s, _) = with_picture();
    s.set_tool(Tool::OvalMarquee);
    stroke(&mut s, (10.0, 10.0), (50.0, 50.0));
    let selected = s.pixels.as_ref().unwrap();
    let at = |x: u32, y: u32| selected.mask[(y * 40 + x) as usize];
    assert_eq!((at(20, 20), at(1, 1)), (255, 0));
    s.set_tool(Tool::PolygonLasso);
    for corner in [(12.0, 12.0), (48.0, 12.0), (12.0, 48.0), (12.0, 12.0)] {
        stroke(&mut s, corner, corner);
    }
    let selected = s.pixels.as_ref().unwrap();
    let at = |x: u32, y: u32| selected.mask[(y * 40 + x) as usize];
    assert_eq!((at(5, 5), at(35, 35)), (255, 0));
}

#[test]
fn an_auto_shape_is_drawn_and_reshaped_by_its_handle() {
    let mut s = Session::new(flare_model::Document::new(200.0, 200.0));
    s.set_tool(Tool::AutoShape);
    stroke(&mut s, (10.0, 10.0), (110.0, 70.0));
    let id = s.selection()[0];
    let settings = |s: &Session| match &s.document().node(id).unwrap().content {
        flare_model::Content::Shape {
            geometry: flare_model::Geometry::Auto { p, .. },
            ..
        } => *p,
        _ => [-1.0; 4],
    };
    assert_eq!(settings(&s)[0], 0.35);
    s.set_tool(Tool::Select);
    // The first handle of an arrow sits where its head begins.
    stroke(&mut s, (75.0, 10.0), (60.0, 10.0));
    assert!((settings(&s)[0] - 0.5).abs() < 1e-9);
    s.undo();
    assert_eq!(settings(&s)[0], 0.35);
}

#[test]
fn replace_reaches_every_page_and_undoes_at_once() {
    let mut s = Session::new(flare_model::Document::new(100.0, 100.0));
    let search = |find: &str, replace: &str| flare_model::Search {
        kind: flare_model::SearchKind::Color,
        find: find.into(),
        replace: replace.into(),
        match_case: false,
        whole_word: false,
    };
    let draw = |s: &mut Session| {
        s.set_tool(Tool::Rect);
        stroke(s, (10.0, 10.0), (30.0, 30.0));
    };
    draw(&mut s);
    s.run(Command::AddPage);
    draw(&mut s);
    s.run(Command::ReplaceAll {
        search: search("#4a90e2", "#ff0000"),
        selection_only: false,
    });
    s.run(Command::FindNext {
        search: search("#ff0000", ""),
    });
    assert_eq!(s.selection().len(), 1);
    s.run(Command::GoToPage { index: 0 });
    s.run(Command::FindNext {
        search: search("#ff0000", ""),
    });
    assert_eq!(s.selection().len(), 1, "the first page changed too");
    s.undo();
    s.run(Command::FindNext {
        search: search("#4a90e2", ""),
    });
    assert_eq!(s.selection().len(), 1);
}

#[test]
fn tweening_fills_states_with_the_steps_between() {
    let mut s = Session::new(flare_model::Document::new(200.0, 100.0));
    s.set_tool(Tool::Rect);
    stroke(&mut s, (10.0, 10.0), (30.0, 30.0));
    s.run(Command::MakeSymbol { name: "Dot".into() });
    let first = s.selection()[0];
    s.run(Command::Duplicate);
    let second = s.selection()[0];
    s.run(Command::SetX { value: 110.0 });
    s.run(Command::SetOpacity { value: 0.0 });
    s.run(Command::Select {
        id: first,
        add: true,
    });
    assert_eq!(s.selection(), &[second, first]);
    s.run(Command::Tween {
        steps: 3,
        to_states: true,
    });
    assert_eq!(s.document().state_count(), 5);
    let place = |s: &mut Session, state: usize| {
        s.run(Command::GoToState { index: state });
        let layer = &s.document().layers[0];
        assert_eq!(layer.children().len(), 1);
        let node = &layer.children()[0];
        let x = s.document().world_bounds(node.id).unwrap().x0;
        (x.round(), node.opacity)
    };
    assert_eq!(place(&mut s, 0), (10.0, 1.0));
    assert_eq!(place(&mut s, 2), (60.0, 0.5));
    assert_eq!(place(&mut s, 4), (110.0, 0.0));
    s.undo();
    assert_eq!(s.document().state_count(), 1);
}

#[test]
fn the_selection_box_covers_things_inside_groups() {
    let mut s = session();
    let a = draw(&mut s, Tool::Rect, (10.0, 10.0), (30.0, 30.0));
    let b = draw(&mut s, Tool::Rect, (100.0, 50.0), (140.0, 70.0));
    let c = draw(&mut s, Tool::Rect, (200.0, 200.0), (210.0, 230.0));
    s.run(Command::Select { id: a, add: false });
    s.run(Command::Select { id: b, add: true });
    s.run(Command::Group);
    let group = s.selection()[0];
    s.run(Command::Nudge { dx: 5.0, dy: 7.0 });
    assert_eq!(bounds(&s, a), Rect::new(15.0, 17.0, 35.0, 37.0));
    assert_eq!(bounds(&s, group), Rect::new(15.0, 17.0, 145.0, 77.0));
    // One thing inside a group, and one outside it.
    s.run(Command::Select { id: a, add: false });
    s.run(Command::Select { id: c, add: true });
    assert_eq!(s.selection().len(), 2);
    assert_eq!(
        s.selection_bounds(),
        Some(Rect::new(15.0, 17.0, 210.0, 230.0))
    );
    assert_eq!(s.document().path_to(a).unwrap().len(), 3);
}

#[test]
fn a_colouring_page_is_black_outlines_on_white() {
    use flare_model::{Color, Paint};
    let mut s = session();
    let body = draw(&mut s, Tool::Rect, (10.0, 10.0), (300.0, 200.0));
    let arm = draw(&mut s, Tool::Line, (20.0, 250.0), (200.0, 250.0));
    s.run(Command::SetStroke {
        paint: Some(Paint::solid(Color([200, 100, 50, 255]))),
    });
    s.run(Command::SetStrokeWidth { value: 30.0 });
    s.run(Command::ColoringPage { width: 4.0 });
    let white = Some(Paint::solid(Color::WHITE));
    for id in [body, arm] {
        let style = s.document().node(id).and_then(|n| n.style()).unwrap();
        assert_eq!(style.fill, white);
        let stroke = style.stroke.as_ref().unwrap();
        assert_eq!(
            (stroke.width, &stroke.paint),
            (4.0, &Paint::solid(Color::BLACK))
        );
    }
    assert_eq!(s.document().background, Color::WHITE);
    s.run(Command::Undo);
    let style = s.document().node(body).and_then(|n| n.style()).unwrap();
    assert_ne!(style.fill, white);
}

#[test]
fn recoloring_keeps_shades_and_can_be_reset() {
    use flare_model::{Color, Paint, hsl};
    let mut s = session();
    let fill = |s: &mut Session, color: [u8; 4]| {
        s.run(Command::SetFill {
            paint: Some(Paint::solid(Color(color))),
        });
    };
    let pink = [255, 111, 168, 255];
    let dress = draw(&mut s, Tool::Rect, (10.0, 10.0), (100.0, 100.0));
    fill(&mut s, pink);
    let fold = draw(&mut s, Tool::Rect, (40.0, 40.0), (60.0, 90.0));
    fill(&mut s, [200, 60, 120, 255]);
    let bow = draw(&mut s, Tool::Rect, (200.0, 200.0), (230.0, 220.0));
    fill(&mut s, pink);
    let color = |s: &Session, id| match s.document().node(id).and_then(|n| n.style()) {
        Some(style) => match style.fill {
            Some(Paint::Solid { color }) => color,
            _ => Color::CLEAR,
        },
        None => Color::CLEAR,
    };
    s.run(Command::SelectAll);
    assert_eq!(s.colors(), vec![Color(pink)]);
    let blue = Color([60, 130, 230, 255]);

    // One item only: the dress and the fold on it, not the bow elsewhere.
    s.run(Command::RecolorAt {
        x: 20.0,
        y: 20.0,
        to: blue,
    });
    assert_eq!(color(&s, dress), blue);
    assert!(hsl(color(&s, fold)).l < hsl(blue).l);
    assert_eq!(color(&s, bow), Color(pink));

    s.run(Command::ResetColors);
    assert_eq!(color(&s, dress), Color(pink));
    s.run(Command::Recolor {
        from: Color(pink),
        to: blue,
    });
    assert_eq!(color(&s, bow), blue);
    s.run(Command::RemoveColors);
    assert_eq!(color(&s, dress), Color::WHITE);
    s.run(Command::ResetColors);
    assert_eq!(color(&s, dress), Color(pink));
}

#[test]
fn alt_pressed_during_a_drag_moves_a_copy() {
    let mut s = session();
    let first = draw(&mut s, Tool::Rect, (10.0, 10.0), (60.0, 60.0));
    s.set_tool(Tool::Select);
    let alt = Modifiers { alt: true, ..NONE };
    s.pointer_down((30.0, 30.0).into(), NONE, 1.0);
    s.pointer_move((80.0, 30.0).into(), NONE, 1.0);
    s.pointer_move((200.0, 30.0).into(), alt, 1.0);
    s.pointer_move((210.0, 30.0).into(), alt, 1.0);
    s.pointer_up((210.0, 30.0).into(), alt, 1.0);
    let copy = s.selection()[0];
    assert_ne!(copy, first);
    assert_eq!(bounds(&s, first).x0, 10.0);
    assert_eq!(bounds(&s, copy).x0, 190.0);
    s.run(Command::Undo);
    assert!(s.document().node(copy).is_none());
}

#[test]
fn a_size_can_be_given_as_both_sides_at_once() {
    let mut s = session();
    let id = draw(&mut s, Tool::Rect, (10.0, 10.0), (110.0, 60.0));
    s.run(Command::SetSize {
        width: 200.0,
        height: 100.0,
    });
    let b = bounds(&s, id);
    assert_eq!((b.width(), b.height()), (200.0, 100.0));
}

#[test]
fn a_motion_makes_frames_and_a_second_piece_shares_them() {
    use crate::Motion;
    let mut s = session();
    let first = draw(&mut s, Tool::Rect, (100.0, 100.0), (150.0, 150.0));
    let second = draw(&mut s, Tool::Rect, (200.0, 100.0), (250.0, 150.0));
    s.set_tool(Tool::Select);
    s.selection = vec![first];
    s.run(Command::Animate {
        motion: Motion::Bounce,
    });
    assert_eq!(s.document().state_count(), 12);
    assert_eq!(s.selection(), [first]);
    s.run(Command::GoToState { index: 6 });
    let ys: Vec<f64> = s.document().layers[0]
        .children()
        .iter()
        .map(|n| s.document().world_bounds(n.id).unwrap().y0)
        .collect();
    assert!(
        (ys[0] - 80.0).abs() < 1e-6 && (ys[1] - 100.0).abs() < 1e-6,
        "{ys:?}"
    );
    s.run(Command::GoToState { index: 0 });
    s.selection = vec![second];
    s.run(Command::Animate {
        motion: Motion::FlyIn,
    });
    assert_eq!(s.document().state_count(), 12);
    assert!(s.document().world_bounds(second).unwrap().x1 <= 0.5);
    s.run(Command::Undo);
    s.run(Command::Undo);
    assert_eq!(s.document().state_count(), 1);
}

#[test]
fn locked_proportions_hold_when_a_handle_is_dragged() {
    let mut s = session();
    let id = draw(&mut s, Tool::Rect, (100.0, 100.0), (200.0, 150.0));
    s.set_tool(Tool::Select);
    let locked = Modifiers {
        locked: true,
        ..NONE
    };
    // A corner, then a side.
    for (from, to) in [
        ((200.0, 150.0), (300.0, 160.0)),
        ((300.0, 150.0), (350.0, 150.0)),
    ] {
        s.pointer_down(from.into(), locked, 1.0);
        s.pointer_move(to.into(), locked, 1.0);
        s.pointer_up(to.into(), locked, 1.0);
        let b = bounds(&s, id);
        assert!((b.width() / b.height() - 2.0).abs() < 1e-6, "{b:?}");
        assert!(b.width() > 150.0, "{b:?}");
    }
}

#[test]
fn a_page_grid_divides_the_page_and_undoes_in_one_step() {
    let mut s = session();
    let grid = |columns, rows, margin, gap| Command::PageGrid {
        columns,
        rows,
        margin,
        gap,
        keep: false,
    };
    let at = |s: &Session, vertical: bool| -> Vec<f64> {
        let guides = s.document().guides.iter();
        guides
            .filter(|g| g.vertical == vertical)
            .map(|g| g.position)
            .collect()
    };
    // 400 by 300: two columns inside a margin of 20, 10 apart.
    s.run(grid(2, 1, 20.0, 10.0));
    assert_eq!(at(&s, true), [20.0, 195.0, 205.0, 380.0]);
    assert_eq!(at(&s, false), [20.0, 280.0]);
    // Without a margin or gap only the lines between are wanted, each once.
    s.run(grid(3, 0, 0.0, 0.0));
    assert_eq!(at(&s, true), [133.0, 267.0]);
    assert!(at(&s, false).is_empty());
    s.run(Command::Undo);
    assert_eq!(at(&s, true).len(), 4);
}

#[test]
fn one_of_several_selected_items_can_be_resized_by_its_own_corner() {
    let mut s = session();
    let a = draw(&mut s, Tool::Rect, (10.0, 10.0), (110.0, 110.0));
    let b = draw(&mut s, Tool::Rect, (200.0, 100.0), (300.0, 200.0));
    s.set_tool(Tool::Select);
    s.run(Command::SelectAll);
    // The top right corner of the first is inside the box around both.
    drag(&mut s, (110.0, 10.0), (140.0, 10.0));
    assert_eq!(bounds(&s, a), Rect::new(10.0, 10.0, 140.0, 110.0));
    assert_eq!(bounds(&s, b), Rect::new(200.0, 100.0, 300.0, 200.0));
    assert_eq!(s.selection(), [a, b]);
    s.undo();
    assert_eq!(bounds(&s, a).x1, 110.0);
}

#[test]
fn a_sticker_sheet_divides_fills_and_re_divides() {
    use flare_model::{Holder, SheetLayout};
    let mut s = session();
    let art = draw(&mut s, Tool::Rect, (0.0, 0.0), (20.0, 40.0));
    let layout = |columns, rows| SheetLayout {
        columns,
        rows,
        margin: 10.0,
        gap: 10.0,
        ..SheetLayout::default()
    };
    // 400 by 300: two across and one down, each 185 by 280.
    s.run(Command::StickerSheet {
        layout: layout(2, 1),
        area: None,
    });
    let sheet = s.selection()[0];
    let slots = |s: &Session| -> Vec<NodeId> {
        let node = s.document().node(sheet).unwrap();
        node.children().iter().map(|c| c.id).collect()
    };
    let first = slots(&s)[0];
    assert_eq!(bounds(&s, first), Rect::new(10.0, 10.0, 195.0, 290.0));
    s.run(Command::FillSlot {
        slot: first,
        from: art,
    });
    // Centred, as large as fits, and not stretched.
    let b = bounds(&s, art);
    assert!((b.height() / b.width() - 2.0).abs() < 0.05, "{b:?}");
    assert!((b.center().x - 102.5).abs() < 1.0 && b.height() > 200.0);
    s.run(Command::Select {
        id: sheet,
        add: false,
    });
    s.run(Command::FillAll);
    let node = s.document().node(sheet).unwrap();
    assert!(node.children().iter().all(|c| c.children().len() == 1));
    // Fewer places: the picture that no longer fits stays on the page.
    let loose = s.document().layers[0].children().len();
    s.run(Command::StickerSheet {
        layout: layout(1, 1),
        area: Some([100.0, 100.0, 100.0, 100.0]),
    });
    assert_eq!(slots(&s), [first]);
    assert_eq!(bounds(&s, sheet), Rect::new(100.0, 100.0, 200.0, 200.0));
    assert_eq!(s.document().layers[0].children().len(), loose + 1);
    s.undo();
    assert_eq!(slots(&s).len(), 2);
    // By size: as many as fit, and dragging a corner changes how many.
    s.run(Command::StickerSheet {
        layout: SheetLayout {
            cell_width: 80.0,
            cell_height: 80.0,
            ..SheetLayout::default()
        },
        area: Some([0.0, 0.0, 170.0, 90.0]),
    });
    assert_eq!(slots(&s).len(), 2);
    s.set_tool(Tool::Select);
    drag(&mut s, (170.0, 90.0), (260.0, 170.0));
    assert_eq!(slots(&s).len(), 6);
    assert!(matches!(
        s.document().node(sheet).unwrap().holder,
        Some(Holder::Sheet { .. })
    ));
}

#[test]
fn a_shape_becomes_a_placeholder_of_its_size() {
    let mut s = session();
    draw(&mut s, Tool::Ellipse, (10.0, 20.0), (110.0, 120.0));
    s.run(Command::MakePlaceholder);
    let slot = s.selection()[0];
    assert_eq!(bounds(&s, slot), Rect::new(10.0, 20.0, 110.0, 120.0));
    assert!(s.slot_at((60.0, 70.0).into()).is_some());
    // The corner of the box is outside the circle.
    assert!(s.slot_at((12.0, 22.0).into()).is_none());
}

#[test]
fn art_under_an_empty_sheet_can_be_picked_and_dropped_into_it() {
    let mut s = session();
    let art = draw(&mut s, Tool::Rect, (20.0, 20.0), (60.0, 60.0));
    s.run(Command::StickerSheet {
        layout: flare_model::SheetLayout {
            columns: 2,
            rows: 1,
            ..Default::default()
        },
        area: None,
    });
    let sheet = s.selection()[0];
    let slot = s.document().node(sheet).unwrap().children()[1].id;
    s.set_tool(Tool::Select);
    s.run(Command::Deselect);
    // The sheet is in front, and empty, so the click reaches the square.
    s.pointer_down((40.0, 40.0).into(), NONE, 1.0);
    s.pointer_up((40.0, 40.0).into(), NONE, 1.0);
    assert_eq!(s.selection(), [art]);
    drag(&mut s, (40.0, 40.0), (300.0, 150.0));
    assert_eq!(s.document().parent_of(art), Some(slot));
    // One step: the square is back where it was.
    s.undo();
    assert_eq!(bounds(&s, art), Rect::new(20.0, 20.0, 60.0, 60.0));
    // Where there is only a box, the sheet is picked.
    s.run(Command::Deselect);
    s.pointer_down((300.0, 150.0).into(), NONE, 1.0);
    s.pointer_up((300.0, 150.0).into(), NONE, 1.0);
    assert_eq!(s.selection(), [sheet]);
}

#[test]
fn layers_move_copy_merge_and_hide() {
    use crate::Arrange;
    let mut s = session();
    let a = draw(&mut s, Tool::Rect, (0.0, 0.0), (10.0, 10.0));
    let bottom = s.document().layers[0].id;
    s.run(Command::AddLayer);
    let top = s.document().layers[1].id;
    let order = |s: &Session| -> Vec<NodeId> { s.document().layers.iter().map(|l| l.id).collect() };
    s.run(Command::ArrangeNode {
        id: top,
        to: Arrange::Backward,
    });
    assert_eq!(order(&s), [top, bottom]);
    s.undo();
    s.run(Command::Select { id: a, add: false });
    s.run(Command::MoveToLayer { layer: top });
    assert_eq!(s.document().parent_of(a), Some(top));
    s.run(Command::DuplicateNode { id: top });
    assert_eq!(order(&s).len(), 3);
    let copy = order(&s)[2];
    s.run(Command::MergeDown { id: copy });
    assert_eq!(order(&s).len(), 2);
    assert_eq!(s.document().node(top).unwrap().children().len(), 2);
    s.run(Command::ShowOnly { id: top });
    assert!(!s.document().node(bottom).unwrap().visible);
    s.run(Command::ShowOnly { id: top });
    assert!(s.document().node(bottom).unwrap().visible);
}

#[test]
fn a_removed_box_stays_removed_until_restored() {
    let mut s = session();
    let layout = |margin| flare_model::SheetLayout {
        columns: 2,
        rows: 2,
        margin,
        ..Default::default()
    };
    s.run(Command::StickerSheet {
        layout: layout(0.0),
        area: None,
    });
    let sheet = s.selection()[0];
    let gone = s.document().node(sheet).unwrap().children()[1].id;
    s.run(Command::RemoveBox { id: gone });
    let middle = (300.0, 75.0).into();
    assert!(s.slot_at(middle).is_none());
    // Changing the grid keeps the room free.
    s.run(Command::Select {
        id: sheet,
        add: false,
    });
    s.run(Command::StickerSheet {
        layout: layout(10.0),
        area: None,
    });
    assert!(s.slot_at(middle).is_none());
    s.run(Command::RestoreBoxes);
    assert!(s.slot_at(middle).is_some());
    // The Delete key does the same to a selected box.
    s.run(Command::Select {
        id: gone,
        add: false,
    });
    s.run(Command::Delete);
    assert!(s.document().node(gone).is_some_and(|n| !n.visible));
}

#[test]
fn delete_on_a_filled_box_leaves_the_box_to_fill_again() {
    let mut s = session();
    let art = draw(&mut s, Tool::Rect, (0.0, 0.0), (20.0, 20.0));
    s.run(Command::StickerSheet {
        layout: flare_model::SheetLayout {
            columns: 2,
            rows: 1,
            ..Default::default()
        },
        area: None,
    });
    let sheet = s.selection()[0];
    let slot = s.document().node(sheet).unwrap().children()[0].id;
    s.run(Command::FillSlot { slot, from: art });
    s.run(Command::Select {
        id: slot,
        add: false,
    });
    s.run(Command::Delete);
    let node = s.document().node(slot).unwrap();
    assert!(node.visible && node.children().is_empty());
    assert!(s.document().node(art).is_none());
    // Pressed again, on the empty box, it goes too.
    s.run(Command::Delete);
    assert!(!s.document().node(slot).unwrap().visible);
}

#[test]
fn rotating_the_canvas_turns_everything_and_comes_back() {
    let mut s = session();
    let id = draw(&mut s, Tool::Rect, (10.0, 20.0), (110.0, 60.0));
    s.run(Command::AddGuide {
        vertical: true,
        position: 100.0,
    });
    s.run(Command::RotateCanvas { degrees: 90 });
    assert_eq!((s.document().width, s.document().height), (300.0, 400.0));
    assert_eq!(bounds(&s, id), Rect::new(240.0, 10.0, 280.0, 110.0));
    let guide = s.document().guides[0];
    assert!(!guide.vertical && guide.position == 100.0);
    s.run(Command::RotateCanvas { degrees: 270 });
    assert_eq!(bounds(&s, id), Rect::new(10.0, 20.0, 110.0, 60.0));
    assert!(s.document().guides[0].vertical && s.document().guides[0].position == 100.0);
}

#[test]
fn a_new_scene_takes_the_place_of_the_one_before() {
    let mut s = session();
    let art = draw(&mut s, Tool::Rect, (10.0, 10.0), (50.0, 50.0));
    let scene = |s: &mut Session| {
        let mut taken = s.document().clone();
        let node = taken.new_node(
            "Scene",
            Content::shape(geometry(s, art), Default::default()),
        );
        s.place_backdrop(node);
        s.selection()[0]
    };
    let first = scene(&mut s);
    let second = scene(&mut s);
    let ids: Vec<NodeId> = s.document().layers[0]
        .children()
        .iter()
        .map(|n| n.id)
        .collect();
    assert_eq!(ids.len(), 2);
    assert!(ids[1] == art && ids[0] == second);
    s.undo();
    assert_eq!(s.document().layers[0].children()[0].id, first);
}

#[test]
fn space_evenly_shares_out_the_page_by_how_things_lie() {
    use crate::Direction;
    let mut s = session();
    let space = |s: &mut Session, direction| s.run(Command::SpaceEvenly { direction });
    // Two side by side on a 400 by 300 page, 40 wide each: three gaps of 106.67.
    let a = draw(&mut s, Tool::Rect, (0.0, 10.0), (40.0, 50.0));
    let b = draw(&mut s, Tool::Rect, (50.0, 20.0), (90.0, 60.0));
    s.run(Command::SelectAll);
    space(&mut s, None);
    let third = 320.0 / 3.0;
    assert!((bounds(&s, a).x0 - third).abs() < 1e-6);
    assert!((bounds(&s, b).x0 - (2.0 * third + 40.0)).abs() < 1e-6);
    // Only across: neither moved up or down.
    assert_eq!((bounds(&s, a).y0, bounds(&s, b).y0), (10.0, 20.0));
    s.undo();
    // With two more underneath it is rows and columns.
    let c = draw(&mut s, Tool::Rect, (5.0, 200.0), (45.0, 240.0));
    let d = draw(&mut s, Tool::Rect, (60.0, 205.0), (100.0, 245.0));
    s.run(Command::SelectAll);
    space(&mut s, None);
    let (a, b, c, d) = (bounds(&s, a), bounds(&s, b), bounds(&s, c), bounds(&s, d));
    assert!((a.x0 - c.x0).abs() < 1e-6 && (b.x0 - d.x0).abs() < 1e-6);
    assert!((a.center().y - b.center().y).abs() < 1e-6);
    let first = 220.0 / 3.0 + 20.0;
    assert!((a.center().y - first).abs() < 1e-6 && (c.center().y - (300.0 - first)).abs() < 1e-6);
    // Down, asked for by name.
    space(&mut s, Some(Direction::Down));
    assert!((s.selection_bounds().unwrap().y0 - 28.0).abs() < 1.0);
}
