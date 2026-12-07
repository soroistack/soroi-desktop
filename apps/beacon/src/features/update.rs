//! "update <app>": updates the package of one app with Upkeep. Shown only when Upkeep is installed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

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
    /// Package that owns each desktop file. `None` when no package owns it, like an app in ~/.local.
    owners: HashMap<PathBuf, Option<String>>,
}

impl Updates {
    pub fn new(files: HashMap<String, PathBuf>) -> Updates {
        Updates { upkeep: spawn::which("upkeep").is_some(), files, owners: HashMap::new() }
    }

    /// One item per app that matches the text after "update". Empty for other queries.
    pub fn items(&mut self, q: &str, all: &[Item]) -> Vec<Item> {
        let Some(name) = app_query(q).filter(|_| self.upkeep) else { return Vec::new() };
        let mut scored: Vec<(f32, &Item)> = all
            .iter()
            .filter(|i| i.kind == "Application")
            .filter_map(|i| rank::score(name, i).map(|s| (s, i)))
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.title.cmp(&b.1.title)));
        scored
            .into_iter()
            .take(MAX)
            .map(|(_, app)| {
                let owner = self.files.get(&app.id).cloned().and_then(|f| self.owner(&f));
                item(app, owner)
            })
            .collect()
    }

    fn owner(&mut self, file: &Path) -> Option<String> {
        self.owners.entry(file.to_path_buf()).or_insert_with(|| owner_of(file)).clone()
    }
}

/// The app name in "update mailroom", without the prefix.
fn app_query(q: &str) -> Option<&str> {
    let lower = q.to_lowercase();
    let p = PREFIXES.iter().find(|p| lower.starts_with(*p))?;
    Some(q[p.len()..].trim()).filter(|n| !n.is_empty())
}

/// Asks pacman or dpkg which package installed the file. macOS apps get `None` and a search instead.
fn owner_of(file: &Path) -> Option<String> {
    if cfg!(target_os = "macos") {
        return None;
    }
    if spawn::which("pacman").is_some() {
        let out = Command::new("pacman").arg("-Qqo").arg(file).output().ok()?;
        return out.status.success().then(|| first_line(&out.stdout)).flatten();
    }
    if spawn::which("dpkg-query").is_some() {
        let out = Command::new("dpkg-query").arg("-S").arg(file).output().ok()?;
        return out.status.success().then(|| dpkg_owner(&String::from_utf8_lossy(&out.stdout))).flatten();
    }
    None
}

fn first_line(bytes: &[u8]) -> Option<String> {
    String::from_utf8_lossy(bytes).lines().next().map(str::trim).filter(|l| !l.is_empty()).map(String::from)
}

/// `dpkg-query -S` prints "pkg: /path", or "pkg1, pkg2: /path" when several own it.
fn dpkg_owner(out: &str) -> Option<String> {
    let (pkgs, _) = out.lines().next()?.split_once(": ")?;
    let pkg = pkgs.split(", ").next()?.trim();
    let pkg = pkg.split(':').next().unwrap_or(pkg);
    (!pkg.is_empty()).then(|| pkg.to_string())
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
        assert_eq!(app_query("update "), None);
        assert_eq!(app_query("updates"), None);
        assert_eq!(app_query("mailroom"), None);
    }

    #[test]
    fn dpkg_owners_are_read() {
        assert_eq!(dpkg_owner("firefox-esr: /usr/share/applications/firefox-esr.desktop\n").as_deref(), Some("firefox-esr"));
        assert_eq!(dpkg_owner("libfoo:amd64, foo: /usr/share/x\n").as_deref(), Some("libfoo"));
        assert_eq!(dpkg_owner(""), None);
    }
}
