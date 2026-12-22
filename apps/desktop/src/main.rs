//! The Flare window and menu bar. Documents and drawing live in the interface's worker.

mod menu;

use tauri::Emitter as _;

fn main() {
    let result = tauri::Builder::default()
        .menu(menu::build)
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
