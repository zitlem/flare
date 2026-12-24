//! Files, recent files, autosave and the system clipboard.
//!
//! The page can only read or write paths the person chose in a dialog, or that are in the recent
//! or autosave lists, so a fault in the page cannot reach other files.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::{AppHandle, State};
use tauri_plugin_clipboard_manager::ClipboardExt as _;
use tauri_plugin_dialog::DialogExt as _;

const MOST_RECENT: usize = 10;

#[derive(Default)]
pub struct Allowed(Mutex<HashSet<PathBuf>>);

#[derive(Clone, Serialize, Deserialize)]
pub struct Chosen {
    path: String,
    name: String,
}

#[derive(Serialize, Deserialize)]
pub struct Saved {
    key: String,
    name: String,
    /// The file the drawing came from, if any.
    path: Option<String>,
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub(crate) fn allow(allowed: &State<Allowed>, path: &Path) {
    if let Ok(mut set) = allowed.0.lock() {
        set.insert(path.to_path_buf());
    }
}

fn check(allowed: &State<Allowed>, path: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(path);
    match allowed.0.lock() {
        Ok(set) if set.contains(&path) => Ok(path),
        _ => Err("Flare was not given that file.".into()),
    }
}

fn chosen(path: &Path) -> Chosen {
    Chosen {
        path: path.to_string_lossy().into_owned(),
        name: path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
    }
}

/// Writes a whole file or leaves the old one: a temporary file is written, then renamed.
pub fn write_atomic(path: &Path, data: &[u8]) -> Result<(), String> {
    use std::io::Write as _;
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".flare-tmp");
    let temporary = PathBuf::from(temporary);
    let result = std::fs::File::create(&temporary)
        .and_then(|mut f| f.write_all(data).and_then(|()| f.sync_all()))
        .and_then(|()| std::fs::rename(&temporary, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result.map_err(text)
}

fn folder(app: &AppHandle) -> Result<PathBuf, String> {
    let folder = crate::home::folder(app)?;
    std::fs::create_dir_all(folder.join("autosave")).map_err(text)?;
    Ok(folder)
}

fn read_recent(app: &AppHandle) -> Vec<String> {
    folder(app)
        .ok()
        .and_then(|f| std::fs::read(f.join("recent.json")).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn remember(app: &AppHandle, path: &Path) {
    let path = path.to_string_lossy().into_owned();
    let mut list = read_recent(app);
    list.retain(|p| *p != path);
    list.insert(0, path);
    list.truncate(MOST_RECENT);
    // Losing the recent list is harmless, so a failure is only logged.
    let saved = folder(app).and_then(|f| {
        write_atomic(
            &f.join("recent.json"),
            &serde_json::to_vec(&list).map_err(text)?,
        )
    });
    if let Err(e) = saved {
        eprintln!("recent files not saved: {e}");
    }
}

#[tauri::command]
pub async fn pick_open(app: AppHandle, allowed: State<'_, Allowed>) -> Result<Vec<Chosen>, String> {
    let picked = app
        .dialog()
        .file()
        .add_filter(
            "Drawings and pictures",
            &[
                "png", "jpg", "jpeg", "gif", "webp", "svg", "psd", "pdf", "ai",
            ],
        )
        .blocking_pick_files()
        .unwrap_or_default();
    let mut out = Vec::new();
    for file in picked {
        let path = file.into_path().map_err(text)?;
        allow(&allowed, &path);
        out.push(chosen(&path));
    }
    Ok(out)
}

#[tauri::command]
pub async fn pick_save(
    app: AppHandle,
    allowed: State<'_, Allowed>,
    name: String,
    extension: String,
) -> Result<Option<Chosen>, String> {
    let kind = match extension.as_str() {
        "jpg" => "JPEG picture",
        "webp" => "WebP picture",
        "gif" => "GIF picture",
        "svg" => "SVG drawing",
        "mp4" => "MP4 video",
        _ => "PNG picture",
    };
    let last = extension.rsplit('.').next().unwrap_or("png");
    let Some(file) = app
        .dialog()
        .file()
        .add_filter(kind, &[last])
        .set_file_name(format!("{name}.{extension}"))
        .blocking_save_file()
    else {
        return Ok(None);
    };
    let path = file.into_path().map_err(text)?;
    allow(&allowed, &path);
    Ok(Some(chosen(&path)))
}

/// A folder to write several files into.
#[tauri::command]
pub async fn pick_folder(
    app: AppHandle,
    allowed: State<'_, Allowed>,
) -> Result<Option<Chosen>, String> {
    let Some(folder) = app.dialog().file().blocking_pick_folder() else {
        return Ok(None);
    };
    let path = folder.into_path().map_err(text)?;
    allow(&allowed, &path);
    Ok(Some(chosen(&path)))
}

/// A file name that stays inside its folder.
fn plain_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:".contains(c) {
                '-'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim_start_matches('.').trim();
    if cleaned.is_empty() {
        "slice".into()
    } else {
        cleaned.chars().take(100).collect()
    }
}

#[tauri::command]
pub async fn write_in_folder(
    allowed: State<'_, Allowed>,
    request: Request<'_>,
) -> Result<(), String> {
    let folder = check(&allowed, &header(&request, "folder").ok_or("no folder")?)?;
    let name = plain_name(&header(&request, "name").ok_or("no name")?);
    write_atomic(&folder.join(name), body(&request)?)
}

#[tauri::command]
pub async fn read_file(
    app: AppHandle,
    allowed: State<'_, Allowed>,
    path: String,
) -> Result<Response, String> {
    let path = check(&allowed, &path)?;
    let data = std::fs::read(&path).map_err(text)?;
    remember(&app, &path);
    Ok(Response::new(data))
}

/// Decodes `%XX` sequences, which carry names through request headers.
fn decode_header(value: &str) -> String {
    let mut out = Vec::new();
    let mut rest = value.as_bytes();
    while let Some((&first, after)) = rest.split_first() {
        let escaped = (first == b'%')
            .then(|| after.get(..2))
            .flatten()
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match escaped {
            Some(byte) => {
                out.push(byte);
                rest = &after[2..];
            }
            None => {
                out.push(first);
                rest = after;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn header(request: &Request, name: &str) -> Option<String> {
    request
        .headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(decode_header)
}

fn body<'a>(request: &'a Request) -> Result<&'a [u8], String> {
    match request.body() {
        InvokeBody::Raw(data) => Ok(data),
        InvokeBody::Json(_) => Err("expected bytes".into()),
    }
}

#[tauri::command]
pub async fn write_file(
    app: AppHandle,
    allowed: State<'_, Allowed>,
    request: Request<'_>,
) -> Result<(), String> {
    let path = check(&allowed, &header(&request, "path").ok_or("no path")?)?;
    write_atomic(&path, body(&request)?)?;
    if header(&request, "remember").is_some() {
        remember(&app, &path);
    }
    Ok(())
}

/// The files named when Flare was started, which the page may then read and save.
#[tauri::command]
pub async fn startup_files(allowed: State<'_, Allowed>) -> Result<Vec<Chosen>, String> {
    Ok(std::env::args_os()
        .skip(1)
        .map(PathBuf::from)
        .filter(|path| path.is_file())
        .map(|path| {
            allow(&allowed, &path);
            chosen(&path)
        })
        .collect())
}

#[tauri::command]
pub async fn recent_files(
    app: AppHandle,
    allowed: State<'_, Allowed>,
) -> Result<Vec<Chosen>, String> {
    let list: Vec<PathBuf> = read_recent(&app)
        .into_iter()
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .collect();
    list.iter().for_each(|p| allow(&allowed, p));
    Ok(list.iter().map(|p| chosen(p)).collect())
}

/// Autosave keys name files, so only plain ones are accepted.
fn autosave_path(app: &AppHandle, key: &str, extension: &str) -> Result<PathBuf, String> {
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
        return Err("bad autosave name".into());
    }
    Ok(folder(app)?
        .join("autosave")
        .join(format!("{key}.{extension}")))
}

#[tauri::command]
pub async fn autosave_write(app: AppHandle, request: Request<'_>) -> Result<(), String> {
    let key = header(&request, "key").ok_or("no key")?;
    let about = Saved {
        key: key.clone(),
        name: header(&request, "name").unwrap_or_else(|| "Untitled".into()),
        path: header(&request, "path"),
    };
    write_atomic(&autosave_path(&app, &key, "fl.png")?, body(&request)?)?;
    write_atomic(
        &autosave_path(&app, &key, "json")?,
        &serde_json::to_vec(&about).map_err(text)?,
    )
}

#[tauri::command]
pub async fn autosave_remove(app: AppHandle, key: String) -> Result<(), String> {
    for extension in ["json", "fl.png"] {
        let path = autosave_path(&app, &key, extension)?;
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(text(e)),
            _ => {}
        }
    }
    Ok(())
}

/// Drawings that were never saved properly, left by a crash or a forced quit.
#[tauri::command]
pub async fn autosave_list(
    app: AppHandle,
    allowed: State<'_, Allowed>,
) -> Result<Vec<Saved>, String> {
    let mut out = Vec::new();
    let entries = std::fs::read_dir(folder(&app)?.join("autosave")).map_err(text)?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|e| e == "json") {
            let saved = std::fs::read(&path)
                .ok()
                .and_then(|b| serde_json::from_slice::<Saved>(&b).ok());
            if let Some(saved) = saved {
                if let Some(original) = &saved.path {
                    allow(&allowed, Path::new(original));
                }
                out.push(saved);
            }
        }
    }
    Ok(out)
}

#[tauri::command]
pub async fn autosave_read(app: AppHandle, key: String) -> Result<Response, String> {
    let path = autosave_path(&app, &key, "fl.png")?;
    Ok(Response::new(std::fs::read(path).map_err(text)?))
}

/// Puts a picture on the system clipboard. The bytes are width, height (four bytes each,
/// little-endian) and RGBA.
#[tauri::command]
pub async fn copy_picture(app: AppHandle, request: Request<'_>) -> Result<(), String> {
    let data = body(&request)?;
    let (width, rest) = data.split_first_chunk::<4>().ok_or("short picture")?;
    let (height, rgba) = rest.split_first_chunk::<4>().ok_or("short picture")?;
    let (width, height) = (u32::from_le_bytes(*width), u32::from_le_bytes(*height));
    if rgba.len() as u64 != u64::from(width) * u64::from(height) * 4 {
        return Err("picture size does not match".into());
    }
    let image = tauri::image::Image::new(rgba, width, height);
    app.clipboard().write_image(&image).map_err(text)
}

/// Puts text, such as SVG or CSS, on the system clipboard.
#[tauri::command]
pub async fn copy_text(app: AppHandle, text: String) -> Result<(), String> {
    app.clipboard().write_text(text).map_err(self::text)
}

#[tauri::command]
pub fn quit(app: AppHandle) {
    app.exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_names_are_decoded() {
        assert_eq!(decode_header("a%20b%C3%A9%zz%"), "a bé%zz%");
    }

    #[test]
    fn slice_names_cannot_leave_the_folder() {
        assert_eq!(plain_name("../../etc/passwd"), "-..-etc-passwd");
        assert_eq!(plain_name("..."), "slice");
        assert_eq!(plain_name("button@2x.png"), "button@2x.png");
    }

    #[test]
    fn atomic_write_replaces_and_leaves_no_temporary_file() {
        let dir = std::env::temp_dir().join(format!("flare-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(text).ok();
        let path = dir.join("a.fl.png");
        assert!(write_atomic(&path, b"one").is_ok());
        assert!(write_atomic(&path, b"two").is_ok());
        assert_eq!(std::fs::read(&path).ok().as_deref(), Some(&b"two"[..]));
        assert_eq!(std::fs::read_dir(&dir).map(Iterator::count).ok(), Some(1));
        let _ = std::fs::remove_dir_all(dir);
    }
}
