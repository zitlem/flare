//! The Flare window, menu bar and file access. Documents and drawing live in the interface's
//! worker.

// Without this Windows opens a terminal window beside the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod files;
mod fonts;
mod home;
mod menu;
mod spelling;
mod updates;

use tauri::{Emitter as _, WindowEvent};

fn send<R: tauri::Runtime>(app: &impl tauri::Manager<R>, id: &str) {
    if let Err(e) = app.app_handle().emit("menu", id) {
        eprintln!("menu event not delivered: {e}");
    }
}

fn main() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(
            tauri::plugin::Builder::<tauri::Wry>::new("settings")
                .js_init_script(home::settings_script())
                .build(),
        )
        .setup(|app| {
            home::move_old(app.handle());
            Ok(())
        });
    #[cfg(feature = "updates")]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    let result = builder
        .menu(menu::build)
        .manage(fonts::Fonts::default())
        .manage(files::Allowed::default())
        .invoke_handler(tauri::generate_handler![
            fonts::font_families,
            fonts::font_data,
            files::pick_open,
            files::pick_save,
            files::read_file,
            files::write_file,
            files::recent_files,
            files::autosave_write,
            files::autosave_remove,
            files::autosave_list,
            files::autosave_read,
            files::copy_picture,
            files::copy_text,
            files::pick_folder,
            files::write_in_folder,
            files::quit,
            files::startup_files,
            home::data_list,
            home::data_read,
            home::data_write,
            home::data_remove,
            menu::menu_shortcuts,
            menu::set_shortcuts,
            spelling::check_spelling,
            updates::check_for_update,
            updates::install_update,
        ])
        .on_menu_event(|app, event| send(app, event.id().as_ref()))
        .on_window_event(|window, event| {
            // The interface asks about unsaved drawings before quitting.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                send(window, "quit");
            }
        })
        .run(tauri::generate_context!());
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
