//! Hyprland IPC: the request socket for queries and dispatches, the event socket for changes.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

use super::Tx;
use crate::model::{Hypr, Monitor, Update, Workspace};

fn dir() -> Option<PathBuf> {
    let sig = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    [runtime.map(|r| r.join("hypr")), Some(PathBuf::from("/tmp/hypr"))]
        .into_iter()
        .flatten()
        .map(|d| d.join(&sig))
        .find(|d| d.join(".socket.sock").exists())
}

/// Sends one request on the command socket and returns the reply.
pub fn request(cmd: &str) -> Option<String> {
    let mut s = UnixStream::connect(dir()?.join(".socket.sock")).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    s.write_all(cmd.as_bytes()).ok()?;
    let mut out = String::new();
    s.read_to_string(&mut out).ok()?;
    Some(out)
}

fn json(cmd: &str) -> Option<Value> {
    serde_json::from_str(&request(cmd)?).ok()
}

/// Switches to a workspace. Hyprland 0.57 with a Lua config takes `hl.dsp` calls; older ones take the plain name.
pub fn focus_workspace(id: i32) {
    std::thread::spawn(move || {
        let reply = request(&format!("dispatch hl.dsp.focus({{ workspace = {id} }})")).unwrap_or_default();
        if reply.trim() != "ok" {
            request(&format!("dispatch workspace {id}"));
        }
    });
}

/// Moves to the next or previous workspace on the monitor under the bar.
pub fn step_workspace(delta: i32) {
    std::thread::spawn(move || {
        let rel = format!("m{delta:+}");
        let reply = request(&format!("dispatch hl.dsp.focus({{ workspace = \"{rel}\" }})")).unwrap_or_default();
        if reply.trim() != "ok" {
            request(&format!("dispatch workspace {rel}"));
        }
    });
}

fn query(urgent: &HashSet<i32>) -> Option<Hypr> {
    let ws = json("j/workspaces")?;
    let mons = json("j/monitors")?;
    let workspaces: Vec<Workspace> = ws
        .as_array()?
        .iter()
        .map(|w| Workspace {
            id: w["id"].as_i64().unwrap_or(0) as i32,
            name: w["name"].as_str().unwrap_or_default().to_string(),
            monitor: w["monitor"].as_str().unwrap_or_default().to_string(),
            windows: w["windows"].as_u64().unwrap_or(0) as u32,
            urgent: urgent.contains(&(w["id"].as_i64().unwrap_or(0) as i32)),
        })
        .collect();
    let title_of = |id: i64| {
        ws.as_array()
            .and_then(|a| a.iter().find(|w| w["id"].as_i64() == Some(id)))
            .filter(|w| w["windows"].as_u64().unwrap_or(0) > 0)
            .and_then(|w| w["lastwindowtitle"].as_str())
            .unwrap_or_default()
            .to_string()
    };
    let monitors = mons
        .as_array()?
        .iter()
        .map(|m| {
            let active = m["activeWorkspace"]["id"].as_i64().unwrap_or(0);
            Monitor {
                name: m["name"].as_str().unwrap_or_default().to_string(),
                active_workspace: active as i32,
                focused: m["focused"].as_bool().unwrap_or(false),
                title: title_of(active),
                class: String::new(),
            }
        })
        .collect();
    Some(Hypr { workspaces, monitors })
}

/// The workspace of a window, for `urgent>>ADDRESS` events.
fn workspace_of(address: &str) -> Option<i32> {
    let clients = json("j/clients")?;
    let want = if address.starts_with("0x") { address.to_string() } else { format!("0x{address}") };
    clients.as_array()?.iter().find(|c| c["address"].as_str() == Some(&want))?["workspace"]["id"]
        .as_i64()
        .map(|i| i as i32)
}

/// Events that change what the bar shows. Others (`activelayout`, `screencast`) are skipped.
fn relevant(event: &str) -> bool {
    matches!(
        event,
        "workspace"
            | "workspacev2"
            | "focusedmon"
            | "focusedmonv2"
            | "activewindow"
            | "activewindowv2"
            | "windowtitle"
            | "windowtitlev2"
            | "openwindow"
            | "closewindow"
            | "movewindow"
            | "movewindowv2"
            | "createworkspace"
            | "createworkspacev2"
            | "destroyworkspace"
            | "destroyworkspacev2"
            | "moveworkspace"
            | "moveworkspacev2"
            | "renameworkspace"
            | "monitoradded"
            | "monitoraddedv2"
            | "monitorremoved"
            | "monitorremovedv2"
            | "urgent"
    )
}

pub fn run(tx: Tx) {
    let mut urgent: HashSet<i32> = HashSet::new();
    loop {
        let Some(d) = dir() else { return };
        let Ok(stream) = UnixStream::connect(d.join(".socket2.sock")) else {
            std::thread::sleep(Duration::from_secs(2));
            continue;
        };
        // Events come in bursts. A short read timeout gathers a burst into one query.
        let _ = stream.set_read_timeout(Some(Duration::from_millis(25)));
        let mut reader = BufReader::new(stream);
        let mut dirty = true;
        let mut line = String::new();
        loop {
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(_) => {
                    let (event, data) = line.trim_end().split_once(">>").unwrap_or((line.trim_end(), ""));
                    if event == "urgent"
                        && let Some(id) = workspace_of(data)
                    {
                        urgent.insert(id);
                    }
                    dirty |= relevant(event);
                    line.clear();
                    continue;
                }
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(_) => break,
            }
            if !dirty {
                continue;
            }
            dirty = false;
            if let Some(mut h) = query(&urgent) {
                // A workspace stops being urgent once it is shown.
                let shown: HashSet<i32> = h.monitors.iter().map(|m| m.active_workspace).collect();
                urgent.retain(|id| !shown.contains(id));
                for w in &mut h.workspaces {
                    w.urgent = urgent.contains(&w.id);
                }
                if tx.send(Update::Hypr(h)).is_err() {
                    return;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}
