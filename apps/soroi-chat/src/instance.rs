//! One Chat at a time, so every message gives one notification. A second start brings the running
//! window to the front and exits.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{self, UserAttentionType, ViewportCommand};

use crate::notify::Target;

#[derive(Debug, PartialEq)]
pub enum Request {
    Focus,
    Open(Target),
    Quit,
}

pub type Reading = Arc<Mutex<Option<(String, String)>>>;

fn path() -> PathBuf {
    dirs::runtime_dir().unwrap_or_else(std::env::temp_dir).join("soroi-chat.sock")
}

fn ask(line: &str) -> Option<UnixStream> {
    let mut stream = UnixStream::connect(path()).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
    writeln!(stream, "{line}").ok().map(|()| stream)
}

/// Asks a running Chat to come to the front. False when none runs.
pub fn wake(target: Option<&Target>) -> bool {
    let line = target.map_or("focus".into(), |t| {
        format!("open {} {} {}", t.space, t.room, t.thread.as_deref().unwrap_or_default())
    });
    ask(&line).is_some()
}

#[cfg(target_os = "linux")]
pub fn quit() {
    ask("quit");
}

#[cfg(target_os = "linux")]
pub fn reading() -> Option<(String, String)> {
    let mut line = String::new();
    BufReader::new(ask("reading")?).read_line(&mut line).ok()?;
    let (space, room) = line.trim().split_once(' ')?;
    Some((space.into(), room.into()))
}

fn parse(line: &str) -> Option<Request> {
    let mut words = line.trim_end_matches('\n').split(' ');
    match words.next()? {
        "focus" => Some(Request::Focus),
        "quit" => Some(Request::Quit),
        "open" => Some(Request::Open(Target {
            space: words.next()?.into(),
            room: words.next()?.into(),
            thread: words.next().filter(|t| !t.is_empty()).map(str::to_string),
        })),
        _ => None,
    }
}

/// Takes requests from later starts until the app exits.
pub fn listen(ctx: egui::Context, tx: Sender<Request>, reading: Reading) {
    // No running Chat answered, so a socket that is still there is left over from a crash.
    let _ = std::fs::remove_file(path());
    let listener = match UnixListener::bind(path()) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("soroi-chat: cannot listen on {}: {e}", path().display());
            return;
        }
    };
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut line = String::new();
            let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
            let _ = BufReader::new(&stream).read_line(&mut line);
            if line.trim() == "reading" {
                let now = reading.lock().unwrap_or_else(|e| e.into_inner()).clone();
                let (space, room) = now.unwrap_or_default();
                let _ = writeln!(stream, "{space} {room}");
            } else if let Some(request) = parse(&line) {
                if tx.send(request).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_a_later_start_asks_for() {
        let open = |room: &str, thread: Option<&str>| {
            Some(Request::Open(Target {
                space: "s".into(),
                room: room.into(),
                thread: thread.map(str::to_string),
            }))
        };
        assert_eq!(parse("open s r t\n"), open("r", Some("t")));
        assert_eq!(parse("open s r \n"), open("r", None));
        assert_eq!(parse("open s  \n"), open("", None));
        assert_eq!(parse("focus\n"), Some(Request::Focus));
        assert_eq!(parse("\n"), None);
    }
}
