//! Automatic updates, using Tauri's updater. **Off** unless built with the `updates` feature,
//! which needs a signing key and a place to publish releases; see `docs/updates.md`. Without
//! the feature nothing here contacts anything.
//!
//! Nothing is checked or installed unless the person asks from the menu.

use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Status {
    /// Whether this build can update itself.
    pub on: bool,
    /// The newer version, if there is one.
    pub version: Option<String>,
    /// What its publisher says about it.
    pub notes: Option<String>,
}

#[cfg(not(feature = "updates"))]
#[tauri::command]
pub async fn check_for_update() -> Result<Status, String> {
    Ok(Status {
        on: false,
        version: None,
        notes: None,
    })
}

#[cfg(not(feature = "updates"))]
#[tauri::command]
pub async fn install_update() -> Result<(), String> {
    Err("Updates are not set up in this build of Flare.".into())
}

#[cfg(feature = "updates")]
#[tauri::command]
pub async fn check_for_update(app: tauri::AppHandle) -> Result<Status, String> {
    use tauri_plugin_updater::UpdaterExt as _;
    let found = app
        .updater()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| e.to_string())?;
    Ok(Status {
        on: true,
        version: found.as_ref().map(|u| u.version.clone()),
        notes: found.and_then(|u| u.body),
    })
}

/// Downloads the update, checks its signature against the built-in public key and installs it.
#[cfg(feature = "updates")]
#[tauri::command]
pub async fn install_update(app: tauri::AppHandle) -> Result<(), String> {
    use tauri_plugin_updater::UpdaterExt as _;
    let found = app
        .updater()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| e.to_string())?;
    let Some(update) = found else {
        return Ok(());
    };
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|e| e.to_string())
}
