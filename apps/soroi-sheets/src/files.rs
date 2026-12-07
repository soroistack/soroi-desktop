//! The system file dialog: zenity on Linux, AppleScript on macOS. Runs on a thread; the answer comes
//! back on a channel.

use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::Sender;

pub enum Picked {
    Open(PathBuf),
    Save(PathBuf),
    Failed(String),
}

fn run(cmd: &mut Command) -> Result<Option<PathBuf>, String> {
    let out = cmd.output().map_err(|_| "Install zenity to pick files, or drop a spreadsheet file on the window.".to_string())?;
    // Cancel exits with 1 and prints nothing.
    let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
    Ok((out.status.success() && !path.is_empty()).then(|| PathBuf::from(path)))
}

fn dialog(save: Option<&str>) -> Result<Option<PathBuf>, String> {
    if cfg!(target_os = "macos") {
        let script = match save {
            Some(name) => format!("POSIX path of (choose file name default name \"{}\")", name.replace('"', "")),
            None => "POSIX path of (choose file of type {\"xlsx\", \"xlsm\", \"ods\", \"csv\", \"tsv\", \"txt\", \"org.openxmlformats.spreadsheetml.sheet\", \"org.oasis-open.opendocument.spreadsheet\", \"public.comma-separated-values-text\"})".into(),
        };
        return run(Command::new("osascript").args(["-e", &script]));
    }
    let mut cmd = Command::new("zenity");
    cmd.arg("--file-selection");
    if let Some(name) = save {
        cmd.args(["--save", "--confirm-overwrite", "--title=Export"]).arg(format!("--filename={name}"));
    } else {
        cmd.args(["--title=Open a spreadsheet", "--file-filter=Spreadsheets | *.xlsx *.xlsm *.ods *.csv *.tsv *.txt", "--file-filter=All files | *"]);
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

/// Asks where to save `bytes`, then writes them there.
pub fn save(name: String, bytes: Vec<u8>, tx: Sender<Picked>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        match dialog(Some(&name)) {
            Ok(Some(p)) => {
                let msg = match std::fs::write(&p, bytes) {
                    Ok(()) => Picked::Save(p),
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
pub fn reveal(path: &std::path::Path) -> Result<(), String> {
    let (opener, args) = if cfg!(target_os = "macos") {
        ("open", vec!["-R".as_ref(), path.as_os_str()])
    } else {
        ("xdg-open", vec![path.parent().unwrap_or(path).as_os_str()])
    };
    let null = std::process::Stdio::null;
    Command::new(opener).args(args).stdin(null()).stdout(null()).stderr(null()).spawn().map(|_| ()).map_err(|e| format!("{opener}: {e}"))
}
