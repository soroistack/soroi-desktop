//! The door for AI apps: a socket file that only this user can open. It exists only while an app is connected.

use std::fs::{DirBuilder, Permissions};
use std::io::{BufRead, BufReader, Error, Result, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

use crate::{apps, tools};

const NOT_CONNECTED: &str = "This app is not connected to Rove. Ask the person to connect it in rove://settings.";

const NO_PICTURES: &str =
    "This app may not add pictures yet. Ask the person to allow it in rove://settings, next to the app.";

pub struct Access {
    path: PathBuf,
    stopped: Arc<AtomicBool>,
}

pub fn socket_path(demo: bool) -> Result<PathBuf> {
    let base = std::env::var_os("XDG_RUNTIME_DIR").ok_or_else(|| Error::other("XDG_RUNTIME_DIR is not set"))?;
    Ok(Path::new(&base).join(if demo { "rove-demo" } else { "rove" }).join("mcp.sock"))
}

impl Access {
    pub fn start(path: PathBuf) -> Result<Access> {
        let dir = path.parent().expect("the socket is in a folder");
        DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
        std::fs::set_permissions(dir, Permissions::from_mode(0o700))?;
        // A crash leaves the old socket file behind.
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path)?;
        std::fs::set_permissions(&path, Permissions::from_mode(0o600))?;
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = stopped.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                std::thread::spawn(move || answer(stream));
            }
        });
        Ok(Access { path, stopped })
    }
}

impl Drop for Access {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
        // The listener waits for a connection. This one wakes it up, so it can end.
        let _ = UnixStream::connect(&self.path);
        let _ = std::fs::remove_file(&self.path);
    }
}

/// One tool call per connection: a JSON line in, a JSON line out. Without a tool, the app only says that it is there.
fn answer(stream: UnixStream) {
    let mut line = String::new();
    if BufReader::new(&stream).read_line(&mut line).is_err() {
        return;
    }
    let reply = match serde_json::from_str::<Value>(&line) {
        Ok(call) => {
            let text = |name: &str| call[name].as_str().unwrap_or_default();
            let key = text("key");
            let result = match text("tool") {
                _ if !apps::met(key, text("app")) => Err(NOT_CONNECTED.into()),
                "" => Ok(String::new()),
                "add_picture" if !apps::may_add_pictures(key) => Err(NO_PICTURES.into()),
                tool => tools::call(tool, &call["args"]),
            };
            // The person can cut the app off while a tool works.
            if apps::knows(key) { result } else { Err(NOT_CONNECTED.into()) }
        }
        Err(e) => Err(e.to_string()),
    };
    let reply = match reply {
        Ok(text) => json!({ "text": text }),
        Err(text) => json!({ "text": text, "error": true }),
    };
    let _ = writeln!(&stream, "{reply}");
}

/// Sends one tool call to the running browser.
pub fn send(path: &Path, key: &str, app: &str, tool: &str, args: &Value) -> std::result::Result<String, String> {
    let closed = "Rove is closed, or this app is not connected. Ask the person to open Rove and see rove://settings.";
    let stream = UnixStream::connect(path).map_err(|_| closed.to_string())?;
    writeln!(&stream, "{}", json!({ "key": key, "app": app, "tool": tool, "args": args }))
        .map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line).map_err(|e| e.to_string())?;
    let reply: Value = serde_json::from_str(&line).map_err(|_| "Rove closed before it answered.".to_string())?;
    let text = reply["text"].as_str().unwrap_or_default().to_string();
    if reply["error"] == true { Err(text) } else { Ok(text) }
}
