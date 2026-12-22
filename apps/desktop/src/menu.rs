//! The native menu bar. Items Flare handles itself are passed to the interface by id.

use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::{AppHandle, Runtime};

pub fn build<R: Runtime>(app: &AppHandle<R>) -> tauri::Result<Menu<R>> {
    let item =
        |id: &str, text: &str, keys: &str| MenuItem::with_id(app, id, text, true, Some(keys));
    let line = || PredefinedMenuItem::separator(app);

    let flare = Submenu::with_items(
        app,
        "Flare",
        true,
        &[
            &PredefinedMenuItem::about(app, None, None)?,
            &line()?,
            &PredefinedMenuItem::services(app, None)?,
            &line()?,
            &PredefinedMenuItem::hide(app, None)?,
            &PredefinedMenuItem::hide_others(app, None)?,
            &PredefinedMenuItem::show_all(app, None)?,
            &line()?,
            &PredefinedMenuItem::quit(app, None)?,
        ],
    )?;
    let file = Submenu::with_items(
        app,
        "File",
        true,
        &[
            &item("new", "New", "CmdOrCtrl+N")?,
            &item("open-sample", "New Sample Drawing", "CmdOrCtrl+Shift+N")?,
            &line()?,
            &item("close-tab", "Close Tab", "CmdOrCtrl+W")?,
        ],
    )?;
    // macOS needs these for the usual shortcuts to work in text fields.
    let edit = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;
    let view = Submenu::with_items(
        app,
        "View",
        true,
        &[
            &item("zoom-in", "Zoom In", "CmdOrCtrl+=")?,
            &item("zoom-out", "Zoom Out", "CmdOrCtrl+-")?,
            &item("fit", "Fit Canvas", "CmdOrCtrl+0")?,
            &item("actual-size", "Actual Size", "CmdOrCtrl+1")?,
            &line()?,
            &item("next-tab", "Next Tab", "CmdOrCtrl+Shift+]")?,
            &item("previous-tab", "Previous Tab", "CmdOrCtrl+Shift+[")?,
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
    Menu::with_items(app, &[&flare, &file, &edit, &view, &window])
}
