//! The system folder dialog: zenity on Linux, AppleScript on macOS. Runs on a thread.

use std::path::PathBuf;
use std::process::Command;

/// The picked folder, or None when the person closed the dialog.
pub fn folder() -> Result<Option<PathBuf>, String> {
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = Command::new("osascript");
        c.args(["-e", "POSIX path of (choose folder with prompt \"Open a git repository\")"]);
        c
    } else {
        let mut c = Command::new("zenity");
        c.args(["--file-selection", "--directory", "--title=Open a git repository"]);
        c
    };
    let out = cmd.output().map_err(|_| "Install zenity to pick a folder, or type its path.".to_string())?;
    // Cancel exits with 1 and prints nothing.
    let path = String::from_utf8_lossy(&out.stdout).trim_end().trim_end_matches('/').to_string();
    Ok((out.status.success() && !path.is_empty()).then(|| PathBuf::from(path)))
}
