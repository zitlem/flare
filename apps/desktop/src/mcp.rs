//! AI control: the Model Context Protocol, for any AI agent that speaks it.
//!
//! The agent starts `flare mcp`, which speaks the protocol on standard input and output and
//! passes each request to the Flare that is open, over a socket only this account can use
//! (a named pipe on Windows). The window carries requests out, so the person sees them happen.
//! It is off until the person turns it on, and files are limited to one folder they choose.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead as _, BufReader, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tauri::{AppHandle, Emitter as _, Manager as _, State};
use tauri_plugin_dialog::{DialogExt as _, MessageDialogButtons};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _};
use tokio::sync::oneshot;

const TOOLS: &str = include_str!("mcp_tools.json");
const COMMANDS: &str = include_str!("mcp_commands.json");
/// The file in the Flare folder that remembers whether agents may connect.
const SETTINGS: &str = "mcp.json";
const LONGEST_REQUEST: u64 = 1 << 20;
/// How long the window has to answer.
const PATIENCE: Duration = Duration::from_secs(120);

#[derive(Default, Clone, Serialize, Deserialize)]
struct Settings {
    enabled: bool,
    folder: Option<PathBuf>,
}

/// Requests the window has not answered yet.
#[derive(Default)]
pub struct Waiting {
    next: AtomicU64,
    replies: Mutex<HashMap<u64, oneshot::Sender<Reply>>>,
}

/// What the window answers.
#[derive(Deserialize)]
pub struct Reply {
    ok: bool,
    text: String,
    /// A PNG in base64.
    image: Option<String>,
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// The Flare folder, found without the app running.
fn home() -> Result<PathBuf, String> {
    let folder = std::env::home_dir().ok_or("no home folder")?.join("Flare");
    std::fs::create_dir_all(&folder).map_err(text)?;
    Ok(folder)
}

/// Read for every request, so that turning access off takes effect at once.
fn settings() -> Settings {
    home()
        .ok()
        .and_then(|f| std::fs::read(f.join(SETTINGS)).ok())
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn keep(settings: &Settings) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(settings).map_err(text)?;
    crate::files::write_atomic(&home()?.join(SETTINGS), &bytes)
}

#[cfg(unix)]
fn address() -> Result<PathBuf, String> {
    Ok(home()?.join("mcp.sock"))
}

#[cfg(windows)]
fn address() -> Result<PathBuf, String> {
    let user: String = std::env::var("USERNAME")
        .unwrap_or_default()
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect();
    Ok(PathBuf::from(format!(r"\\.\pipe\flare-mcp-{user}")))
}

/// What the AI Control window shows.
#[derive(Serialize)]
pub struct Shown {
    enabled: bool,
    folder: Option<String>,
    /// What an agent is told in order to connect, as most of them read it.
    command: String,
}

fn shown() -> Shown {
    let now = settings();
    let program = std::env::current_exe()
        .map_or_else(|_| "flare".into(), |p| p.to_string_lossy().into_owned());
    Shown {
        enabled: now.enabled,
        folder: now.folder.map(|f| f.to_string_lossy().into_owned()),
        command: serde_json::to_string_pretty(&json!({
            "mcpServers": {"flare": {"command": program, "args": ["mcp"]}}
        }))
        .unwrap_or_default(),
    }
}

#[tauri::command]
pub fn mcp_settings() -> Shown {
    shown()
}

#[tauri::command]
pub fn mcp_set_enabled(on: bool) -> Result<Shown, String> {
    keep(&Settings {
        enabled: on,
        ..settings()
    })?;
    Ok(shown())
}

/// The folder is chosen in the system's own window, so nothing in the page can name it.
#[tauri::command]
pub async fn mcp_pick_folder(app: AppHandle) -> Result<Shown, String> {
    if let Some(picked) = app.dialog().file().blocking_pick_folder() {
        let folder = picked.into_path().map_err(text)?;
        keep(&Settings {
            folder: Some(folder),
            ..settings()
        })?;
    }
    Ok(shown())
}

#[tauri::command]
pub fn mcp_reply(waiting: State<'_, Waiting>, id: u64, reply: Reply) {
    let sender = waiting.replies.lock().ok().and_then(|mut m| m.remove(&id));
    if let Some(sender) = sender {
        // The agent may have gone; then nobody wants the answer.
        let _ = sender.send(reply);
    }
}

/// The real place of `path`, which must be inside the allowed folder.
fn inside(folder: &Path, path: &str) -> Result<PathBuf, String> {
    let folder = std::fs::canonicalize(folder).map_err(text)?;
    let path = folder.join(path);
    let real = match std::fs::canonicalize(&path) {
        Ok(real) => real,
        // Not there yet: judged by the folder it would be made in.
        Err(_) => {
            if path.symlink_metadata().is_ok() {
                return Err("that is a link to nowhere".into());
            }
            let name = path.file_name().ok_or("not a file name")?;
            let parent = path.parent().ok_or("no folder")?;
            std::fs::canonicalize(parent)
                .map_err(|_| format!("there is no folder {}", parent.display()))?
                .join(name)
        }
    };
    if real.starts_with(&folder) {
        Ok(real)
    } else {
        Err(format!(
            "{} is outside the folder allowed to agents, {}",
            real.display(),
            folder.display()
        ))
    }
}

/// The endings each file action may touch.
fn endings(action: &str) -> &'static [&'static str] {
    match action {
        "save" => &[".fl.png"],
        "export" => &[
            ".png", ".jpg", ".jpeg", ".webp", ".gif", ".svg", ".pdf", ".psd",
        ],
        _ => &[
            ".png", ".jpg", ".jpeg", ".webp", ".gif", ".svg", ".pdf", ".psd", ".ai",
        ],
    }
}

/// Checks the path of a file request, asks before anything is replaced, lets the page use it
/// and puts the real path in the request.
async fn check_file(app: &AppHandle, args: &mut Value) -> Result<(), String> {
    let action = args["action"].as_str().unwrap_or_default().to_string();
    if matches!(action.as_str(), "new" | "text" | "close") {
        return Ok(());
    }
    let folder = settings().folder.ok_or(
        "No folder is allowed yet. The person chooses one in Flare under View > AI Control.",
    )?;
    let wanted = args["path"].as_str().ok_or("this action needs a path")?;
    let path = inside(&folder, wanted)?;
    let replaces = if action == "exportFolder" {
        if !path.is_dir() {
            return Err("exportFolder needs a folder that is there".into());
        }
        std::fs::read_dir(&path).map_err(text)?.next().is_some()
    } else {
        let lower = path.to_string_lossy().to_lowercase();
        if !endings(&action).iter().any(|e| lower.ends_with(e)) {
            return Err(format!(
                "{action} takes files ending {}",
                endings(&action).join(", ")
            ));
        }
        matches!(action.as_str(), "save" | "export") && path.exists()
    };
    if replaces {
        if args["overwrite"].as_bool() != Some(true) {
            return Err(format!(
                "{} already has something in it; pass overwrite true to ask the person",
                path.display()
            ));
        }
        let question = format!("An AI agent wants to replace files at:\n{}", path.display());
        let dialog = app.dialog().message(question).title("Flare").buttons(
            MessageDialogButtons::OkCancelCustom("Replace".into(), "Cancel".into()),
        );
        let agreed = tauri::async_runtime::spawn_blocking(move || dialog.blocking_show())
            .await
            .map_err(text)?;
        if !agreed {
            return Err("the person did not allow replacing that".into());
        }
    }
    crate::files::allow(&app.state(), &path);
    args["path"] = json!(path);
    Ok(())
}

/// One request from `flare mcp`: a tool and its arguments.
async fn carry_out(app: &AppHandle, request: &str) -> Result<Reply, String> {
    let request: Value = serde_json::from_str(request).map_err(text)?;
    if !settings().enabled {
        return Err(
            "AI control is off. The person turns it on in Flare under View > AI Control.".into(),
        );
    }
    let tool = request["tool"].as_str().ok_or("no tool")?.to_string();
    let mut args = request["args"].clone();
    if tool == "file" {
        check_file(app, &mut args).await?;
    }
    let waiting = app.state::<Waiting>();
    let id = waiting.next.fetch_add(1, Ordering::Relaxed);
    let (send, receive) = oneshot::channel();
    waiting.replies.lock().map_err(text)?.insert(id, send);
    app.emit("mcp", json!({"id": id, "tool": tool, "args": args}))
        .map_err(text)?;
    let answer = tokio::time::timeout(PATIENCE, receive).await;
    if let Ok(mut replies) = waiting.replies.lock() {
        replies.remove(&id);
    }
    answer
        .map_err(|_| "Flare did not answer; a window of the system may be open".to_string())?
        .map_err(text)
}

async fn serve<S>(app: AppHandle, stream: S)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin,
{
    use tokio::io::AsyncReadExt as _;
    let (read, mut write) = tokio::io::split(stream);
    let mut line = String::new();
    let mut read = tokio::io::BufReader::new(read.take(LONGEST_REQUEST));
    if read.read_line(&mut line).await.is_err() {
        return;
    }
    let reply = match carry_out(&app, &line).await {
        Ok(r) => json!({"ok": r.ok, "text": r.text, "image": r.image}),
        Err(e) => json!({"ok": false, "text": e}),
    };
    let _ = write.write_all(format!("{reply}\n").as_bytes()).await;
    let _ = write.shutdown().await;
}

/// Waits for `flare mcp` for as long as the app runs.
#[cfg(unix)]
pub fn listen(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        use std::os::unix::fs::PermissionsExt as _;
        let Ok(address) = address() else { return };
        // Left by an earlier run; one that still answers belongs to a Flare that is open.
        if std::os::unix::net::UnixStream::connect(&address).is_ok() {
            return;
        }
        let _ = std::fs::remove_file(&address);
        let listener = match tokio::net::UnixListener::bind(&address) {
            Ok(l) => l,
            Err(e) => return eprintln!("AI control cannot start: {e}"),
        };
        if let Err(e) = std::fs::set_permissions(&address, std::fs::Permissions::from_mode(0o600)) {
            return eprintln!("AI control cannot start: {e}");
        }
        while let Ok((stream, _)) = listener.accept().await {
            tauri::async_runtime::spawn(serve(app.clone(), stream));
        }
    });
}

#[cfg(windows)]
pub fn listen(app: &AppHandle) {
    use tokio::net::windows::named_pipe::ServerOptions;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let Ok(address) = address() else { return };
        let mut options = ServerOptions::new();
        options.reject_remote_clients(true);
        // Fails when another Flare has the name already.
        let mut server = match options.clone().first_pipe_instance(true).create(&address) {
            Ok(s) => s,
            Err(e) => return eprintln!("AI control cannot start: {e}"),
        };
        while server.connect().await.is_ok() {
            let next = match options.create(&address) {
                Ok(s) => s,
                Err(e) => return eprintln!("AI control stopped: {e}"),
            };
            let connected = std::mem::replace(&mut server, next);
            tauri::async_runtime::spawn(serve(app.clone(), connected));
        }
    });
}

/// Sends one request to the open Flare and reads its answer.
fn ask(tool: &str, args: &Value) -> Result<Value, String> {
    let closed =
        |_| "Flare is not open, or AI control could not start. Open Flare first.".to_string();
    let address = address()?;
    #[cfg(unix)]
    let mut stream = std::os::unix::net::UnixStream::connect(address).map_err(closed)?;
    #[cfg(windows)]
    let mut stream = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(address)
        .map_err(closed)?;
    let request = json!({"tool": tool, "args": args});
    stream
        .write_all(format!("{request}\n").as_bytes())
        .map_err(text)?;
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).map_err(text)?;
    serde_json::from_str(&line).map_err(text)
}

fn call(name: &str, args: &Value) -> Value {
    let failed =
        |message: String| json!({"content": [{"type": "text", "text": message}], "isError": true});
    if name == "commands" {
        return json!({"content": [{"type": "text", "text": COMMANDS}], "isError": false});
    }
    match ask(name, args) {
        Err(e) => failed(e),
        Ok(reply) => {
            let mut content = vec![json!({"type": "text", "text": reply["text"]})];
            if let Some(image) = reply["image"].as_str() {
                content.push(json!({"type": "image", "data": image, "mimeType": "image/png"}));
            }
            json!({"content": content, "isError": reply["ok"] != true})
        }
    }
}

fn answer(request: &Value) -> Option<Value> {
    let id = request.get("id")?.clone();
    let result = match request["method"].as_str().unwrap_or_default() {
        "initialize" => Ok(json!({
            "protocolVersion": request["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18"),
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "flare", "version": env!("CARGO_PKG_VERSION")},
        })),
        "ping" => Ok(json!({})),
        "tools/list" => serde_json::from_str::<Value>(TOOLS)
            .map(|tools| json!({"tools": tools}))
            .map_err(|e| json!({"code": -32603, "message": e.to_string()})),
        "tools/call" => Ok(call(
            request["params"]["name"].as_str().unwrap_or_default(),
            &request["params"]["arguments"],
        )),
        other => Err(json!({"code": -32601, "message": format!("unknown method {other}")})),
    };
    Some(match result {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err(error) => json!({"jsonrpc": "2.0", "id": id, "error": error}),
    })
}

/// `flare mcp`: the protocol on standard input and output, until the agent closes it.
pub fn stdio() -> Result<(), String> {
    let mut output = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let line = line.map_err(text)?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(request) => answer(&request),
            Err(_) => Some(
                json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "not JSON"}}),
            ),
        };
        if let Some(reply) = reply {
            writeln!(output, "{reply}").map_err(text)?;
            output.flush().map_err(text)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_inside_the_folder() {
        let dir = std::env::temp_dir().join(format!("flare-mcp-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("allowed")).ok();
        let allowed = dir.join("allowed");
        assert!(inside(&allowed, "new.fl.png").is_ok());
        assert!(inside(&allowed, "../out.png").is_err());
        assert!(inside(&allowed, "/etc/hosts").is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&dir, allowed.join("way-out")).ok();
            assert!(inside(&allowed, "way-out/x.png").is_err());
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_protocol_lists_its_tools() {
        let reply = answer(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}));
        let tools = reply
            .map(|r| r["result"]["tools"].clone())
            .unwrap_or_default();
        assert_eq!(tools.as_array().map(Vec::len), Some(8));
        assert!(answer(&json!({"method": "notifications/initialized"})).is_none());
    }
}
