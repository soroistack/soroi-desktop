use std::path::PathBuf;
#[cfg(not(target_os = "macos"))]
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::thread;

use eframe::egui;

use crate::format::tilde;

#[derive(Clone, Debug)]
pub enum Action {
    /// Runs `argv` in a new terminal window.
    Connect { argv: Vec<String>, name: String },
    /// Opens the config file at a line: $VISUAL or $EDITOR in a terminal, else the default app.
    Edit { file: PathBuf, line: usize },
}

pub struct Outcome {
    pub ok: bool,
    pub title: String,
    pub detail: String,
}

pub fn spawn(ctx: egui::Context, tx: Sender<Outcome>, a: Action, demo: bool, terminal: String) {
    thread::spawn(move || {
        let o = if demo {
            Outcome { ok: true, title: "Demo".into(), detail: "Nothing opened".into() }
        } else {
            run(a, &terminal)
        };
        let _ = tx.send(o);
        ctx.request_repaint();
    });
}

fn run(a: Action, terminal: &str) -> Outcome {
    let (r, title, detail) = match a {
        Action::Connect { argv, name } => (in_terminal(&argv, terminal), "Connecting", name),
        Action::Edit { file, line } => (edit(&file, line, terminal), "Opened", tilde(&file)),
    };
    match r {
        Ok(()) => Outcome { ok: true, title: title.into(), detail },
        Err(e) => Outcome { ok: false, title: "Failed".into(), detail: e },
    }
}

/// OpenSSH closes the window at once when it cannot connect. On its own errors (exit 255) the
/// window waits for Enter, so the message stays readable.
pub fn ssh_argv(args: &[String]) -> Vec<String> {
    let script = "ssh \"$@\"; s=$?; if [ $s -eq 255 ]; then printf '\\nPress Enter to close.'; read _; fi; exit $s";
    let mut v: Vec<String> = ["sh", "-c", script, "ssh"].map(String::from).to_vec();
    v.extend(args.iter().cloned());
    v
}

fn edit(file: &std::path::Path, line: usize, terminal: &str) -> Result<(), String> {
    let editor = std::env::var("VISUAL").or_else(|_| std::env::var("EDITOR")).unwrap_or_default();
    let mut words = crate::config::words(&editor);
    if words.is_empty() {
        return open_file(file);
    }
    words.push(format!("+{}", line.max(1)));
    words.push(file.display().to_string());
    in_terminal(&words, terminal)
}

#[cfg(target_os = "macos")]
fn open_file(file: &std::path::Path) -> Result<(), String> {
    soroi_desktop_mac::spawn("open", &["-t", &file.display().to_string()])
}

#[cfg(not(target_os = "macos"))]
fn open_file(file: &std::path::Path) -> Result<(), String> {
    detached(&["xdg-open".into(), file.display().to_string()])
}

/// Terminal.app runs the command. It ships with every Mac.
#[cfg(target_os = "macos")]
fn in_terminal(argv: &[String], _terminal: &str) -> Result<(), String> {
    use soroi_desktop_mac::{applescript_string, osascript, sh_quote};
    let cmd: Vec<String> = argv.iter().map(|a| sh_quote(a)).collect();
    let script =
        format!("tell application \"Terminal\"\nactivate\ndo script {}\nend tell", applescript_string(&cmd.join(" ")));
    osascript(&script).map(|_| ())
}

#[cfg(not(target_os = "macos"))]
fn in_terminal(argv: &[String], terminal: &str) -> Result<(), String> {
    let own = std::env::var("TERMINAL").unwrap_or_default();
    let known = [
        terminal,
        own.as_str(),
        "xdg-terminal-exec",
        "kitty",
        "ghostty",
        "foot",
        "alacritty",
        "wezterm",
        "konsole",
        "gnome-terminal",
        "ptyxis",
        "xterm",
    ];
    for t in known.iter().filter(|t| !t.trim().is_empty()) {
        let mut words = crate::config::words(t);
        let bin = words.remove(0);
        if !crate::sources::on_path(&bin) && !std::path::Path::new(&bin).is_file() {
            continue;
        }
        let mut full = vec![bin.clone()];
        full.extend(words);
        full.extend(run_flag(&bin).iter().map(|s| s.to_string()));
        full.extend(argv.iter().cloned());
        return detached(&full);
    }
    Err("No terminal found. Set terminal= in ~/.config/gangway/settings, or $TERMINAL.".into())
}

/// What a terminal wants before the command it runs.
#[cfg(not(target_os = "macos"))]
fn run_flag(bin: &str) -> &'static [&'static str] {
    let name = std::path::Path::new(bin).file_name().and_then(|n| n.to_str()).unwrap_or(bin);
    match name {
        "kitty" | "foot" | "xdg-terminal-exec" => &[],
        "wezterm" => &["start", "--"],
        "gnome-terminal" | "ptyxis" | "kgx" => &["--"],
        _ => &["-e"],
    }
}

/// Starts a program that outlives this window.
#[cfg(not(target_os = "macos"))]
fn detached(argv: &[String]) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    let mut child = Command::new(&argv[0])
        .args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map_err(|e| format!("{}: {e}", argv[0]))?;
    thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    #[test]
    fn terminal_flags() {
        assert!(super::run_flag("/usr/bin/kitty").is_empty());
        assert_eq!(super::run_flag("alacritty"), ["-e"]);
        assert_eq!(super::run_flag("wezterm"), ["start", "--"]);
    }

    #[test]
    fn ssh_waits_only_on_its_own_errors() {
        let v = super::ssh_argv(&["web".into()]);
        assert_eq!(v[0], "sh");
        assert_eq!(v.last().unwrap(), "web");
        assert!(v[2].contains("-eq 255"));
    }
}
