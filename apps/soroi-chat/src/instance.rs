//! One Chat at a time, so every message gives one notification. A second start brings the running
//! window to the front and exits.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::Sender;

use eframe::egui::{self, UserAttentionType, ViewportCommand};

fn path() -> PathBuf {
    dirs::runtime_dir().unwrap_or_else(std::env::temp_dir).join("soroi-chat.sock")
}

/// Asks a running Chat to come to the front. False when none runs.
pub fn wake() -> bool {
    UnixStream::connect(path()).is_ok_and(|mut s| writeln!(s, "focus").is_ok())
}

/// Takes requests from later starts until the app exits.
pub fn listen(ctx: egui::Context, tx: Sender<()>) {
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
        for stream in listener.incoming().flatten() {
            let mut line = String::new();
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(1)));
            let _ = BufReader::new(stream).read_line(&mut line);
            if line.trim() == "focus" {
                if tx.send(()).is_err() {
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
