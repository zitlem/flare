//! The native menu bar. Items Flare handles itself are passed to the interface by id.

use tauri::menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Runtime};

/// One line of a menu: its id, text and shortcut; `None` draws a separator.
type Line = Option<(&'static str, &'static str, &'static str)>;

fn items<R: Runtime>(app: &AppHandle<R>, menu: &Submenu<R>, lines: &[Line]) -> tauri::Result<()> {
    for line in lines {
        match *line {
            Some((id, text, keys)) => {
                let keys = (!keys.is_empty()).then_some(keys);
                menu.append(&MenuItem::with_id(app, id, text, true, keys)?)?;
            }
            None => menu.append(&PredefinedMenuItem::separator(app)?)?,
        }
    }
    Ok(())
}

fn submenu<R: Runtime>(
    app: &AppHandle<R>,
    title: &str,
    lines: &[Line],
) -> tauri::Result<Submenu<R>> {
    let menu = Submenu::new(app, title, true)?;
    items(app, &menu, lines)?;
    Ok(menu)
}

pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let predefined: [&dyn IsMenuItem<R>; 9] = [
        &PredefinedMenuItem::about(app, None, None)?,
        &PredefinedMenuItem::separator(app)?,
        &PredefinedMenuItem::services(app, None)?,
        &PredefinedMenuItem::separator(app)?,
        &PredefinedMenuItem::hide(app, None)?,
        &PredefinedMenuItem::hide_others(app, None)?,
        &PredefinedMenuItem::show_all(app, None)?,
        &PredefinedMenuItem::separator(app)?,
        &MenuItem::with_id(app, "quit", "Quit Flare", true, Some("CmdOrCtrl+Q"))?,
    ];
    let flare = Submenu::with_items(app, "Flare", true, &predefined)?;
    let file = submenu(
        app,
        "File",
        &[
            Some(("new", "New…", "CmdOrCtrl+N")),
            Some(("open-sample", "New Sample Drawing", "CmdOrCtrl+Shift+N")),
            Some(("open", "Open…", "CmdOrCtrl+O")),
            Some(("open-recent", "Open Recent…", "CmdOrCtrl+Shift+O")),
            None,
            Some(("save", "Save", "CmdOrCtrl+S")),
            Some(("save-as", "Save As…", "CmdOrCtrl+Shift+S")),
            Some(("export", "Export…", "CmdOrCtrl+Shift+R")),
            Some(("export-slices", "Export Slices…", "")),
            None,
            Some(("place-image", "Place Picture…", "CmdOrCtrl+R")),
            None,
            Some(("close-tab", "Close Tab", "CmdOrCtrl+W")),
        ],
    )?;
    let edit = submenu(
        app,
        "Edit",
        &[
            Some(("undo", "Undo", "CmdOrCtrl+Z")),
            Some(("redo", "Redo", "CmdOrCtrl+Shift+Z")),
            None,
        ],
    )?;
    // The standard items, so the usual shortcuts work in text fields too.
    edit.append(&PredefinedMenuItem::cut(app, None)?)?;
    edit.append(&PredefinedMenuItem::copy(app, None)?)?;
    edit.append(&PredefinedMenuItem::paste(app, None)?)?;
    items(
        app,
        &edit,
        &[
            Some(("copy-svg", "Copy as SVG", "")),
            Some(("copy-css", "Copy CSS", "")),
            Some(("duplicate", "Duplicate", "CmdOrCtrl+D")),
            Some(("delete", "Delete", "")),
            None,
            Some(("select-all", "Select All", "CmdOrCtrl+A")),
            Some(("deselect", "Deselect", "CmdOrCtrl+Shift+A")),
        ],
    )?;
    let align = submenu(
        app,
        "Align",
        &[
            Some(("align-left", "Left", "CmdOrCtrl+Alt+1")),
            Some(("align-center", "Center", "CmdOrCtrl+Alt+2")),
            Some(("align-right", "Right", "CmdOrCtrl+Alt+3")),
            Some(("align-top", "Top", "CmdOrCtrl+Alt+4")),
            Some(("align-middle", "Middle", "CmdOrCtrl+Alt+5")),
            Some(("align-bottom", "Bottom", "CmdOrCtrl+Alt+6")),
            None,
            Some(("distribute-across", "Distribute Across", "CmdOrCtrl+Alt+7")),
            Some(("distribute-down", "Distribute Down", "CmdOrCtrl+Alt+9")),
        ],
    )?;
    let modify = submenu(
        app,
        "Modify",
        &[
            Some(("canvas-size", "Canvas Size…", "")),
            Some(("trim-canvas", "Trim Canvas", "CmdOrCtrl+Alt+T")),
            None,
            Some(("group", "Group", "CmdOrCtrl+G")),
            Some(("ungroup", "Ungroup", "CmdOrCtrl+Shift+G")),
            None,
            Some(("union", "Union", "CmdOrCtrl+Alt+U")),
            Some(("subtract", "Subtract", "CmdOrCtrl+Alt+S")),
            Some(("intersect", "Intersect", "CmdOrCtrl+Alt+I")),
            Some(("exclude", "Exclude", "CmdOrCtrl+Alt+X")),
            Some(("make-mask", "Mask with Front Object", "CmdOrCtrl+Alt+M")),
            Some(("make-symbol", "Make Symbol…", "")),
            Some(("place-symbol", "Place Symbol…", "")),
            Some(("add-mask", "Add Bitmap Mask", "")),
            Some(("new-bitmap", "New Bitmap", "")),
            Some(("flatten-bitmap", "Flatten Selection to Bitmap", "")),
            Some(("join", "Join Paths", "CmdOrCtrl+J")),
            Some(("attach-text", "Attach Text to Path", "CmdOrCtrl+Shift+Y")),
            Some(("detach-text", "Detach Text from Path", "")),
            Some(("outline-stroke", "Outline Stroke", "")),
            Some(("convert-to-path", "Convert to Path", "CmdOrCtrl+Shift+P")),
            None,
            Some(("to-front", "Bring to Front", "CmdOrCtrl+Shift+Up")),
            Some(("forward", "Bring Forward", "CmdOrCtrl+Up")),
            Some(("backward", "Send Backward", "CmdOrCtrl+Down")),
            Some(("to-back", "Send to Back", "CmdOrCtrl+Shift+Down")),
            None,
            Some(("flip-horizontal", "Flip Horizontal", "")),
            Some(("flip-vertical", "Flip Vertical", "")),
            Some(("rotate-right", "Rotate 90° Clockwise", "CmdOrCtrl+9")),
            Some(("rotate-left", "Rotate 90° Counterclockwise", "CmdOrCtrl+7")),
            None,
            Some(("add-page", "New Page", "")),
            Some(("add-layer", "New Layer", "")),
            Some(("add-sublayer", "New Sublayer", "")),
        ],
    )?;
    modify.append(&align)?;
    let view = submenu(
        app,
        "View",
        &[
            Some(("zoom-in", "Zoom In", "CmdOrCtrl+=")),
            Some(("zoom-out", "Zoom Out", "CmdOrCtrl+-")),
            Some(("fit", "Fit Canvas", "CmdOrCtrl+0")),
            Some(("actual-size", "Actual Size", "CmdOrCtrl+1")),
            Some(("pixel-preview", "Pixel Preview", "CmdOrCtrl+K")),
            None,
            Some(("rulers", "Show or Hide Rulers", "CmdOrCtrl+Alt+R")),
            Some(("grid", "Show or Hide Grid", "CmdOrCtrl+'")),
            Some(("snap-grid", "Snap to Grid", "CmdOrCtrl+Shift+'")),
            Some(("snap", "Snap to Guides and Objects", "CmdOrCtrl+;")),
            Some(("clear-guides", "Clear Guides", "")),
            None,
            Some(("theme", "Switch Light or Dark", "")),
            Some(("tool-keys", "Tool Keys…", "")),
            None,
            Some(("next-tab", "Next Tab", "CmdOrCtrl+Shift+]")),
            Some(("previous-tab", "Previous Tab", "CmdOrCtrl+Shift+[")),
        ],
    )?;
    let window = Submenu::with_items(
        app,
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::maximize(app, None)?,
            &PredefinedMenuItem::fullscreen(app, None)?,
        ],
    )?;
    Menu::with_items(app, &[&flare, &file, &edit, &modify, &view, &window])
}
