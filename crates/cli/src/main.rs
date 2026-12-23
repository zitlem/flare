//! `flare-cli`: exports many drawings or pictures at once, without opening the app.

use flare_format::{cropped, export, open, web_prototype};
use flare_model::Document;
use flare_render::Renderer;
use flare_text::{TextEngine, families_needed};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
Usage: flare-cli [options] FILE...

Exports each file: .fl.png and .fw.png drawings; SVG, PSD, PDF and Illustrator files; and
PNG, JPEG, GIF and WebP pictures.

  --format F    png (default), png8, jpg, webp, gif, agif (animated), svg, pdf, psd or html
  --scale N     size multiplier, from 0.1 to 10 (default 1)
  --quality N   JPEG quality, 1 to 100 (default 90)
  --out DIR     where to write (default: beside each file)
  --slices      export each slice instead of the whole page
  --pages       export every page instead of the first
  --force       replace files that are already there
";

#[derive(Debug, PartialEq)]
struct Options {
    format: String,
    scale: f64,
    quality: u8,
    out: Option<PathBuf>,
    slices: bool,
    pages: bool,
    force: bool,
    files: Vec<PathBuf>,
}

fn parse(args: impl IntoIterator<Item = String>) -> Result<Options, String> {
    let mut options = Options {
        format: "png".into(),
        scale: 1.0,
        quality: 90,
        out: None,
        slices: false,
        pages: false,
        force: false,
        files: Vec::new(),
    };
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--format" => {
                let format = value()?;
                if ![
                    "png", "png8", "jpg", "webp", "gif", "agif", "svg", "pdf", "psd", "html",
                ]
                .contains(&&*format)
                {
                    return Err(format!("unknown format: {format}"));
                }
                options.format = format;
            }
            "--scale" => {
                options.scale = value()?
                    .parse()
                    .ok()
                    .filter(|v| (0.1..=10.0).contains(v))
                    .ok_or("--scale takes a number from 0.1 to 10")?;
            }
            "--quality" => {
                options.quality = value()?
                    .parse()
                    .ok()
                    .filter(|v| (1..=100).contains(v))
                    .ok_or("--quality takes a number from 1 to 100")?;
            }
            "--out" => options.out = Some(value()?.into()),
            "--slices" => options.slices = true,
            "--pages" => options.pages = true,
            "--force" => options.force = true,
            other if other.starts_with("--") => return Err(format!("unknown option: {other}")),
            _ => options.files.push(arg.into()),
        }
    }
    if options.files.is_empty() {
        return Err("no files given".into());
    }
    Ok(options)
}

/// A file's name without the endings Flare and Fireworks use.
fn stem(path: &Path) -> String {
    let name = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let lower = name.to_ascii_lowercase();
    [
        ".fl.png", ".fw.png", ".png", ".jpg", ".jpeg", ".gif", ".webp",
    ]
    .iter()
    .find(|end| lower.ends_with(*end))
    .map_or(name.clone(), |end| {
        name[..name.len() - end.len()].to_string()
    })
}

/// A name that cannot leave its folder.
fn plain(name: &str) -> String {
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
        "untitled".into()
    } else {
        cleaned.into()
    }
}

fn write(path: &Path, bytes: &[u8], input: &Path, force: bool) -> Result<(), String> {
    let same = path
        .canonicalize()
        .is_ok_and(|p| input.canonicalize().is_ok_and(|i| i == p));
    if same {
        return Err(format!("{} would replace the drawing", path.display()));
    }
    if !force && path.exists() {
        return Err(format!("{} exists; use --force", path.display()));
    }
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    println!("{}", path.display());
    Ok(())
}

/// Loads the fonts a drawing names from the system. When one is missing, a common font is
/// loaded to stand in for it, so its text is not left out.
fn load_fonts(document: &Document, system: &fontdb::Database, text: &mut TextEngine) {
    let mut missing = false;
    for family in families_needed(document) {
        if !load_family(&family, system, text) {
            eprintln!("font not found: {family}");
            missing = true;
        }
    }
    if missing {
        ["Helvetica Neue", "Arial", "Segoe UI", "DejaVu Sans"]
            .iter()
            .any(|family| load_family(family, system, text));
    }
}

/// True if the family is loaded, now or already.
fn load_family(family: &str, system: &fontdb::Database, text: &mut TextEngine) -> bool {
    if text.has_family(family) {
        return true;
    }
    let mut read = Vec::new();
    for face in system
        .faces()
        .filter(|f| f.families.iter().any(|(n, _)| n == family))
    {
        if let fontdb::Source::File(path) | fontdb::Source::SharedFile(path, _) = &face.source
            && !read.contains(path)
        {
            read.push(path.clone());
            if let Ok(data) = std::fs::read(path) {
                text.add_font(data);
            }
        }
    }
    !read.is_empty()
}

fn convert(
    input: &Path,
    options: &Options,
    system: &fontdb::Database,
    text: &mut TextEngine,
) -> Result<(), String> {
    let bytes = std::fs::read(input).map_err(|e| e.to_string())?;
    let name = input
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let opened = open(bytes, &name).map_err(|e| e.to_string())?;
    for warning in &opened.warnings {
        eprintln!("{name}: {warning}");
    }
    let mut document = opened.document;
    load_fonts(&document, system, text);
    let folder = options.out.clone().unwrap_or_else(|| {
        input
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
    });
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let mut renderer = Renderer::new();
    let base = stem(input);
    if options.format == "html" {
        let files = web_prototype(&mut renderer, text, &document, options.scale)
            .map_err(|e| e.to_string())?;
        // Several drawings each get their own folder, so their pages do not collide.
        let folder = if options.files.len() > 1 {
            folder.join(plain(&base))
        } else {
            folder
        };
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        for (file, bytes) in files {
            write(&folder.join(file), &bytes, input, options.force)?;
        }
        return Ok(());
    }
    let ending = if options.format == "png8" {
        "png"
    } else if options.format == "agif" {
        "gif"
    } else {
        &options.format
    };
    let suffix = if options.scale == 1.0 {
        String::new()
    } else {
        format!("@{}x", options.scale)
    };
    document.go_to_page(0);
    let pages: Vec<usize> = if options.pages {
        let list = document.page_list();
        (0..list.len()).filter(|&i| !list[i].2).collect()
    } else {
        vec![0]
    };
    for page in &pages {
        document.go_to_page(*page);
        let title = match pages.len() {
            1 => base.clone(),
            _ => format!("{base}-{}", document.page_name),
        };
        let parts: Vec<(String, Document)> = if options.slices {
            document
                .slices
                .iter()
                .map(|s| (s.name.clone(), cropped(&document, s.area)))
                .collect()
        } else {
            vec![(title, document.clone())]
        };
        if parts.is_empty() {
            eprintln!("{name}: no slices on {}", document.page_name);
        }
        for (part, drawing) in parts {
            let bytes = export(
                &mut renderer,
                text,
                &drawing,
                &options.format,
                options.scale,
                options.quality,
            )
            .map_err(|e| e.to_string())?;
            let path = folder.join(format!("{}{suffix}.{ending}", plain(&part)));
            write(&path, &bytes, input, options.force)?;
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let options = match parse(args) {
        Ok(options) => options,
        Err(why) => {
            eprintln!("{why}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let mut system = fontdb::Database::new();
    system.load_system_fonts();
    // macOS keeps this installed family out of the folders that are searched.
    #[cfg(target_os = "macos")]
    let _ = system.load_font_file(
        "/System/Library/PrivateFrameworks/FontServices.framework/Resources/Reserved/PingFangUI.ttc",
    );
    let mut text = TextEngine::new();
    let mut failed = false;
    for input in &options.files {
        // One bad file does not stop the rest.
        if let Err(why) = convert(input, &options, &system, &mut text) {
            eprintln!("{}: {why}", input.display());
            failed = true;
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(String::from).collect()
    }

    #[test]
    fn options_are_read_and_wrong_ones_refused() {
        let found = parse(words("--format webp --scale 2 --slices a.fl.png b.png")).unwrap();
        assert_eq!(
            (found.format.as_str(), found.scale, found.slices),
            ("webp", 2.0, true)
        );
        assert_eq!(found.files.len(), 2);
        for wrong in ["--format bmp a", "--scale 0 a", "--nope a", "--out"] {
            assert!(parse(words(wrong)).is_err(), "{wrong}");
        }
        assert!(parse(Vec::new()).is_err(), "no files");
        assert_eq!(stem(Path::new("x/Button.FL.png")), "Button");
        assert_eq!(plain("../up"), "-up");
    }
}
