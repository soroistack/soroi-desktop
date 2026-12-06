//! The system file dialog: zenity on Linux, AppleScript on macOS. Runs on a thread; the answer comes
//! back on a channel.

use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::Sender;

pub enum Picked {
    Open(PathBuf),
    Saved(PathBuf),
    Failed(String),
}

fn run(cmd: &mut Command) -> Result<Option<PathBuf>, String> {
    let out = cmd.output().map_err(|_| "Install zenity to pick files, or drop a .docx file on the window.".to_string())?;
    // Cancel exits with 1 and prints nothing.
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok((out.status.success() && !path.is_empty()).then(|| PathBuf::from(path)))
}

fn dialog(save: Option<(&str, &str)>) -> Result<Option<PathBuf>, String> {
    if cfg!(target_os = "macos") {
        let script = match save {
            Some((name, _)) => format!("POSIX path of (choose file name default name \"{}\")", name.replace('"', "")),
            None => "POSIX path of (choose file of type {\"docx\", \"org.openxmlformats.wordprocessingml.document\"})".into(),
        };
        return run(Command::new("osascript").args(["-e", &script]));
    }
    let mut cmd = Command::new("zenity");
    cmd.arg("--file-selection");
    match save {
        Some((name, ext)) => {
            let label = if ext == "pdf" { "PDF files" } else { "Word files" };
            cmd.arg(format!("--file-filter={label} | *.{ext}"));
            cmd.args(["--save", "--confirm-overwrite"]).arg(format!("--title=Save as .{ext}")).arg(format!("--filename={name}"));
        }
        None => {
            cmd.args(["--file-filter=Word files | *.docx", "--file-filter=All files | *", "--title=Open a Word file"]);
        }
    }
    run(&mut cmd)
}

pub fn open(tx: Sender<Picked>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        match dialog(None) {
            Ok(Some(p)) => {
                let _ = tx.send(Picked::Open(p));
            }
            Ok(None) => {}
            Err(e) => {
                let _ = tx.send(Picked::Failed(e));
            }
        }
        ctx.request_repaint();
    });
}

/// Asks where to save `bytes` as `<name>.<ext>`, then writes them there.
pub fn save(name: String, ext: &'static str, bytes: Vec<u8>, tx: Sender<Picked>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        let file = format!("{}.{ext}", name.replace(['/', '\\'], "-"));
        match dialog(Some((&file, ext))) {
            Ok(Some(mut p)) => {
                if p.extension().is_none() {
                    p.set_extension(ext);
                }
                let msg = match std::fs::write(&p, bytes) {
                    Ok(()) => Picked::Saved(p),
                    Err(e) => Picked::Failed(format!("Cannot write {}: {e}", p.display())),
                };
                let _ = tx.send(msg);
            }
            Ok(None) => {}
            Err(e) => {
                let _ = tx.send(Picked::Failed(e));
            }
        }
        ctx.request_repaint();
    });
}
