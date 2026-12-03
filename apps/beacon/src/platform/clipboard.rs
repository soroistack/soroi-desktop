use std::io::Write;
use std::process::{Command, Stdio};

use eframe::egui;

/// Copies text. On Wayland the window owns egui's clipboard and loses it on close, so wl-copy goes first.
pub fn copy(ctx: &egui::Context, text: &str) {
    if cfg!(target_os = "macos") && soroi_desktop_mac::copy_text(text).is_ok() {
        return;
    }
    if std::env::var_os("WAYLAND_DISPLAY").is_some() && wl_copy(text).is_ok() {
        return;
    }
    ctx.copy_text(text.to_string());
}

fn wl_copy(text: &str) -> std::io::Result<()> {
    let mut child =
        Command::new("wl-copy").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    child.stdin.take().ok_or(std::io::ErrorKind::BrokenPipe)?.write_all(text.as_bytes())?;
    // wl-copy forks a helper that keeps the text and exits at once.
    let status = child.wait()?;
    if status.success() { Ok(()) } else { Err(std::io::ErrorKind::Other.into()) }
}
