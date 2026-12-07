//! "update <app>": updates the package of one app with Upkeep. Shown only when Upkeep is installed.
//! "update " alone lists every app that a package installed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::items::{Accent, Action, Item, Run, Visual};
use crate::platform::spawn;
use crate::search::rank;
use crate::theme::parts::Icon;

const PREFIXES: [&str; 2] = ["update ", "upgrade "];
const MAX: usize = 3;

pub struct Updates {
    upkeep: bool,
    /// Desktop file of each app item, by item id.
    files: HashMap<String, PathBuf>,
    /// Package that owns each desktop file, read once at the first "update". Apps in ~/.local have none.
    owners: Option<HashMap<PathBuf, String>>,
}

impl Updates {
    pub fn new(files: HashMap<String, PathBuf>) -> Updates {
        Updates { upkeep: spawn::which("upkeep").is_some(), files, owners: None }
    }

    /// One item per app that matches the text after "update". Empty for other queries.
    pub fn items(&mut self, q: &str, all: &[Item]) -> Vec<Item> {
        let Some(name) = app_query(q).filter(|_| self.upkeep) else { return Vec::new() };
        if name.is_empty() {
            let mut out: Vec<Item> = all
                .iter()
                .filter(|i| i.kind == "Application")
                .filter_map(|app| self.owner(&app.id).map(|pkg| item(app, Some(pkg))))
                .collect();
            out.sort_by_key(|i| i.title.to_lowercase());
            return out;
        }
        let mut scored: Vec<(f32, &Item)> = all
            .iter()
            .filter(|i| i.kind == "Application")
            .filter_map(|i| rank::score(name, i).map(|s| (s, i)))
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.title.cmp(&b.1.title)));
        scored
            .into_iter()
            .take(MAX)
            .map(|(_, app)| item(app, self.owner(&app.id)))
            .collect()
    }

    fn owner(&mut self, id: &str) -> Option<String> {
        let file = self.files.get(id)?;
        self.owners.get_or_insert_with(owners).get(file).cloned()
    }
}

/// The app name in "update mailroom", without the prefix. Empty for "update " alone.
fn app_query(q: &str) -> Option<&str> {
    let q = q.trim_start();
    let lower = q.to_lowercase();
    let p = PREFIXES.iter().find(|p| lower.starts_with(*p))?;
    Some(q[p.len()..].trim())
}

/// Desktop files of all installed packages, from the pacman or dpkg database. Takes some 20 ms.
fn owners() -> HashMap<PathBuf, String> {
    let mut out = HashMap::new();
    if cfg!(target_os = "macos") {
        return out;
    }
    for dir in read_dir(Path::new("/var/lib/pacman/local")) {
        let Ok(files) = std::fs::read_to_string(dir.join("files")) else { continue };
        let desktop: Vec<&str> = files.lines().filter(|l| is_desktop_file(l)).collect();
        if desktop.is_empty() {
            continue;
        }
        let Some(name) = std::fs::read_to_string(dir.join("desc")).ok().and_then(|d| pacman_name(&d)) else { continue };
        out.extend(desktop.into_iter().map(|l| (Path::new("/").join(l), name.clone())));
    }
    for list in read_dir(Path::new("/var/lib/dpkg/info")) {
        if list.extension().is_none_or(|e| e != "list") {
            continue;
        }
        let Some(stem) = list.file_stem().and_then(|s| s.to_str()) else { continue };
        let name = stem.split(':').next().unwrap_or(stem).to_string();
        let Ok(files) = std::fs::read_to_string(&list) else { continue };
        out.extend(files.lines().filter(|l| is_desktop_file(l)).map(|l| (PathBuf::from(l), name.clone())));
    }
    out
}

fn read_dir(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}

fn is_desktop_file(line: &str) -> bool {
    line.trim_start_matches('/').starts_with("usr/share/applications/") && line.ends_with(".desktop")
}

/// The `%NAME%` field of a pacman `desc` file.
fn pacman_name(desc: &str) -> Option<String> {
    let mut lines = desc.lines();
    lines.by_ref().find(|l| *l == "%NAME%")?;
    lines.next().map(str::trim).filter(|n| !n.is_empty()).map(String::from)
}

fn item(app: &Item, owner: Option<String>) -> Item {
    let (subtitle, run) = match &owner {
        Some(pkg) => (format!("{pkg}, with Upkeep"), upkeep(&["--update", pkg])),
        None => {
            let q = app.title.to_lowercase();
            ("Not from a package. Find it in Upkeep".to_string(), upkeep(&["--page", "packages", "--query", &q]))
        }
    };
    let mut actions = vec![Action::new("Update with Upkeep", Icon::Restart, run).hint("Enter")];
    if let Some(pkg) = owner {
        actions.push(Action::new("Copy Package Name", Icon::Copy, Run::Copy(pkg)));
    }
    Item {
        id: format!("update:{}", app.id),
        title: format!("Update {}", app.title),
        subtitle,
        keywords: Vec::new(),
        visual: match &app.visual {
            Visual::App(icon) => Visual::App(icon.clone()),
            Visual::Glyph(..) => Visual::Glyph(Icon::Restart, Accent::Foam),
        },
        kind: "Upkeep",
        actions,
    }
}

fn upkeep(args: &[&str]) -> Run {
    Run::Command(std::iter::once("upkeep").chain(args.iter().copied()).map(String::from).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_name_follows_the_prefix() {
        assert_eq!(app_query("update mailroom"), Some("mailroom"));
        assert_eq!(app_query("Upgrade  Firefox "), Some("Firefox"));
        assert_eq!(app_query("update "), Some(""));
        assert_eq!(app_query("update"), None);
        assert_eq!(app_query("updates"), None);
        assert_eq!(app_query("mailroom"), None);
    }

    #[test]
    fn pacman_names_are_read() {
        assert_eq!(pacman_name("%NAME%\nsoroi-mailroom-bin\n\n%VERSION%\n0.2.1-1\n").as_deref(), Some("soroi-mailroom-bin"));
        assert_eq!(pacman_name("%VERSION%\n1\n"), None);
    }

    #[test]
    fn desktop_files_are_told_apart() {
        assert!(is_desktop_file("usr/share/applications/mailroom.desktop"));
        assert!(is_desktop_file("/usr/share/applications/firefox.desktop"));
        assert!(!is_desktop_file("usr/share/applications/"));
        assert!(!is_desktop_file("usr/share/doc/x.desktop"));
    }
}
