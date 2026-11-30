use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Starts a program in its own session, so it keeps running after Beacon exits.
pub fn detached(argv: &[String], dir: Option<&Path>, env: &[(String, String)]) -> Result<(), String> {
    let (prog, args) = argv.split_first().ok_or("empty command")?;
    let mut cmd = Command::new(prog);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Some(d) = dir.filter(|d| d.is_dir()) {
        cmd.current_dir(d);
    }
    for (k, v) in env {
        cmd.env(k, v);
    }
    // SAFETY: setsid is async-signal-safe and touches no memory of the parent.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    cmd.spawn().map(|_| ()).map_err(|e| format!("{prog}: {e}"))
}

pub fn which(name: &str) -> Option<PathBuf> {
    if name.contains('/') {
        return Path::new(name).is_file().then(|| PathBuf::from(name));
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| is_executable(p))
}

fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

const TERMINALS: [&str; 8] = ["kitty", "foot", "alacritty", "ghostty", "wezterm", "konsole", "gnome-terminal", "xterm"];

/// Wraps `argv` so it runs in a terminal window. Uses xdg-terminal-exec, then $TERMINAL, then a known terminal.
pub fn in_terminal(argv: &[String]) -> Vec<String> {
    if which("xdg-terminal-exec").is_some() {
        return ["xdg-terminal-exec".to_string()].into_iter().chain(argv.iter().cloned()).collect();
    }
    let term = std::env::var("TERMINAL")
        .ok()
        .filter(|t| !t.trim().is_empty())
        .or_else(|| TERMINALS.iter().find(|t| which(t).is_some()).map(|t| t.to_string()))
        .unwrap_or_else(|| "xterm".into());
    terminal_argv(&term, argv)
}

/// Terminals differ in how they take a command: kitty and foot take it as is, the others after a flag.
fn terminal_argv(term: &str, argv: &[String]) -> Vec<String> {
    let base = Path::new(term).file_name().and_then(|n| n.to_str()).unwrap_or(term);
    let flag: &[&str] = match base {
        "kitty" | "foot" => &[],
        "wezterm" => &["start", "--"],
        "gnome-terminal" => &["--"],
        _ => &["-e"],
    };
    std::iter::once(term.to_string()).chain(flag.iter().map(|f| f.to_string())).chain(argv.iter().cloned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn terminals_get_their_own_flags() {
        assert_eq!(terminal_argv("kitty", &s(&["htop"])), s(&["kitty", "htop"]));
        assert_eq!(terminal_argv("/usr/bin/alacritty", &s(&["htop"])), s(&["/usr/bin/alacritty", "-e", "htop"]));
        assert_eq!(terminal_argv("wezterm", &s(&["htop"])), s(&["wezterm", "start", "--", "htop"]));
    }
}
