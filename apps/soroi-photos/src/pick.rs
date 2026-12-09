//! The system folder dialog: zenity on Linux, AppleScript on macOS. Runs on a thread; the answer
//! comes back on a channel.

use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::Sender;

pub enum Picked {
    Folder(PathBuf),
    Failed(String),
}

fn dialog() -> Result<Option<PathBuf>, String> {
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = Command::new("osascript");
        c.args(["-e", "POSIX path of (choose folder with prompt \"Pick a folder to back up\")"]);
        c
    } else {
        let mut c = Command::new("zenity");
        c.args(["--file-selection", "--directory", "--title=Pick a folder to back up"]);
        c
    };
    let out = cmd.output().map_err(|_| "Install zenity to pick folders, or type the folder's path.".to_string())?;
    // Cancel exits with 1 and prints nothing.
    let path = String::from_utf8_lossy(&out.stdout).trim().trim_end_matches('/').to_string();
    Ok((out.status.success() && !path.is_empty()).then(|| PathBuf::from(path)))
}

pub fn folder(tx: Sender<Picked>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        match dialog() {
            Ok(Some(p)) => {
                let _ = tx.send(Picked::Folder(p));
            }
            Ok(None) => {}
            Err(e) => {
                let _ = tx.send(Picked::Failed(e));
            }
        }
        ctx.request_repaint();
    });
}
