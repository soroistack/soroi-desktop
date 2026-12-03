//! Talks to the Tidings daemon on macOS. macOS has no D-Bus, so the daemon listens on a Unix socket.
//! Each connection sends one JSON line and reads one JSON line back.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use crate::model::Daemon;
use crate::poller::Cmd;

pub fn socket_path() -> PathBuf {
    let base = dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("tidings");
    let _ = std::fs::create_dir_all(&base);
    base.join("daemon.sock")
}

/// Sends one request. None when no daemon answers.
fn ask(req: Value) -> Option<Value> {
    let mut s = UnixStream::connect(socket_path()).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(3))).ok()?;
    writeln!(s, "{req}").ok()?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).ok()?;
    serde_json::from_str(&line).ok()
}

/// Runs a request that changes something. `None` when the daemon does not run.
fn call(req: Value) -> Option<Result<(), String>> {
    let r = ask(req)?;
    Some(match r["error"].as_str() {
        Some(e) => Err(e.to_string()),
        None => Ok(()),
    })
}

fn need(r: Option<Result<(), String>>) -> Result<(), String> {
    r.unwrap_or(Err("The Tidings daemon does not run".into()))
}

pub fn status() -> Daemon {
    let Some(r) = ask(json!({ "op": "status" })) else { return Daemon::default() };
    Daemon {
        running: true,
        other: String::new(),
        paused: r["paused"].as_bool().unwrap_or(false),
        shown: 0,
        waiting: r["waiting"].as_u64().unwrap_or(0) as u32,
    }
}

pub fn set_paused(on: bool) -> Result<(), String> {
    need(call(json!({ "op": "paused", "on": on })))
}

pub fn show_again(key: &str) -> Result<(), String> {
    need(call(json!({ "op": "show_again", "key": key })))
}

pub fn close_all() -> Result<(), String> {
    need(call(json!({ "op": "close_all" })))
}

pub fn delete(keys: &[String]) -> Option<Result<(), String>> {
    call(json!({ "op": "delete", "keys": keys }))
}

pub fn clear() -> Option<Result<(), String>> {
    call(json!({ "op": "clear" }))
}

/// `tidings send`: the notify-send of macOS scripts. Without a daemon it shows the notice directly.
pub fn send(app: &str, summary: &str, body: &str, urgency: &str) -> Result<(), String> {
    match call(json!({ "op": "notify", "app": app, "summary": summary, "body": body, "urgency": urgency })) {
        Some(r) => r,
        None => {
            soroi_desktop_mac::notify(summary, body);
            Ok(())
        }
    }
}

/// The daemon writes the history file on each change. Its time and the daemon state tell the window.
pub fn watch(tx: Sender<Cmd>) {
    std::thread::spawn(move || {
        let stamp = || {
            let m = crate::archive::path().and_then(|p| p.metadata().ok()).and_then(|m| m.modified().ok());
            (m.unwrap_or(SystemTime::UNIX_EPOCH), status())
        };
        let mut last = stamp();
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let now = stamp();
            if now != last {
                last = now;
                if tx.send(Cmd::Changed).is_err() {
                    return;
                }
            }
        }
    });
}
