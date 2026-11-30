//! Runs pacman in a terminal: the upgrade, an install or a removal. Pacman asks questions there, so the person answers them, not Upkeep.

use std::path::Path;
use std::process::Command;
use std::sync::mpsc::{self, Receiver};

use eframe::egui;

use crate::check::system;

pub struct Terminal {
    pub name: String,
    prog: String,
    /// Arguments that go before the command, like `-e`.
    before: Vec<&'static str>,
}

fn args_for(name: &str) -> Option<Vec<&'static str>> {
    Some(match name {
        "kitty" => vec!["--title", "Upkeep"],
        "foot" => vec!["--title", "Upkeep"],
        "alacritty" => vec!["--title", "Upkeep", "-e"],
        "ghostty" | "konsole" | "xterm" | "urxvt" | "st" | "terminator" | "tilix" => vec!["-e"],
        "wezterm" => vec!["start", "--"],
        // Without --wait, gnome-terminal returns at once and the check runs too early.
        "gnome-terminal" => vec!["--wait", "--"],
        "xfce4-terminal" => vec!["--disable-server", "-x"],
        _ => return None,
    })
}

const KNOWN: [&str; 12] =
    ["kitty", "foot", "alacritty", "ghostty", "wezterm", "konsole", "gnome-terminal", "xfce4-terminal", "tilix", "terminator", "urxvt", "xterm"];

/// `$TERMINAL` first, then the common terminals in order.
pub fn find() -> Option<Terminal> {
    if let Ok(t) = std::env::var("TERMINAL") {
        let prog = t.split_whitespace().next().unwrap_or_default().to_string();
        let name = Path::new(&prog).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if !name.is_empty() && (system::has(&prog) || Path::new(&prog).is_file()) {
            let before = args_for(&name).unwrap_or_else(|| vec!["-e"]);
            return Some(Terminal { name, prog, before });
        }
    }
    KNOWN.iter().find(|n| system::has(n)).map(|n| Terminal { name: n.to_string(), prog: n.to_string(), before: args_for(n).unwrap_or_default() })
}

/// The shell script the terminal runs. It keeps the window open so the person can read the result.
/// `what` names the job in the last line, like `Install`.
pub fn script(cmd: &str, what: &str) -> String {
    format!(
        "{cmd}; s=$?; echo; if [ $s -eq 0 ]; then echo '{what} finished.'; else echo \"{what} stopped (exit code $s).\"; fi; \
         printf 'Press Enter to close this window. '; read _; exit $s"
    )
}

/// Opens the terminal with `cmd`. The receiver gets the exit code when the window closes.
pub fn run(term: &Terminal, cmd: &str, what: &str, ctx: egui::Context) -> Result<Receiver<Option<i32>>, String> {
    let mut c = Command::new(&term.prog);
    c.args(&term.before).arg("sh").arg("-c").arg(script(cmd, what));
    let mut child = c.spawn().map_err(|e| format!("cannot open {}: {e}", term.name))?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let code = child.wait().ok().and_then(|s| s.code());
        let _ = tx.send(code);
        ctx.request_repaint();
    });
    Ok(rx)
}

/// Opens a web page in the default browser.
pub fn open_url(url: &str) -> Result<(), String> {
    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    Command::new(opener).arg(url).spawn().map(|_| ()).map_err(|e| format!("cannot run {opener}: {e}"))
}
