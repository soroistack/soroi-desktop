//! Runs a job: the upgrade, an install, an update or a removal. Jobs run in the background with default answers.
//! The terminal stays for people who want to answer pacman's questions themselves.
#![cfg_attr(target_os = "macos", allow(dead_code, unused_imports))]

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

/// macOS: every Homebrew job runs in the background, so Upkeep opens no terminal.
#[cfg(target_os = "macos")]
pub fn find() -> Option<Terminal> {
    None
}

/// `$TERMINAL` first, then the common terminals in order.
#[cfg(not(target_os = "macos"))]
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

pub enum Out {
    Line(String),
    Done(Option<i32>),
}

/// Runs `cmd` without a terminal and sends each output line. `env` puts Upkeep's `sudo` first on PATH,
/// so root steps ask for the password in the window. Returns the shell's process id too.
pub fn run_background(cmd: &str, env: Vec<(String, String)>, ctx: egui::Context) -> Result<(Receiver<Out>, u32), String> {
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;
    let mut child = Command::new("sh")
        .arg("-c")
        .arg(format!("exec 2>&1; {cmd}"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .env("LC_ALL", "C")
        .envs(mac_env())
        .envs(env)
        .spawn()
        .map_err(|e| format!("cannot run sh: {e}"))?;
    let out = child.stdout.take().ok_or("no output pipe")?;
    let pid = child.id();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(out).split(b'\n').map_while(Result::ok) {
            let line = strip_ansi(&String::from_utf8_lossy(&line));
            // Download progress redraws one line with \r. Only its last state is worth a row.
            let line = line.rsplit('\r').find(|s| !s.trim().is_empty()).unwrap_or_default().trim_end().to_string();
            if !line.is_empty() {
                let _ = tx.send(Out::Line(line));
                ctx.request_repaint();
            }
        }
        let code = child.wait().ok().and_then(|s| s.code());
        let _ = tx.send(Out::Done(code));
        ctx.request_repaint();
    });
    Ok((rx, pid))
}

/// macOS: an app started from Finder or the Dock gets a short PATH without Homebrew's folder,
/// and Homebrew must not update its lists in the middle of a job. Linux keeps its environment.
fn mac_env() -> Vec<(String, String)> {
    if !cfg!(target_os = "macos") {
        return Vec::new();
    }
    let path = std::env::var("PATH").unwrap_or_default();
    let mut dirs = vec!["/opt/homebrew/bin", "/usr/local/bin"];
    dirs.extend(path.split(':').filter(|d| !d.is_empty()));
    dirs.dedup();
    let mut env = vec![("PATH".to_string(), dirs.join(":"))];
    env.extend(crate::check::brew::ENV.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    env
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            if it.peek() == Some(&'[') {
                it.next();
                for d in it.by_ref() {
                    if d.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// pkexec exits 126 when the person closes the password dialog, and 127 when polkit refuses.
pub fn auth_failed(code: Option<i32>) -> bool {
    matches!(code, Some(126 | 127))
}

/// pkexec prints one of these when no polkit agent runs, so no password dialog can open.
/// yay and paru then exit 1, so the exit code alone does not tell.
pub fn no_agent(lines: &[String]) -> bool {
    lines.iter().any(|l| {
        l.contains("No authentication agent found") || l.contains("Error creating textual authentication agent")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_missing_polkit_agent() {
        let tty = "Error creating textual authentication agent: Error opening current controlling terminal";
        assert!(no_agent(&["==> Finished making: x".into(), tty.into()]));
        assert!(!no_agent(&["error: failed to commit transaction".into()]));
    }

    #[test]
    fn strips_colors() {
        assert_eq!(strip_ansi("\u{1b}[1;32m::\u{1b}[0m Synchronizing"), ":: Synchronizing");
    }
}
