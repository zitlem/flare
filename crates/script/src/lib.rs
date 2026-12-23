//! Runs a person's JavaScript against a drawing. The script sees one object, `flare`; it has
//! no way to files, the network or the rest of the app. It runs with limits on loops and
//! depth, and everything it changes is one step to undo, or nothing if it fails.

use boa_engine::{Context, JsNativeError, JsResult, JsString, JsValue, NativeFunction, Source};
use flare_edit::{Command, Modifiers, Session, Tool};
use flare_model::kurbo::{Affine, Point};
use flare_model::{Content, Node};
use std::cell::RefCell;

/// Loop rounds a script may take.
const MOST_ROUNDS: u64 = 5_000_000;
const MOST_DEPTH: usize = 256;
/// Commands a script may carry out.
const MOST_COMMANDS: usize = 20_000;
const MOST_LOG: usize = 500;

/// What a script did besides changing the drawing.
#[derive(Debug, Default)]
pub struct Report {
    /// What it printed.
    pub log: Vec<String>,
    /// Why it stopped, if it failed. The drawing is then as it was.
    pub error: Option<String>,
}

struct Running {
    session: Session,
    log: Vec<String>,
    commands: usize,
}

thread_local! {
    static RUNNING: RefCell<Option<Running>> = const { RefCell::new(None) };
}

fn fail(message: impl Into<String>) -> boa_engine::JsError {
    JsNativeError::error().with_message(message.into()).into()
}

fn with<T>(work: impl FnOnce(&mut Running) -> JsResult<T>) -> JsResult<T> {
    RUNNING.with_borrow_mut(|running| match running {
        Some(running) => work(running),
        None => Err(fail("no drawing")),
    })
}

fn text(args: &[JsValue], i: usize, context: &mut Context) -> JsResult<String> {
    let value = args.get(i).cloned().unwrap_or_default();
    Ok(value.to_string(context)?.to_std_string_lossy())
}

fn number(args: &[JsValue], i: usize, context: &mut Context) -> JsResult<f64> {
    let v = args
        .get(i)
        .cloned()
        .unwrap_or_default()
        .to_number(context)?;
    if v.is_finite() {
        Ok(v.clamp(-1e7, 1e7))
    } else {
        Err(fail("a number is needed"))
    }
}

fn string(value: &str) -> JsValue {
    JsValue::from(JsString::from(value))
}

/// Carries out one command given as JSON.
fn run_command(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let json = text(args, 0, context)?;
    with(|running| {
        running.commands += 1;
        if running.commands > MOST_COMMANDS {
            return Err(fail("the script asked for too many changes"));
        }
        let command: Command =
            serde_json::from_str(&json).map_err(|e| fail(format!("unknown command: {e}")))?;
        // A script is one step; it cannot walk the history.
        if matches!(
            command,
            Command::Undo | Command::Redo | Command::GoTo { .. }
        ) {
            return Err(fail("a script cannot undo"));
        }
        running.session.run(command);
        Ok(JsValue::undefined())
    })
}

fn describe(node: &Node, parent: Affine, depth: usize, out: &mut Vec<serde_json::Value>) {
    if out.len() >= 20_000 {
        return;
    }
    let kind = match &node.content {
        Content::Shape { .. } => "shape",
        Content::Text { .. } => "text",
        Content::Image { .. } => "picture",
        Content::Bitmap { .. } => "bitmap",
        Content::Boolean { .. } => "combined",
        Content::Instance { .. } => "instance",
        Content::Group { layer: true, .. } => "layer",
        Content::Group { .. } => "group",
    };
    let area = node.bounds(parent).unwrap_or_default();
    let words = match &node.content {
        Content::Text { text, .. } => Some(text.text.clone()),
        _ => None,
    };
    out.push(serde_json::json!({
        "id": node.id, "name": node.name, "kind": kind, "depth": depth,
        "x": area.x0, "y": area.y0, "width": area.width(), "height": area.height(),
        "text": words, "visible": node.visible, "locked": node.locked,
    }));
    for child in node.children() {
        describe(child, parent * node.transform, depth + 1, out);
    }
}

/// The drawing as JSON: size, selection and objects.
fn read(_: &JsValue, _: &[JsValue], _: &mut Context) -> JsResult<JsValue> {
    with(|running| {
        let document = running.session.document();
        let mut objects = Vec::new();
        for layer in &document.layers {
            describe(layer, Affine::IDENTITY, 0, &mut objects);
        }
        let state = serde_json::json!({
            "width": document.width, "height": document.height,
            "selection": running.session.selection(), "objects": objects,
            "page": document.page_index(), "pages": document.page_count(),
        });
        Ok(string(&state.to_string()))
    })
}

/// Draws a shape from one corner to the other, as dragging would.
fn draw(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let tool = match text(args, 0, context)?.as_str() {
        "rectangle" => Tool::Rect,
        "ellipse" => Tool::Ellipse,
        "line" => Tool::Line,
        "polygon" => Tool::Polygon,
        "star" => Tool::Star,
        "autoShape" => Tool::AutoShape,
        other => return Err(fail(format!("cannot draw a {other}"))),
    };
    let (x, y) = (number(args, 1, context)?, number(args, 2, context)?);
    let (w, h) = (number(args, 3, context)?, number(args, 4, context)?);
    with(|running| {
        running.commands += 1;
        if running.commands > MOST_COMMANDS {
            return Err(fail("the script asked for too many changes"));
        }
        let session = &mut running.session;
        let before = session.tool();
        session.set_tool(tool);
        let mods = Modifiers::default();
        // A large zoom, so that nothing snaps.
        let zoom = 1e6;
        session.pointer_down(Point::new(x, y), mods, zoom);
        session.pointer_move(Point::new(x + w, y + h), mods, zoom);
        session.pointer_up(Point::new(x + w, y + h), mods, zoom);
        session.set_tool(before);
        let made = session.selection().first().copied().unwrap_or(0);
        Ok(JsValue::from(made as f64))
    })
}

fn log(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let mut parts = Vec::new();
    for i in 0..args.len().min(20) {
        parts.push(text(args, i, context)?);
    }
    with(|running| {
        if running.log.len() < MOST_LOG {
            let line: String = parts.join(" ").chars().take(2000).collect();
            running.log.push(line);
        }
        Ok(JsValue::undefined())
    })
}

/// The `flare` object, built from the four functions the host gives.
const PRELUDE: &str = r##"
const flare = (() => {
  const run = (command) => __run(JSON.stringify(command));
  const read = () => JSON.parse(__read());
  const color = (c) => {
    if (Array.isArray(c)) return c;
    const hex = String(c).replace("#", "");
    if (!/^([0-9a-f]{6}|[0-9a-f]{8})$/i.test(hex)) throw new Error("colors are written #rrggbb");
    const part = (i) => parseInt(hex.slice(i, i + 2), 16);
    return [part(0), part(2), part(4), hex.length === 8 ? part(6) : 255];
  };
  const solid = (c) => (c === null ? null : { type: "solid", color: color(c) });
  return Object.freeze({
    run,
    log: (...args) => __log(...args),
    get width() { return read().width; },
    get height() { return read().height; },
    get selection() { return read().selection; },
    objects: () => read().objects,
    object: (id) => read().objects.find((o) => o.id === id),
    select: (id, add = false) => run({ cmd: "select", id, add }),
    selectAll: () => run({ cmd: "selectAll" }),
    deselect: () => run({ cmd: "deselect" }),
    remove: () => run({ cmd: "delete" }),
    duplicate: () => run({ cmd: "duplicate" }),
    group: () => run({ cmd: "group" }),
    move: (dx, dy) => run({ cmd: "nudge", dx, dy }),
    setPosition: (x, y) => { run({ cmd: "setX", value: x }); run({ cmd: "setY", value: y }); },
    setSize: (w, h) => { run({ cmd: "setWidth", value: w }); run({ cmd: "setHeight", value: h }); },
    rotate: (degrees) => run({ cmd: "rotate", degrees }),
    setFill: (c) => run({ cmd: "setFill", paint: solid(c) }),
    setStroke: (c, width) => {
      run({ cmd: "setStroke", paint: solid(c) });
      if (width !== undefined) run({ cmd: "setStrokeWidth", value: width });
    },
    setOpacity: (value) => run({ cmd: "setOpacity", value }),
    setText: (id, text) => run({ cmd: "setText", id, text }),
    rename: (id, name) => run({ cmd: "rename", id, name }),
    addRectangle: (x, y, w, h) => __draw("rectangle", x, y, w, h),
    addEllipse: (x, y, w, h) => __draw("ellipse", x, y, w, h),
    addLine: (x, y, x2, y2) => __draw("line", x, y, x2 - x, y2 - y),
    addPolygon: (x, y, w, h) => __draw("polygon", x, y, w, h),
    addStar: (x, y, w, h) => __draw("star", x, y, w, h),
  });
})();
const console = Object.freeze({ log: flare.log });
"##;

fn evaluate(source: &str) -> Result<(), String> {
    let mut context = Context::default();
    let limits = context.runtime_limits_mut();
    limits.set_loop_iteration_limit(MOST_ROUNDS);
    limits.set_recursion_limit(MOST_DEPTH);
    let functions: [(&str, boa_engine::native_function::NativeFunctionPointer); 4] = [
        ("__run", run_command),
        ("__read", read),
        ("__draw", draw),
        ("__log", log),
    ];
    for (name, function) in functions {
        context
            .register_global_builtin_callable(
                JsString::from(name),
                0,
                NativeFunction::from_fn_ptr(function),
            )
            .map_err(|e| e.to_string())?;
    }
    for part in [PRELUDE, source] {
        context
            .eval(Source::from_bytes(part.as_bytes()))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Runs a script on a drawing. Its changes are one step called "Run command"; if it fails,
/// there are none.
pub fn run(session: &mut Session, source: &str) -> Report {
    let empty = Session::new(flare_model::Document::new(1.0, 1.0));
    let own = std::mem::replace(session, empty);
    let mark = own.mark();
    RUNNING.set(Some(Running {
        session: own,
        log: Vec::new(),
        commands: 0,
    }));
    let outcome = evaluate(source);
    let Some(running) = RUNNING.take() else {
        return Report {
            log: Vec::new(),
            error: Some("the script lost the drawing".into()),
        };
    };
    *session = running.session;
    match &outcome {
        Ok(()) => session.join_steps("Run command", mark),
        Err(_) => session.roll_back(mark),
    }
    Report {
        log: running.log,
        error: outcome.err(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flare_model::Document;

    fn session() -> Session {
        Session::new(Document::new(100.0, 100.0))
    }

    #[test]
    fn a_script_draws_reads_and_undoes_as_one() {
        let mut s = session();
        let report = run(
            &mut s,
            "for (let i = 0; i < 3; i++) flare.addRectangle(i * 20, 10, 10, 10);
             flare.setFill('#ff0000');
             const all = flare.objects().filter((o) => o.kind === 'shape');
             console.log('shapes', all.length, all[2].x);",
        );
        assert_eq!(report.error, None);
        assert_eq!(report.log, ["shapes 3 40"]);
        assert_eq!(s.document().layers[0].children().len(), 3);
        s.undo();
        assert!(s.document().layers[0].children().is_empty());
        s.redo();
        assert_eq!(s.document().layers[0].children().len(), 3);
    }

    #[test]
    fn failures_and_runaways_change_nothing() {
        for source in [
            "flare.addRectangle(0, 0, 9, 9); throw new Error('stop');",
            "flare.addRectangle(0, 0, 9, 9); while (true) {}",
            "flare.addRectangle(0, 0, 9, 9); const f = () => f(); f();",
            "flare.addRectangle(0, 0, 9, 9); flare.run({ cmd: 'undo' });",
            "flare.addRectangle(0, 0, 9, 9); flare.run({ cmd: 'nonsense' });",
            "syntax error (",
        ] {
            let mut s = session();
            let report = run(&mut s, source);
            assert!(report.error.is_some(), "{source}");
            assert!(s.document().layers[0].children().is_empty(), "{source}");
        }
    }

    #[test]
    fn there_is_no_way_out() {
        let mut s = session();
        let report = run(
            &mut s,
            "console.log([typeof fetch, typeof require, typeof XMLHttpRequest, typeof process,
                          typeof window, typeof self].join());",
        );
        assert_eq!(
            report.log,
            ["undefined,undefined,undefined,undefined,undefined,undefined"]
        );
    }
}
