//! `upkeep --apps`: the apps that a package installed, for Beacon's "update <app>" shortcut.
//! Prints `package<TAB>app name<TAB>subtitle<TAB>icon` per line. Reads the pacman or dpkg database, about 20 ms.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

const APPS: &str = "usr/share/applications/";

pub struct App {
    pub package: String,
    pub name: String,
    pub icon: String,
}

pub fn print() {
    for a in list() {
        println!("{}\t{}\t{}, with Upkeep\t{}", a.package, a.name, a.package, a.icon);
    }
}

pub fn list() -> Vec<App> {
    let mut out: Vec<App> = owners()
        .into_iter()
        .filter_map(|(file, package)| {
            let (name, icon) = desktop(&std::fs::read_to_string(&file).ok()?)?;
            Some(App { package, name, icon })
        })
        .collect();
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then_with(|| a.package.cmp(&b.package)));
    out.dedup_by(|a, b| a.name == b.name && a.package == b.package);
    out
}

/// Desktop files of all installed packages, with the package that owns each one.
fn owners() -> HashMap<PathBuf, String> {
    let mut out = HashMap::new();
    for dir in read_dir(Path::new("/var/lib/pacman/local")) {
        let Ok(files) = std::fs::read_to_string(dir.join("files")) else {
            continue;
        };
        let desktop: Vec<&str> = files.lines().filter(|l| is_desktop_file(l)).collect();
        if desktop.is_empty() {
            continue;
        }
        let Some(name) = std::fs::read_to_string(dir.join("desc")).ok().and_then(|d| pacman_name(&d)) else {
            continue;
        };
        out.extend(desktop.into_iter().map(|l| (Path::new("/").join(l), name.clone())));
    }
    for list in read_dir(Path::new("/var/lib/dpkg/info")) {
        if list.extension().is_none_or(|e| e != "list") {
            continue;
        }
        let Some(stem) = list.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let name = stem.split(':').next().unwrap_or(stem).to_string();
        let Ok(files) = std::fs::read_to_string(&list) else {
            continue;
        };
        out.extend(files.lines().filter(|l| is_desktop_file(l)).map(|l| (PathBuf::from(l), name.clone())));
    }
    out
}

fn read_dir(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default()
}

fn is_desktop_file(line: &str) -> bool {
    line.trim_start_matches('/').strip_prefix(APPS).is_some_and(|f| f.ends_with(".desktop") && !f.contains('/'))
}

/// The `%NAME%` field of a pacman `desc` file.
fn pacman_name(desc: &str) -> Option<String> {
    let mut lines = desc.lines();
    lines.by_ref().find(|l| *l == "%NAME%")?;
    lines.next().map(str::trim).filter(|n| !n.is_empty()).map(String::from)
}

/// Name and Icon of a visible application in a desktop file.
fn desktop(text: &str) -> Option<(String, String)> {
    let mut main = false;
    let mut v: HashMap<&str, &str> = HashMap::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            main = line == "[Desktop Entry]";
            continue;
        }
        if let (true, Some((k, val))) = (main, line.split_once('=')) {
            v.entry(k.trim()).or_insert(val.trim());
        }
    }
    let get = |k: &str| v.get(k).copied().unwrap_or("");
    let hidden = get("NoDisplay") == "true" || get("Hidden") == "true";
    if get("Type") != "Application" || hidden || get("Name").is_empty() {
        return None;
    }
    Some((get("Name").replace('\t', " "), get("Icon").replace('\t', " ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pacman_names_are_read() {
        assert_eq!(
            pacman_name("%NAME%\nsoroi-mailroom-bin\n\n%VERSION%\n0.2.1-1\n").as_deref(),
            Some("soroi-mailroom-bin")
        );
        assert_eq!(pacman_name("%VERSION%\n1\n"), None);
    }

    #[test]
    fn desktop_files_are_told_apart() {
        assert!(is_desktop_file("usr/share/applications/mailroom.desktop"));
        assert!(is_desktop_file("/usr/share/applications/firefox.desktop"));
        assert!(!is_desktop_file("usr/share/applications/"));
        assert!(!is_desktop_file("usr/share/applications/kde4/x.desktop"));
        assert!(!is_desktop_file("usr/share/doc/x.desktop"));
    }

    #[test]
    fn hidden_apps_are_skipped() {
        let app = "[Desktop Entry]\nType=Application\nName=Mailroom\nName[et]=Postituba\nIcon=mailroom\n[Desktop Action x]\nName=Other\n";
        assert_eq!(desktop(app), Some(("Mailroom".into(), "mailroom".into())));
        assert_eq!(desktop("[Desktop Entry]\nType=Application\nName=X\nNoDisplay=true\n"), None);
        assert_eq!(desktop("[Desktop Entry]\nType=Link\nName=X\n"), None);
    }
}
