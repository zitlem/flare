//! Drawings closed without saving, kept for a while in case that was a mistake.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use tauri::AppHandle;
use tauri::ipc::Response;

const DAY: u64 = 24 * 60 * 60;

#[derive(Serialize, Deserialize)]
struct About {
    name: String,
}

/// One kept drawing.
#[derive(Serialize)]
pub struct Kept {
    key: String,
    name: String,
    /// Whole days since it was closed.
    days_ago: u64,
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn folder(app: &AppHandle) -> Result<PathBuf, String> {
    let folder = crate::home::folder(app)?.join("discarded");
    std::fs::create_dir_all(&folder).map_err(text)?;
    Ok(folder)
}

fn plain(key: &str) -> Result<&str, String> {
    let ok = !key.is_empty() && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    ok.then_some(key).ok_or_else(|| "bad name".into())
}

/// Moves a drawing's recovery copy from `from` into `to`, dated now.
fn keep(from: &Path, to: &Path, key: &str) -> Result<(), String> {
    let drawing = format!("{key}.fl.png");
    let about = format!("{key}.json");
    let saved = std::fs::read(from.join(&about)).map_err(text)?;
    std::fs::rename(from.join(&drawing), to.join(&drawing)).map_err(text)?;
    // Written afresh, so that its date is when it was closed.
    crate::files::write_atomic(&to.join(&about), &saved)?;
    std::fs::remove_file(from.join(&about)).map_err(text)
}

fn remove(folder: &Path, key: &str) {
    for ending in ["json", "fl.png"] {
        // One that is already gone is what was wanted.
        let _ = std::fs::remove_file(folder.join(format!("{key}.{ending}")));
    }
}

/// What is kept, newest first, after dropping what is older than `days`.
fn list(folder: &Path, days: u64, now: SystemTime) -> Vec<Kept> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let Some(key) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let age = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|closed| now.duration_since(closed).ok())
            .unwrap_or(Duration::ZERO);
        if age.as_secs() >= days.saturating_mul(DAY) {
            remove(folder, key);
            continue;
        }
        let about = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<About>(&b).ok());
        if let Some(about) = about {
            found.push((
                age,
                Kept {
                    key: key.into(),
                    name: about.name,
                    days_ago: age.as_secs() / DAY,
                },
            ));
        }
    }
    found.sort_by_key(|f| f.0);
    found.into_iter().map(|f| f.1).collect()
}

#[tauri::command]
pub async fn discarded_keep(app: AppHandle, key: String) -> Result<(), String> {
    let from = crate::home::folder(&app)?.join("autosave");
    keep(&from, &folder(&app)?, plain(&key)?)
}

#[tauri::command]
pub async fn discarded_list(app: AppHandle, days: u64) -> Result<Vec<Kept>, String> {
    Ok(list(&folder(&app)?, days, SystemTime::now()))
}

#[tauri::command]
pub async fn discarded_read(app: AppHandle, key: String) -> Result<Response, String> {
    let path = folder(&app)?.join(format!("{}.fl.png", plain(&key)?));
    Ok(Response::new(std::fs::read(path).map_err(text)?))
}

#[tauri::command]
pub async fn discarded_remove(app: AppHandle, key: String) -> Result<(), String> {
    remove(&folder(&app)?, plain(&key)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_drawing_is_kept_for_its_days_and_then_dropped() {
        let dir = std::env::temp_dir().join(format!("flare-discarded-{}", std::process::id()));
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::create_dir_all(&from).ok();
        std::fs::create_dir_all(&to).ok();
        std::fs::write(from.join("a1.fl.png"), b"drawing").ok();
        std::fs::write(from.join("a1.json"), br#"{"name":"Card"}"#).ok();
        assert!(keep(&from, &to, "a1").is_ok());
        assert!(!from.join("a1.fl.png").exists());
        let now = SystemTime::now();
        let kept = list(&to, 7, now);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].name, "Card");
        // Eight days on, it has had its time.
        assert!(list(&to, 7, now + Duration::from_secs(8 * DAY)).is_empty());
        assert!(!to.join("a1.fl.png").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
