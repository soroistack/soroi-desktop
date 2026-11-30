//! XDG autostart files in ~/.config/autostart, for desktops that read them: GNOME, KDE, XFCE and others.
//! Setup's files start with "soroi-setup-", so a new run or a removal touches only those.

use std::path::{Path, PathBuf};

use super::{Existing, Plan, config_dir, tilde};
use crate::catalog::Wire;

const PREFIX: &str = "soroi-setup-";

fn dir() -> PathBuf {
    config_dir().join("autostart")
}

fn ours(p: &Path) -> bool {
    p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(PREFIX) && n.ends_with(".desktop"))
}

fn desktop_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<PathBuf> =
        entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "desktop")).collect();
    files.sort();
    files
}

/// The Exec lines of the user's and the system's autostart files, without setup's own.
pub fn existing() -> Existing {
    let mut ex = Existing::default();
    for f in desktop_files(&dir()).into_iter().chain(desktop_files(Path::new("/etc/xdg/autostart"))) {
        if ours(&f) {
            continue;
        }
        let text = std::fs::read_to_string(&f).unwrap_or_default();
        if text.lines().any(|l| l.trim() == "Hidden=true") {
            continue;
        }
        ex.starts.extend(text.lines().filter_map(|l| l.strip_prefix("Exec=")).map(String::from));
    }
    ex
}

/// `sh -c "cmd"` in the quoting the desktop entry spec asks for.
fn exec(cmd: &str) -> String {
    let mut q = String::new();
    for c in cmd.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            q.push('\\');
        }
        q.push(c);
    }
    format!("sh -c \"{}\"", q.replace('\\', "\\\\"))
}

fn slug(cmd: &str) -> String {
    let s: String = cmd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
}

fn entries(plan: &Plan) -> Vec<(PathBuf, String)> {
    plan.keep
        .iter()
        .filter_map(|(app, item)| match *item {
            Wire::Start { cmd, .. } => Some((
                dir().join(format!("{PREFIX}{}.desktop", slug(cmd))),
                format!(
                    "[Desktop Entry]\nType=Application\nName={} ({cmd})\nExec={}\nNoDisplay=true\n\
                     X-GNOME-Autostart-enabled=true\nX-Soroi-Setup=true\n",
                    app.label,
                    exec(cmd)
                ),
            )),
            _ => None,
        })
        .collect()
}

pub fn preview(plan: &Plan) -> Vec<(String, String)> {
    entries(plan).into_iter().map(|(p, text)| (tilde(&p), text)).collect()
}

pub fn write(plan: &Plan) -> Result<Vec<String>, String> {
    remove()?;
    let mut done = Vec::new();
    for (path, text) in entries(plan) {
        std::fs::create_dir_all(dir()).map_err(|e| format!("cannot create {}: {e}", tilde(&dir())))?;
        std::fs::write(&path, text).map_err(|e| format!("cannot write {}: {e}", tilde(&path)))?;
        done.push(format!("wrote {}", tilde(&path)));
    }
    Ok(done)
}

pub fn remove() -> Result<Vec<String>, String> {
    let mut done = Vec::new();
    for f in desktop_files(&dir()).into_iter().filter(|f| ours(f)) {
        std::fs::remove_file(&f).map_err(|e| format!("cannot delete {}: {e}", tilde(&f)))?;
        done.push(format!("deleted {}", tilde(&f)));
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_exec_and_names_files() {
        assert_eq!(exec("backdrop --daemon"), "sh -c \"backdrop --daemon\"");
        assert_eq!(exec("echo \"$HOME\""), "sh -c \"echo \\\\\"\\\\$HOME\\\\\"\"");
        assert_eq!(slug("beacon --clipboard-watch"), "beacon-clipboard-watch");
    }
}
