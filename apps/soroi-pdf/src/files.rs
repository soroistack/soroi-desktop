//! The system file dialog: zenity on Linux, AppleScript on macOS. Runs on a thread; the answer comes
//! back on a channel.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::Sender;

/// What the dialog was for, so the answer goes to the right place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Open,
    AddPages,
    /// Save the bytes, then open the new file.
    SaveAs,
    Export,
}

pub enum Picked {
    Open(Purpose, PathBuf),
    Saved(Purpose, PathBuf),
    Failed(String),
}

fn run(cmd: &mut Command) -> Result<Option<PathBuf>, String> {
    let out = cmd.output().map_err(|_| "Install zenity to pick files, or drop a PDF on the window.".to_string())?;
    // Cancel exits with 1 and prints nothing.
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok((out.status.success() && !path.is_empty()).then(|| PathBuf::from(path)))
}

fn dialog(save: Option<&str>, title: &str) -> Result<Option<PathBuf>, String> {
    if cfg!(target_os = "macos") {
        let script = match save {
            Some(name) => format!("POSIX path of (choose file name default name \"{}\")", name.replace('"', "")),
            None => format!("POSIX path of (choose file with prompt \"{title}\" of type {{\"pdf\", \"com.adobe.pdf\"}})"),
        };
        return run(Command::new("osascript").args(["-e", &script]));
    }
    let mut cmd = Command::new("zenity");
    cmd.arg("--file-selection").arg(format!("--title={title}"));
    if let Some(name) = save {
        cmd.args(["--save", "--confirm-overwrite"]).arg(format!("--filename={name}"));
    } else {
        cmd.args(["--file-filter=PDF files | *.pdf *.PDF", "--file-filter=All files | *"]);
    }
    run(&mut cmd)
}

pub fn open(purpose: Purpose, tx: Sender<Picked>, ctx: eframe::egui::Context) {
    let title = if purpose == Purpose::AddPages { "Add pages from a PDF" } else { "Open a PDF" };
    std::thread::spawn(move || {
        match dialog(None, title) {
            Ok(Some(p)) => {
                let _ = tx.send(Picked::Open(purpose, p));
            }
            Ok(None) => {}
            Err(e) => {
                let _ = tx.send(Picked::Failed(e));
            }
        }
        ctx.request_repaint();
    });
}

/// Asks where to save `bytes`, then writes them there.
pub fn save(purpose: Purpose, name: String, bytes: Vec<u8>, tx: Sender<Picked>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        match dialog(Some(&name), "Save the PDF") {
            Ok(Some(p)) => {
                let p = if p.extension().is_none() { p.with_extension("pdf") } else { p };
                let msg = match std::fs::write(&p, bytes) {
                    Ok(()) => Picked::Saved(purpose, p),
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

/// Shows the file in the file manager. Finder selects it; on Linux xdg-open opens its folder.
pub fn reveal(path: &Path) -> Result<(), String> {
    let (opener, args) = if cfg!(target_os = "macos") {
        ("open", vec!["-R".as_ref(), path.as_os_str()])
    } else {
        ("xdg-open", vec![path.parent().unwrap_or(path).as_os_str()])
    };
    let null = std::process::Stdio::null;
    Command::new(opener).args(args).stdin(null()).stdout(null()).stderr(null()).spawn().map(|_| ()).map_err(|e| format!("{opener}: {e}"))
}

/// Sends a PDF to the default printer with CUPS' `lp`, which Linux and macOS both have.
pub fn print(bytes: &[u8], name: &str) -> Result<(), String> {
    let path = std::env::temp_dir().join(format!("soroi-pdf-print-{}.pdf", crate::util::random_u64()));
    std::fs::write(&path, bytes).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
    let out = Command::new("lp").arg("-t").arg(name).arg(&path).output();
    // lp has sent the file to the print server when it returns.
    let _ = std::fs::remove_file(&path);
    let out = out.map_err(|_| "Printing needs CUPS (the lp command).".to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}
