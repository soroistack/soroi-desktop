//! Desktop entries (`.desktop` files), as the freedesktop Desktop Entry spec describes them.
#![cfg_attr(target_os = "macos", allow(dead_code, unused_imports))]

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::platform::spawn;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    /// Desktop file id without ".desktop", like "org.gnome.Nautilus".
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    pub generic: String,
    pub comment: String,
    pub exec: String,
    pub icon: String,
    pub terminal: bool,
    pub dir: Option<String>,
    pub keywords: Vec<String>,
    pub actions: Vec<DesktopAction>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DesktopAction {
    pub name: String,
    pub exec: String,
}

/// Application folders in XDG order. The user's own folder comes first, so its files override system ones.
fn app_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = dirs::data_dir().into_iter().collect();
    let data =
        std::env::var("XDG_DATA_DIRS").ok().filter(|v| !v.is_empty()).unwrap_or("/usr/local/share:/usr/share".into());
    dirs.extend(data.split(':').filter(|d| !d.is_empty()).map(PathBuf::from));
    let flatpak = [
        dirs::data_dir().map(|d| d.join("flatpak/exports/share")),
        Some(PathBuf::from("/var/lib/flatpak/exports/share")),
    ];
    for f in flatpak.into_iter().flatten() {
        if !dirs.contains(&f) {
            dirs.push(f);
        }
    }
    dirs.into_iter().map(|d| d.join("applications")).collect()
}

#[cfg(target_os = "macos")]
pub fn scan() -> Vec<Entry> {
    super::mac::scan()
}

/// Every visible application. The first file with a given id wins, even when it hides the app.
#[cfg(not(target_os = "macos"))]
pub fn scan() -> Vec<Entry> {
    let desktops: Vec<String> = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .split(':')
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase)
        .collect();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for dir in app_dirs() {
        let mut files = Vec::new();
        collect(&dir, &dir, &mut files);
        files.sort();
        for (id, path) in files {
            if !seen.insert(id.clone()) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            if let Some(e) = parse(&id, &path, &text, &desktops) {
                out.push(e);
            }
        }
    }
    out.sort_by_key(|e| e.name.to_lowercase());
    out
}

/// Files under `dir`. The id of `apps/kde/foo.desktop` is `kde-foo`.
fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    for e in read.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(root, &p, out);
        } else if p.extension().is_some_and(|x| x == "desktop") {
            let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('/', "-");
            out.push((rel.trim_end_matches(".desktop").to_string(), p));
        }
    }
}

/// Parses one file. Returns None for entries a launcher must not show.
pub fn parse(id: &str, path: &Path, text: &str, desktops: &[String]) -> Option<Entry> {
    let groups = groups(text);
    let main = groups.get("Desktop Entry")?;
    let get = |k: &str| main.get(k).map(String::as_str).unwrap_or("");
    let yes = |k: &str| get(k) == "true";
    if get("Type") != "Application" || yes("NoDisplay") || yes("Hidden") || get("Exec").is_empty() {
        return None;
    }
    let shows_in = |list: &str| list.split(';').any(|d| !d.is_empty() && desktops.contains(&d.to_lowercase()));
    if !get("OnlyShowIn").is_empty() && !shows_in(get("OnlyShowIn")) {
        return None;
    }
    if shows_in(get("NotShowIn")) {
        return None;
    }
    if !get("TryExec").is_empty() && spawn::which(get("TryExec")).is_none() {
        return None;
    }
    let actions = list(get("Actions"))
        .filter_map(|a| {
            let g = groups.get(&format!("Desktop Action {a}"))?;
            Some(DesktopAction { name: g.get("Name")?.clone(), exec: g.get("Exec")?.clone() })
        })
        .collect();
    Some(Entry {
        id: id.to_string(),
        path: path.to_path_buf(),
        name: get("Name").to_string(),
        generic: get("GenericName").to_string(),
        comment: get("Comment").to_string(),
        exec: get("Exec").to_string(),
        icon: get("Icon").to_string(),
        terminal: yes("Terminal"),
        dir: Some(get("Path").to_string()).filter(|p| !p.is_empty()),
        keywords: list(get("Keywords")).map(str::to_string).collect(),
        actions,
    })
}

pub fn list(v: &str) -> impl Iterator<Item = &str> {
    v.split(';').map(str::trim).filter(|s| !s.is_empty())
}

/// Groups of key=value lines. Localized keys like `Name[et]` are skipped.
pub fn groups(text: &str) -> HashMap<String, HashMap<String, String>> {
    let mut out: HashMap<String, HashMap<String, String>> = HashMap::new();
    let mut cur: Option<String> = None;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            cur = Some(name.to_string());
            continue;
        }
        let (Some(g), Some((k, v))) = (&cur, line.split_once('=')) else { continue };
        let k = k.trim();
        if k.contains('[') {
            continue;
        }
        out.entry(g.clone()).or_default().entry(k.to_string()).or_insert_with(|| unescape(v.trim()));
    }
    out
}

fn unescape(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut it = v.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('s') => out.push(' '),
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIREFOX: &str = "[Desktop Entry]
Name=Firefox
Name[et]=Tulerebane
GenericName=Web Browser
Exec=firefox %u
Icon=firefox
Type=Application
Keywords=web;browser;internet;
Actions=new-window;private;

[Desktop Action new-window]
Name=New Window
Exec=firefox --new-window %u

[Desktop Action private]
Name=New Private Window
Exec=firefox --private-window %u
";

    fn p(text: &str, desktops: &[&str]) -> Option<Entry> {
        let d: Vec<String> = desktops.iter().map(|s| s.to_lowercase()).collect();
        parse("firefox", Path::new("/x/firefox.desktop"), text, &d)
    }

    #[test]
    fn reads_names_keywords_and_actions() {
        let e = p(FIREFOX, &[]).unwrap();
        assert_eq!(e.name, "Firefox");
        assert_eq!(e.generic, "Web Browser");
        assert_eq!(e.keywords, ["web", "browser", "internet"]);
        assert_eq!(e.actions.len(), 2);
        assert_eq!(e.actions[1].name, "New Private Window");
    }

    #[test]
    fn hidden_and_foreign_entries_are_skipped() {
        assert!(p(&format!("{FIREFOX}\n[Desktop Entry]\n"), &[]).is_some());
        let hidden = FIREFOX.replace("Type=Application", "Type=Application\nNoDisplay=true");
        assert!(p(&hidden, &[]).is_none());
        let kde = FIREFOX.replace("Type=Application", "Type=Application\nOnlyShowIn=KDE;");
        assert!(p(&kde, &["Hyprland"]).is_none());
        assert!(p(&kde, &["KDE"]).is_some());
        let not_here = FIREFOX.replace("Type=Application", "Type=Application\nNotShowIn=Hyprland;GNOME;");
        assert!(p(&not_here, &["Hyprland"]).is_none());
        let link = FIREFOX.replace("Type=Application", "Type=Link");
        assert!(p(&link, &[]).is_none());
        let missing = FIREFOX.replace("Type=Application", "Type=Application\nTryExec=surely-not-installed-xyz");
        assert!(p(&missing, &[]).is_none());
    }

    #[test]
    fn values_are_unescaped() {
        assert_eq!(unescape(r"a\sb\\c\;d"), r"a b\c\;d");
    }
}
