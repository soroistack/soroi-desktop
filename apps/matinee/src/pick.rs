//! The system file dialog: zenity on Linux, AppleScript on macOS. Runs on a thread; the answer
//! comes back on a channel.

use std::process::Command;
use std::sync::mpsc::Sender;

pub enum Picked {
    Media(Vec<String>),
    Subtitle(String),
    Failed(String),
}

fn run(cmd: &mut Command) -> Result<Vec<String>, String> {
    let out = cmd.output().map_err(|_| "Install zenity to pick files, or drop a file on the window.".to_string())?;
    // Cancel exits with 1 and prints nothing.
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(if out.status.success() {
        text.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()
    } else {
        Vec::new()
    })
}

fn dialog(subtitle: bool) -> Result<Vec<String>, String> {
    if cfg!(target_os = "macos") {
        let script = if subtitle {
            "POSIX path of (choose file with prompt \"Add a subtitle file\")".to_string()
        } else {
            "set fs to choose file with prompt \"Open a video\" with multiple selections allowed\nset out to \"\"\nrepeat with f in fs\nset out to out & POSIX path of f & linefeed\nend repeat\nreturn out".to_string()
        };
        return run(Command::new("osascript").args(["-e", &script]));
    }
    let mut cmd = Command::new("zenity");
    cmd.arg("--file-selection").arg("--separator=\n");
    if subtitle {
        let pats: Vec<String> = crate::playlist::SUBS.iter().map(|e| format!("*.{e}")).collect();
        cmd.arg(format!("--file-filter=Subtitles | {}", pats.join(" "))).arg("--title=Add a subtitle file");
    } else {
        let pats: Vec<String> =
            crate::playlist::VIDEO.iter().chain(crate::playlist::AUDIO).map(|e| format!("*.{e}")).collect();
        cmd.arg("--multiple").arg(format!("--file-filter=Video and audio | {}", pats.join(" ")));
        cmd.args(["--file-filter=All files | *", "--title=Open a video"]);
    }
    run(&mut cmd)
}

pub fn open(subtitle: bool, tx: Sender<Picked>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        let msg = match dialog(subtitle) {
            Ok(v) if v.is_empty() => None,
            Ok(mut v) if subtitle => Some(Picked::Subtitle(v.remove(0))),
            Ok(v) => Some(Picked::Media(v)),
            Err(e) => Some(Picked::Failed(e)),
        };
        if let Some(m) = msg {
            let _ = tx.send(m);
        }
        ctx.request_repaint();
    });
}
