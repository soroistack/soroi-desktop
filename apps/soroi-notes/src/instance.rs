//! One Notes at a time, so two windows never write the same pages. A second start hands its request
//! to the running one over a socket and exits. Dayglass opens pages and checks tasks off this way.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;

use eframe::egui::{self, UserAttentionType, ViewportCommand};

#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    Focus,
    Open(String),
    New,
    /// Checks a task off, or opens it again.
    Done(String, bool),
    /// Adds the page in this JSON file, `{ "title", "markdown" }`, and deletes the file.
    Add(PathBuf),
}

impl Ask {
    fn line(&self) -> String {
        match self {
            Ask::Focus => "focus".into(),
            Ask::Open(id) => format!("open {id}"),
            Ask::New => "new".into(),
            Ask::Done(id, true) => format!("done {id}"),
            Ask::Done(id, false) => format!("undone {id}"),
            Ask::Add(file) => format!("add {}", file.display()),
        }
    }

    fn parse(line: &str) -> Option<Ask> {
        let (verb, id) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
        match (verb, id) {
            ("focus", "") => Some(Ask::Focus),
            ("new", "") => Some(Ask::New),
            (_, "") => None,
            ("open", id) => Some(Ask::Open(id.into())),
            ("done", id) => Some(Ask::Done(id.into(), true)),
            ("undone", id) => Some(Ask::Done(id.into(), false)),
            ("add", file) => Some(Ask::Add(file.into())),
            _ => None,
        }
    }
}

fn path() -> PathBuf {
    dirs::runtime_dir().unwrap_or_else(std::env::temp_dir).join("soroi-notes.sock")
}

/// Hands the request to a running Notes. False when none runs.
pub fn send(ask: &Ask) -> bool {
    UnixStream::connect(path()).is_ok_and(|mut s| writeln!(s, "{}", ask.line()).is_ok())
}

/// Takes requests from later starts until the app exits.
pub fn listen(ctx: egui::Context, tx: Sender<Ask>) {
    // No running Notes answered, so a socket that is still there is left over from a crash.
    let _ = std::fs::remove_file(path());
    let listener = match UnixListener::bind(path()) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("soroi-notes: cannot listen on {}: {e}", path().display());
            return;
        }
    };
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut line = String::new();
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(1)));
            let _ = BufReader::new(stream).read_line(&mut line);
            let Some(ask) = Ask::parse(&line) else { continue };
            if tx.send(ask).is_err() {
                return;
            }
            ctx.request_repaint();
        }
    });
}

pub fn release() {
    let _ = std::fs::remove_file(path());
}

/// Brings the window to the front. Wayland does not let a window focus itself, so Hyprland does it.
pub fn focus(ctx: &egui::Context) {
    ctx.send_viewport_cmd(ViewportCommand::Focus);
    ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(UserAttentionType::Informational));
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
        return;
    }
    let pid = std::process::id();
    std::thread::spawn(move || {
        let dispatch = |args: &[&str]| {
            let out = Command::new("hyprctl").arg("dispatch").args(args).output();
            out.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "ok")
        };
        // Lua configs take the first form, older Hyprland the second.
        let lua = format!("hl.dsp.focus({{ window = \"pid:{pid}\" }})");
        if !dispatch(&[&lua]) {
            dispatch(&["focuswindow", &format!("pid:{pid}")]);
        }
    });
}

/// Starts the Dayglass process that sends reminders. It exits at once when one already runs.
/// False when Dayglass is not installed.
pub fn start_reminders() -> bool {
    use std::os::unix::process::CommandExt;
    let child = Command::new("dayglass")
        .arg("--remind")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Its own group, so it stays when Notes or the terminal closes.
        .process_group(0)
        .spawn();
    match child {
        Ok(mut c) => {
            std::thread::spawn(move || c.wait());
            true
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_round_trip() {
        for a in [
            Ask::Focus,
            Ask::New,
            Ask::Open("a1".into()),
            Ask::Done("a1".into(), true),
            Ask::Done("a1".into(), false),
        ] {
            assert_eq!(Ask::parse(&a.line()), Some(a));
        }
        for bad in ["", "open", "open ", "delete a1", "focus a1", "new a1"] {
            assert_eq!(Ask::parse(bad), None, "{bad}");
        }
    }
}
