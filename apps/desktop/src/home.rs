//! The `Flare` folder in the person's home folder: clipart, settings, recent files and
//! autosaves, all as ordinary files. The page may write only the settings and under Clipart.

use std::path::{Component, Path, PathBuf};
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::{AppHandle, Manager, Runtime};

/// Settings, as one JSON object of names and texts.
const SETTINGS: &str = "settings.json";
const CLIPART: &str = "Clipart";

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// The folder, made if it is not there.
pub fn folder<R: Runtime>(app: &AppHandle<R>) -> Result<PathBuf, String> {
    let folder = app.path().home_dir().map_err(text)?.join("Flare");
    std::fs::create_dir_all(&folder).map_err(text)?;
    Ok(folder)
}

/// Brings over what earlier versions kept in the system's application folder. Nothing already
/// in the new folder is written over.
pub fn move_old<R: Runtime>(app: &AppHandle<R>) {
    let (Ok(old), Ok(new)) = (app.path().app_data_dir(), folder(app)) else {
        return;
    };
    let mut names = vec![PathBuf::from("recent.json")];
    if let Ok(entries) = std::fs::read_dir(old.join("autosave")) {
        names.extend(
            entries
                .flatten()
                .map(|e| Path::new("autosave").join(e.file_name())),
        );
    }
    for name in names {
        let (from, to) = (old.join(&name), new.join(&name));
        if !from.is_file() || to.exists() {
            continue;
        }
        let moved = to
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::rename(&from, &to));
        if let Err(e) = moved {
            eprintln!("{} not moved: {e}", from.display());
        }
    }
}

/// Whether the page may change this file: the settings, or something under Clipart.
fn allowed(path: &str) -> bool {
    let parts: Vec<Component> = Path::new(path).components().collect();
    let plain = parts.iter().all(|part| match part {
        Component::Normal(name) => !name.to_string_lossy().starts_with('.'),
        _ => false,
    });
    plain
        && !path.contains('\\')
        && (path == SETTINGS || (parts.len() > 1 && path.starts_with(&format!("{CLIPART}/"))))
}

fn inside<R: Runtime>(app: &AppHandle<R>, path: &str) -> Result<PathBuf, String> {
    if !allowed(path) {
        return Err("Flare does not keep files there.".into());
    }
    Ok(folder(app)?.join(path))
}

/// Every file under Clipart, as "category/name.ext".
#[tauri::command]
pub async fn data_list(app: AppHandle) -> Result<Vec<String>, String> {
    let root = folder(&app)?.join(CLIPART);
    let mut out = Vec::new();
    for category in std::fs::read_dir(&root).into_iter().flatten().flatten() {
        let files = std::fs::read_dir(category.path()).into_iter().flatten();
        for file in files.flatten() {
            if file.path().is_file() {
                let (a, b) = (category.file_name(), file.file_name());
                out.push(format!("{}/{}", a.to_string_lossy(), b.to_string_lossy()));
            }
        }
    }
    out.sort();
    Ok(out)
}

#[tauri::command]
pub async fn data_read(app: AppHandle, path: String) -> Result<Response, String> {
    let data = std::fs::read(inside(&app, &path)?).map_err(text)?;
    Ok(Response::new(data))
}

#[tauri::command]
pub async fn data_write(app: AppHandle, request: Request<'_>) -> Result<(), String> {
    let path = crate::files::header(&request, "path").ok_or("no path")?;
    let InvokeBody::Raw(data) = request.body() else {
        return Err("no contents".into());
    };
    let path = inside(&app, &path)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(text)?;
    }
    crate::files::write_atomic(&path, data)
}

#[tauri::command]
pub async fn data_remove(app: AppHandle, path: String) -> Result<(), String> {
    match std::fs::remove_file(inside(&app, &path)?) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(text(e)),
        _ => Ok(()),
    }
}

/// A script that puts the saved settings in place before the page reads them.
pub fn settings_script() -> String {
    // The application is not running yet, so the home folder is asked of the system: the
    // same one `folder` gets. Windows programs such as Git may set HOME to something else.
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    let saved = home
        .map(|h| PathBuf::from(h).join("Flare").join(SETTINGS))
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|bytes| {
            serde_json::from_slice::<std::collections::BTreeMap<String, String>>(&bytes).ok()
        });
    match saved.and_then(|map| serde_json::to_string(&map).ok()) {
        Some(json) => {
            format!("for (const [k, v] of Object.entries({json})) localStorage.setItem(k, v);")
        }
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::allowed;

    #[test]
    fn only_settings_and_clipart_can_be_written() {
        for path in [
            "settings.json",
            "Clipart/animals/cat.svg",
            "Clipart/catalog.json",
        ] {
            assert!(allowed(path), "{path}");
        }
        for path in [
            "recent.json",
            "autosave/a.json",
            "Clipart",
            "Clipart/../../x",
            "../Flare/settings.json",
            "/etc/passwd",
            "Clipart/.hidden",
            "Clipart\\..\\x",
        ] {
            assert!(!allowed(path), "{path}");
        }
    }
}
