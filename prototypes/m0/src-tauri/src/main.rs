//! Window for the rendering prototype. Benchmark output goes to `results/`.

use base64::Engine as _;

#[tauri::command]
fn bench_requested() -> bool {
    std::env::var_os("FLARE_BENCH").is_some()
}

#[tauri::command]
fn save_report(name: String, data: String) -> Result<(), String> {
    // Only these names, so the page cannot choose a path.
    const NAMES: [&str; 5] = [
        "results.json",
        "error.txt",
        "skia.png",
        "vcpu.png",
        "vgpu.png",
    ];
    if !NAMES.contains(&name.as_str()) {
        return Err("unknown report name".into());
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../results");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let bytes = match data.strip_prefix("data:image/png;base64,") {
        Some(b64) => base64::engine::general_purpose::STANDARD
            .decode(b64)
            .map_err(|e| e.to_string())?,
        None => data.into_bytes(),
    };
    std::fs::write(dir.join(name), bytes).map_err(|e| e.to_string())
}

#[tauri::command]
fn quit(app: tauri::AppHandle) {
    app.exit(0);
}

fn main() {
    let result = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![bench_requested, save_report, quit])
        .run(tauri::generate_context!());
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
