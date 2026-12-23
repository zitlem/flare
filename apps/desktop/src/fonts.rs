//! Reads the system's fonts. The web view cannot reach font files itself.

use fontdb::{Database, Source};
use std::sync::OnceLock;
use tauri::State;
use tauri::ipc::Response;

/// macOS keeps this installed family out of the folders that are searched.
#[cfg(target_os = "macos")]
const PINGFANG: &str =
    "/System/Library/PrivateFrameworks/FontServices.framework/Resources/Reserved/PingFangUI.ttc";

#[derive(Default)]
pub struct Fonts(OnceLock<Database>);

impl Fonts {
    fn database(&self) -> &Database {
        self.0.get_or_init(|| {
            let mut database = Database::new();
            database.load_system_fonts();
            // Absent on older systems, where it is in the usual folders.
            #[cfg(target_os = "macos")]
            let _ = database.load_font_file(PINGFANG);
            database
        })
    }
}

/// Family names, sorted.
#[tauri::command]
pub async fn font_families(fonts: State<'_, Fonts>) -> Result<Vec<String>, String> {
    let mut names: Vec<String> = fonts
        .database()
        .faces()
        .filter_map(|f| f.families.first().map(|(name, _)| name.clone()))
        // Names starting with a dot are the system's own.
        .filter(|name| !name.starts_with('.'))
        .collect();
    names.sort();
    names.dedup();
    Ok(names)
}

/// The files holding a family, each preceded by its length as four little-endian bytes.
#[tauri::command]
pub async fn font_data(fonts: State<'_, Fonts>, family: String) -> Result<Response, String> {
    let database = fonts.database();
    let mut seen = Vec::new();
    let mut out = Vec::new();
    for face in database
        .faces()
        .filter(|f| f.families.iter().any(|(n, _)| *n == family))
    {
        let path = match &face.source {
            Source::File(path) | Source::SharedFile(path, _) => path,
            Source::Binary(_) => continue,
        };
        // Several faces can share one file.
        if seen.contains(path) {
            continue;
        }
        seen.push(path.clone());
        let data = std::fs::read(path).map_err(|e| e.to_string())?;
        let length = u32::try_from(data.len()).map_err(|_| "font file too large")?;
        out.extend(length.to_le_bytes());
        out.extend(data);
    }
    Ok(Response::new(out))
}
