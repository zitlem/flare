//! The Flare window and menu bar. Documents and drawing live in the interface's worker.

mod fonts;
mod menu;

use tauri::Emitter as _;

fn main() {
    let result = tauri::Builder::default()
        .menu(menu::build)
        .manage(fonts::Fonts::default())
        .invoke_handler(tauri::generate_handler![
            fonts::font_families,
            fonts::font_data
        ])
        .on_menu_event(|app, event| {
            if let Err(e) = app.emit("menu", event.id().as_ref()) {
                eprintln!("menu event not delivered: {e}");
            }
        })
        .run(tauri::generate_context!());
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
