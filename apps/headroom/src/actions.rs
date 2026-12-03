//! Things Headroom asks other programs to do: show a folder, move a file to the trash.

use std::path::Path;
use std::process::{Command, Stdio};

/// Opens the path in the default file manager. A file opens its folder, so the file manager shows it in place.
pub fn reveal(path: &Path) -> Result<(), String> {
    let target = if path.is_dir() { path } else { path.parent().unwrap_or(path) };
    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    Command::new(opener)
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("{opener}: {e}"))
}

/// Moves a file or folder to the Trash through Finder, so "Put Back" works.
#[cfg(target_os = "macos")]
pub fn trash(path: &Path) -> Result<(), String> {
    soroi_desktop_mac::trash(path)
}

/// Moves a file or folder to the desktop trash with `gio trash`, so the user can still restore it.
#[cfg(not(target_os = "macos"))]
pub fn trash(path: &Path) -> Result<(), String> {
    let out = Command::new("gio")
        .arg("trash")
        .arg("--")
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("gio: {e}. Install glib2 for the trash."))?;
    if out.status.success() {
        Ok(())
    } else {
        let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if msg.is_empty() { format!("gio trash failed with {}", out.status) } else { msg })
    }
}
