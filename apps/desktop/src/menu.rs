//! The native menu bar. Items Flare handles itself are passed to the interface by id.

use serde::Serialize;
use std::collections::HashMap;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Runtime};

/// One line of a menu: its id, text and shortcut; `None` draws a separator.
type Line = Option<(&'static str, &'static str, &'static str)>;

const QUIT: Line = Some(("quit", "Quit Flare", "CmdOrCtrl+Q"));
const UPDATES: Line = Some(("check-updates", "Check for Updates…", ""));
/// Offered only by builds that can update themselves.
const UPDATING: bool = cfg!(feature = "updates");
/// The Mac has an application menu, which holds Quit; elsewhere Quit ends the File menu and
/// the rest is under Help.
const APP_MENU: &str = if cfg!(target_os = "macos") {
    "Flare"
} else {
    "Help"
};

const FILE: &[Line] = &[
    Some(("new", "New…", "CmdOrCtrl+N")),
    Some(("new-template", "New from Template…", "")),
    Some(("open", "Open…", "CmdOrCtrl+O")),
    Some(("open-recent", "Open Recent…", "CmdOrCtrl+Shift+O")),
    Some(("recover-closed", "Recover Closed Drawings…", "")),
    None,
    Some(("save", "Save", "CmdOrCtrl+S")),
    Some(("save-as", "Save As…", "CmdOrCtrl+Shift+S")),
    Some(("print", "Print…", "CmdOrCtrl+P")),
    Some(("export-slices", "Export Slices…", "")),
    Some(("export-table", "Export HTML Table…", "")),
    Some(("export-sprites", "Export CSS Sprites…", "")),
    Some(("export-html", "Export HTML Prototype…", "")),
    None,
    Some(("place-image", "Place Picture…", "CmdOrCtrl+R")),
    None,
    Some(("close-tab", "Close Tab", "CmdOrCtrl+W")),
];
const EDIT: &[Line] = &[
    Some(("undo", "Undo", "CmdOrCtrl+Z")),
    Some(("redo", "Redo", "CmdOrCtrl+Shift+Z")),
    None,
];
const EDIT_MORE: &[Line] = &[
    Some(("copy-svg", "Copy as SVG", "")),
    Some(("copy-css", "Copy CSS", "")),
    Some(("duplicate", "Duplicate", "CmdOrCtrl+D")),
    Some(("delete", "Delete", "")),
    None,
    Some(("find", "Find and Replace…", "CmdOrCtrl+F")),
    Some(("spelling", "Check Spelling…", "CmdOrCtrl+Alt+P")),
    Some(("commands", "Commands…", "")),
    Some(("select-all", "Select All", "CmdOrCtrl+A")),
    Some(("deselect", "Deselect", "CmdOrCtrl+Shift+A")),
];
const ALIGN: &[Line] = &[
    Some(("align-left", "Left", "CmdOrCtrl+Alt+1")),
    Some(("align-center", "Center", "CmdOrCtrl+Alt+2")),
    Some(("align-right", "Right", "CmdOrCtrl+Alt+3")),
    Some(("align-top", "Top", "CmdOrCtrl+Alt+4")),
    Some(("align-middle", "Middle", "CmdOrCtrl+Alt+5")),
    Some(("align-bottom", "Bottom", "CmdOrCtrl+Alt+6")),
    None,
    Some(("distribute-across", "Distribute Across", "CmdOrCtrl+Alt+7")),
    Some(("distribute-down", "Distribute Down", "CmdOrCtrl+Alt+9")),
];
const CANVAS: &[Line] = &[
    Some(("image-size", "Image Size…", "")),
    Some(("canvas-size", "Canvas Size…", "")),
    Some(("trim-canvas", "Trim Canvas", "CmdOrCtrl+Alt+T")),
];
const ROTATE_CANVAS: &[Line] = &[
    Some(("canvas-right", "Rotate Canvas 90° Clockwise", "")),
    Some(("canvas-left", "Rotate Canvas 90° Counterclockwise", "")),
];
const SHEET: &[Line] = &[
    Some(("page-grid", "Page Grid…", "")),
    Some(("sticker-sheet", "Sticker Sheet…", "")),
];
const BOXES: &[Line] = &[
    Some(("make-placeholder", "Use as Placeholder", "")),
    Some(("fit-picture", "Fit Picture in Placeholder", "")),
    Some(("fill-box", "Fill Placeholder with Picture", "")),
    Some(("fill-all", "Fill All Placeholders", "")),
    Some(("empty-placeholder", "Empty Placeholder", "")),
    Some(("restore-boxes", "Restore Removed Boxes", "")),
];
const PAGES: &[Line] = &[
    Some(("add-page", "New Page", "")),
    Some(("add-layer", "New Layer", "")),
    Some(("add-sublayer", "New Sublayer", "")),
    None,
    Some(("add-frame", "Animate (New Frame)", "")),
    Some(("motion", "Add Motion…", "")),
    Some(("tween", "Tween Instances…", "")),
];
const SPACE: &[Line] = &[
    Some(("space-auto", "Space Evenly on Page", "CmdOrCtrl+Alt+0")),
    Some(("space-across", "Space Evenly Across", "")),
    Some(("space-down", "Space Evenly Down", "")),
];
const MODIFY: &[Line] = &[
    Some(("group", "Group", "CmdOrCtrl+G")),
    Some(("ungroup", "Ungroup", "CmdOrCtrl+Shift+G")),
    None,
    Some(("convert-to-path", "Convert to Path", "CmdOrCtrl+Shift+P")),
    Some(("make-mask", "Mask with Front Object", "CmdOrCtrl+Alt+M")),
];
const ARRANGE: &[Line] = &[
    Some(("to-front", "Bring to Front", "CmdOrCtrl+Shift+Up")),
    Some(("forward", "Bring Forward", "CmdOrCtrl+Up")),
    Some(("backward", "Send Backward", "CmdOrCtrl+Down")),
    Some(("to-back", "Send to Back", "CmdOrCtrl+Shift+Down")),
    None,
    Some(("flip-horizontal", "Flip Horizontal", "")),
    Some(("flip-vertical", "Flip Vertical", "")),
    Some(("rotate-right", "Rotate 90° Clockwise", "CmdOrCtrl+9")),
    Some(("rotate-left", "Rotate 90° Counterclockwise", "CmdOrCtrl+7")),
];
const COMBINE: &[Line] = &[
    Some(("union", "Union", "CmdOrCtrl+Alt+U")),
    Some(("subtract", "Subtract", "CmdOrCtrl+Alt+S")),
    Some(("intersect", "Intersect", "CmdOrCtrl+Alt+I")),
    Some(("exclude", "Exclude", "CmdOrCtrl+Alt+X")),
];
const PATHS: &[Line] = &[
    Some(("join", "Join Paths", "CmdOrCtrl+J")),
    Some(("outline-stroke", "Outline Stroke", "")),
    None,
    Some(("attach-text", "Attach Text to Path", "CmdOrCtrl+Shift+Y")),
    Some(("detach-text", "Detach Text from Path", "")),
];
const PICTURE: &[Line] = &[
    Some(("trace", "Picture to Shapes…", "")),
    Some(("coloring-page", "Make Colouring Page…", "")),
    None,
    Some(("new-bitmap", "New Bitmap", "")),
    Some(("add-mask", "Add Bitmap Mask", "")),
    Some(("flatten-bitmap", "Flatten Selection to Bitmap", "")),
];
const WEB: &[Line] = &[
    Some((
        "add-hotspot",
        "Add Hotspot from Selection",
        "CmdOrCtrl+Shift+U",
    )),
    Some(("add-slice", "Add Slice from Selection", "CmdOrCtrl+Shift+J")),
    Some(("make-button", "Make Button…", "")),
    None,
    Some(("make-symbol", "Make Symbol…", "")),
    Some(("place-symbol", "Place Symbol…", "")),
];
const HELP: &[Line] = &[
    Some(("help", "Flare Help", "F1")),
    Some(("find-tool", "Find a Tool or Command…", "CmdOrCtrl+/")),
];
/// The Mac and Windows each have their own key for it.
const FULL_SCREEN_KEYS: &str = if cfg!(target_os = "macos") {
    "Ctrl+Cmd+F"
} else {
    "F11"
};
const VIEW: &[Line] = &[
    Some(("fullscreen", "Toggle Full Screen", FULL_SCREEN_KEYS)),
    Some(("zoom-in", "Zoom In", "CmdOrCtrl+=")),
    Some(("zoom-out", "Zoom Out", "CmdOrCtrl+-")),
    Some(("fit", "Fit Canvas", "CmdOrCtrl+0")),
    Some(("actual-size", "Actual Size", "CmdOrCtrl+1")),
    Some(("zoom-step", "Zoom Step…", "")),
    Some(("pixel-preview", "Pixel Preview", "CmdOrCtrl+K")),
    None,
    Some(("rulers", "Show or Hide Rulers", "CmdOrCtrl+Alt+R")),
    Some(("grid", "Show or Hide Grid", "CmdOrCtrl+'")),
    Some(("snap-grid", "Snap to Grid", "CmdOrCtrl+Shift+'")),
    Some(("snap", "Snap to Guides and Objects", "CmdOrCtrl+;")),
    Some(("clear-guides", "Clear Guides", "")),
    None,
    Some(("theme", "Switch Light or Dark", "")),
    Some(("panels", "Panels…", "")),
    Some(("ai-control", "AI Control…", "")),
    Some(("tool-keys", "Tool Keys…", "")),
    Some(("language", "Language…", "")),
    Some(("menu-keys", "Menu Shortcuts…", "")),
    None,
    Some(("next-tab", "Next Tab", "CmdOrCtrl+Shift+]")),
    Some(("previous-tab", "Previous Tab", "CmdOrCtrl+Shift+[")),
];
/// Shortcuts a person chose, by menu item; an empty one removes the shortcut.
pub type Chosen = HashMap<String, String>;

/// One menu item, for the shortcut editor.
#[derive(Serialize)]
pub struct Shortcut {
    menu: &'static str,
    id: &'static str,
    text: &'static str,
    usual: String,
}

/// Every item whose shortcut can be changed.
#[tauri::command]
pub fn menu_shortcuts() -> Vec<Shortcut> {
    let mac = cfg!(target_os = "macos");
    let app_lines: &[Line] = match (mac, UPDATING) {
        (true, true) => &[UPDATES, QUIT],
        (true, false) => &[QUIT],
        (false, true) => &[UPDATES],
        (false, false) => &[],
    };
    let file_end: &[Line] = if mac { &[] } else { &[QUIT] };
    let groups: [(&str, &[Line]); 20] = [
        (APP_MENU, app_lines),
        ("File", FILE),
        ("File", file_end),
        ("Edit", EDIT),
        ("Edit", EDIT_MORE),
        ("Canvas", CANVAS),
        ("Canvas", ROTATE_CANVAS),
        ("Canvas", SHEET),
        ("Canvas", BOXES),
        ("Canvas", PAGES),
        ("Modify", MODIFY),
        ("Modify", SPACE),
        ("Arrange", ARRANGE),
        ("Align", ALIGN),
        ("Combine", COMBINE),
        ("Path", PATHS),
        ("Picture", PICTURE),
        ("Web", WEB),
        ("View", VIEW),
        ("Help", HELP),
    ];
    let command = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    groups
        .into_iter()
        .flat_map(|(menu, lines)| {
            lines
                .iter()
                .flatten()
                .map(move |&(id, text, keys)| Shortcut {
                    menu,
                    id,
                    text,
                    usual: keys.replace("CmdOrCtrl", command),
                })
        })
        .collect()
}

/// Menu words in the chosen language, by their English.
pub type Words = HashMap<String, String>;

fn said<'a>(words: &'a Words, english: &'a str) -> &'a str {
    words.get(english).map_or(english, String::as_str)
}

/// Rebuilds the menu bar with these shortcuts and words. Returns the items whose keys made no
/// sense, which keep their usual ones.
#[tauri::command]
pub fn set_shortcuts<R: Runtime>(
    app: AppHandle<R>,
    chosen: Chosen,
    words: Words,
) -> Result<Vec<String>, String> {
    let mut refused = Vec::new();
    let menu = build_with(&app, &chosen, &words, &mut refused).map_err(|e| e.to_string())?;
    app.set_menu(menu).map_err(|e| e.to_string())?;
    Ok(refused)
}

/// Adds one item with the chosen keys, or its usual ones.
fn item<R: Runtime>(
    app: &AppHandle<R>,
    (id, text, usual): (&str, &str, &str),
    chosen: &Chosen,
    words: &Words,
    refused: &mut Vec<String>,
) -> tauri::Result<MenuItem<R>> {
    let keys = chosen.get(id).map_or(usual, |k| k.trim());
    let keys = (!keys.is_empty()).then_some(keys);
    // Tauri drops keys it cannot read without saying so.
    let keys = match keys {
        Some(k) if !readable(k) => {
            refused.push(id.to_string());
            (!usual.is_empty()).then_some(usual)
        }
        keys => keys,
    };
    MenuItem::with_id(app, id, said(words, text), true, keys)
}

fn readable(keys: &str) -> bool {
    keys.parse::<muda::accelerator::Accelerator>().is_ok()
}

fn items<R: Runtime>(
    app: &AppHandle<R>,
    menu: &Submenu<R>,
    lines: &[Line],
    chosen: &Chosen,
    words: &Words,
    refused: &mut Vec<String>,
) -> tauri::Result<()> {
    for line in lines {
        match *line {
            Some(line) => menu.append(&item(app, line, chosen, words, refused)?)?,
            None => menu.append(&PredefinedMenuItem::separator(app)?)?,
        }
    }
    Ok(())
}

fn submenu<R: Runtime>(
    app: &AppHandle<R>,
    title: &str,
    lines: &[Line],
    chosen: &Chosen,
    words: &Words,
    refused: &mut Vec<String>,
) -> tauri::Result<Submenu<R>> {
    let menu = Submenu::new(app, said(words, title), true)?;
    items(app, &menu, lines, chosen, words, refused)?;
    Ok(menu)
}

pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    build_with(app, &Chosen::new(), &Words::new(), &mut Vec::new())
}

fn build_with<R: Runtime>(
    app: &AppHandle<R>,
    chosen: &Chosen,
    words: &Words,
    refused: &mut Vec<String>,
) -> tauri::Result<Menu<R>> {
    let file = submenu(app, "File", FILE, chosen, words, refused)?;
    let edit = submenu(app, "Edit", EDIT, chosen, words, refused)?;
    // The standard items, so the usual shortcuts work in text fields too.
    edit.append(&PredefinedMenuItem::cut(app, None)?)?;
    edit.append(&PredefinedMenuItem::copy(app, None)?)?;
    edit.append(&PredefinedMenuItem::paste(app, None)?)?;
    items(app, &edit, EDIT_MORE, chosen, words, refused)?;
    // Grouped into submenus, so that no menu runs off a small screen.
    let inside = |parent: &Submenu<R>,
                  title: &str,
                  lines: &[Line],
                  refused: &mut Vec<String>|
     -> tauri::Result<()> {
        parent.append(&submenu(app, title, lines, chosen, words, refused)?)
    };
    let canvas = submenu(app, "Canvas", CANVAS, chosen, words, refused)?;
    inside(&canvas, "Rotate Canvas", ROTATE_CANVAS, refused)?;
    canvas.append(&PredefinedMenuItem::separator(app)?)?;
    items(app, &canvas, SHEET, chosen, words, refused)?;
    inside(&canvas, "Placeholders", BOXES, refused)?;
    canvas.append(&PredefinedMenuItem::separator(app)?)?;
    items(app, &canvas, PAGES, chosen, words, refused)?;
    let modify = submenu(app, "Modify", MODIFY, chosen, words, refused)?;
    modify.append(&PredefinedMenuItem::separator(app)?)?;
    items(app, &modify, SPACE, chosen, words, refused)?;
    modify.append(&PredefinedMenuItem::separator(app)?)?;
    inside(&modify, "Arrange", ARRANGE, refused)?;
    inside(&modify, "Align", ALIGN, refused)?;
    inside(&modify, "Combine", COMBINE, refused)?;
    inside(&modify, "Path", PATHS, refused)?;
    inside(&modify, "Picture", PICTURE, refused)?;
    inside(&modify, "Web", WEB, refused)?;
    let view = submenu(app, "View", VIEW, chosen, words, refused)?;
    let window = Submenu::with_items(
        app,
        said(words, "Window"),
        true,
        &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::maximize(app, None)?,
        ],
    )?;
    let menu = Menu::with_items(app, &[&file, &edit, &canvas, &modify, &view, &window])?;
    // Our own, since the standard About item does nothing on Windows and Linux.
    let about = MenuItem::with_id(app, "about", said(words, "About Flare"), true, None::<&str>)?;
    let quit = item(
        app,
        ("quit", "Quit Flare", "CmdOrCtrl+Q"),
        chosen,
        words,
        refused,
    )?;
    let updates = if UPDATING {
        let line = ("check-updates", "Check for Updates…", "");
        Some(item(app, line, chosen, words, refused)?)
    } else {
        None
    };
    let mac = cfg!(target_os = "macos");
    let top = Submenu::new(app, if mac { "Flare" } else { said(words, "Help") }, true)?;
    if !mac {
        items(app, &top, HELP, chosen, words, refused)?;
        top.append(&PredefinedMenuItem::separator(app)?)?;
    }
    top.append(&about)?;
    if let Some(updates) = &updates {
        top.append(updates)?;
    }
    // Hiding applications is something only the Mac does.
    if mac {
        top.append(&PredefinedMenuItem::separator(app)?)?;
        top.append(&PredefinedMenuItem::services(app, None)?)?;
        top.append(&PredefinedMenuItem::separator(app)?)?;
        top.append(&PredefinedMenuItem::hide(app, None)?)?;
        top.append(&PredefinedMenuItem::hide_others(app, None)?)?;
        top.append(&PredefinedMenuItem::show_all(app, None)?)?;
        top.append(&PredefinedMenuItem::separator(app)?)?;
    }
    if mac {
        top.append(&quit)?;
        menu.prepend(&top)?;
        menu.append(&submenu(app, "Help", HELP, chosen, words, refused)?)?;
    } else {
        file.append(&PredefinedMenuItem::separator(app)?)?;
        file.append(&quit)?;
        menu.append(&top)?;
    }
    Ok(menu)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_items_and_their_usual_shortcuts_are_all_different() {
        let all = menu_shortcuts();
        let mut ids: Vec<&str> = all.iter().map(|s| s.id).collect();
        let mut keys: Vec<&str> = all
            .iter()
            .map(|s| s.usual.as_str())
            .filter(|k| !k.is_empty())
            .collect();
        let count = (ids.len(), keys.len());
        ids.sort_unstable();
        ids.dedup();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!((ids.len(), keys.len()), count);
        assert!(all.iter().any(|s| s.id == "menu-keys"));
        for item in all.iter().filter(|s| !s.usual.is_empty()) {
            assert!(readable(&item.usual), "{}: {}", item.id, item.usual);
        }
        assert!(readable("Cmd+Alt+Z"));
        assert!(!readable("Banana+Q") && !readable("Cmd+"));
    }
}
