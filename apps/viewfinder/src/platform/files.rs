//! Shows a file in the file manager: Burrow when it is installed, otherwise the user's default one.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::launch;

/// File managers that take a file argument and select it. Others get the folder.
const SELECTS: [(&str, &[&str]); 6] = [
    ("nautilus", &["--select"]),
    ("dolphin", &["--select"]),
    ("caja", &["--select"]),
    ("nemo", &[]),
    ("thunar", &[]),
    ("burrow", &[]),
];

pub fn reveal(file: &Path) -> Result<(), String> {
    if cfg!(target_os = "macos") && !super::dry() {
        return soroi_desktop_mac::reveal(file);
    }
    let argv = match burrow() {
        Some(b) => vec![b.display().to_string(), file.display().to_string()],
        None => default_argv(default_manager().as_deref().unwrap_or(""), file),
    };
    if super::dry() {
        eprintln!("dry: reveal: {}", argv.join(" "));
        return Ok(());
    }
    launch::spawn_detached(&argv)
}

/// Next to Viewfinder first. A hotkey can run without ~/.local/bin in PATH.
fn burrow() -> Option<PathBuf> {
    let sibling = std::env::current_exe()
        .ok()
        .and_then(|p| Some(p.parent()?.to_path_buf()));
    let path = std::env::var_os("PATH").unwrap_or_default();
    sibling
        .into_iter()
        .chain(std::env::split_paths(&path))
        .map(|d| d.join("burrow"))
        .find(|p| p.is_file())
}

/// The desktop id that opens folders, such as `org.gnome.Nautilus.desktop`.
fn default_manager() -> Option<String> {
    let out = Command::new("xdg-mime")
        .args(["query", "default", "inode/directory"])
        .output()
        .ok()?;
    let id = String::from_utf8_lossy(&out.stdout).trim().to_lowercase();
    (!id.is_empty()).then_some(id)
}

fn default_argv(desktop: &str, file: &Path) -> Vec<String> {
    let known = SELECTS.iter().find(|(name, _)| {
        let id = desktop.strip_suffix(".desktop").unwrap_or(desktop);
        id.rsplit('.').next() == Some(*name)
    });
    let file_s = file.display().to_string();
    match known {
        Some((name, flags)) => std::iter::once(name.to_string())
            .chain(flags.iter().map(|f| f.to_string()))
            .chain([file_s])
            .collect(),
        None => {
            let dir = file.parent().unwrap_or(file).display().to_string();
            vec!["xdg-open".into(), dir]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_managers_select_the_file() {
        let f = Path::new("/v/a.mp4");
        let nautilus = default_argv("org.gnome.nautilus.desktop", f);
        assert_eq!(nautilus, ["nautilus", "--select", "/v/a.mp4"]);
        assert_eq!(default_argv("thunar.desktop", f), ["thunar", "/v/a.mp4"]);
        assert_eq!(default_argv("pcmanfm.desktop", f), ["xdg-open", "/v"]);
        assert_eq!(default_argv("", f), ["xdg-open", "/v"]);
    }
}
