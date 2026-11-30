//! Points GTK 3 and Qt apps at the portal. GTK 4 apps and browsers use it on their own.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::install::write;

const GTK3: &str = "GTK_USE_PORTAL";
const DIALOGS: &str = "standard_dialogs";
const PORTAL: &str = "xdgdesktopportal";

/// What the user still has to do by hand.
pub type Hints = Vec<String>;

/// qt5ct answers to both names, so a Qt 5 app follows the same variable.
fn uses_qtct() -> bool {
    matches!(std::env::var("QT_QPA_PLATFORMTHEME").as_deref(), Ok("qt5ct" | "qt6ct"))
}

fn qt_files(config: &Path) -> [PathBuf; 2] {
    ["qt6ct", "qt5ct"].map(|n| config.join(n).join(format!("{n}.conf")))
}

/// systemd gives this file's variables to the apps that it and D-Bus start.
fn env_file(config: &Path) -> PathBuf {
    config.join("environment.d/burrow-portal.conf")
}

pub fn install(config: &Path) -> Result<Hints, String> {
    let mut hints = Hints::new();
    write(&env_file(config), &format!("{GTK3}=1\n"))?;
    systemctl(&["set-environment", &format!("{GTK3}=1")]);
    if std::env::var(GTK3).as_deref() != Ok("1") {
        hints.push(if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
            format!("GTK 3 apps: add hl.env(\"{GTK3}\", 1) to hyprland.lua, or env = {GTK3},1 to hyprland.conf.")
        } else {
            "GTK 3 apps: log out and in again.".into()
        });
    }
    if uses_qtct() {
        for f in qt_files(config) {
            let old = std::fs::read_to_string(&f).unwrap_or_default();
            write(&f, &set_key(&old, "Appearance", DIALOGS, PORTAL))?;
        }
    } else {
        hints.push(format!("Qt apps: use qt6ct, or set QT_QPA_PLATFORMTHEME={PORTAL}."));
    }
    Ok(hints)
}

pub fn remove(config: &Path) -> Result<Hints, String> {
    let _ = std::fs::remove_file(env_file(config));
    systemctl(&["unset-environment", GTK3]);
    for f in qt_files(config) {
        let Ok(old) = std::fs::read_to_string(&f) else { continue };
        if key(&old, "Appearance", DIALOGS) == Some(PORTAL) {
            write(&f, &set_key(&old, "Appearance", DIALOGS, "default"))?;
        }
    }
    let set = std::env::var_os(GTK3).is_some();
    Ok(if set { vec![format!("GTK 3 apps: remove {GTK3} from your desktop's config.")] } else { Vec::new() })
}

fn systemctl(args: &[&str]) {
    let _ = Command::new("systemctl").arg("--user").args(args).stderr(Stdio::null()).status();
}

/// The line numbers of a section's body.
fn section(lines: &[String], name: &str) -> Option<std::ops::Range<usize>> {
    let start = lines.iter().position(|l| l.trim() == format!("[{name}]"))? + 1;
    let end = lines[start..].iter().position(|l| l.trim_start().starts_with('[')).map_or(lines.len(), |n| start + n);
    Some(start..end)
}

fn is_key(line: &str, name: &str) -> bool {
    line.split_once('=').is_some_and(|(k, _)| k.trim() == name)
}

fn key<'a>(ini: &'a str, sec: &str, name: &str) -> Option<&'a str> {
    let lines: Vec<String> = ini.lines().map(String::from).collect();
    let range = section(&lines, sec)?;
    ini.lines().skip(range.start).take(range.len()).find(|l| is_key(l, name))?.split_once('=').map(|(_, v)| v.trim())
}

/// Sets one key of an ini file. All other lines stay as they are.
fn set_key(ini: &str, sec: &str, name: &str, value: &str) -> String {
    let mut lines: Vec<String> = ini.lines().map(String::from).collect();
    let line = format!("{name}={value}");
    match section(&lines, sec) {
        Some(r) => match lines[r.clone()].iter().position(|l| is_key(l, name)) {
            Some(i) => lines[r.start + i] = line,
            None => lines.insert(r.start, line),
        },
        None => {
            if !lines.is_empty() {
                lines.push(String::new());
            }
            lines.extend([format!("[{sec}]"), line]);
        }
    }
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sets_one_key_and_keeps_the_rest() {
        let set = |s: &str| set_key(s, "Appearance", DIALOGS, PORTAL);
        assert_eq!(set(""), "[Appearance]\nstandard_dialogs=xdgdesktopportal\n");
        let old = "[Appearance]\nstyle=kvantum\nstandard_dialogs=default\n\n[Fonts]\nfixed=\"x\"\n";
        assert_eq!(set(old), old.replace("=default", "=xdgdesktopportal"));
        assert_eq!(key(&set(old), "Appearance", DIALOGS), Some(PORTAL));
        assert_eq!(set("[SettingsWindow]\ngeometry=@ByteArray(\\x1)\n"), "[SettingsWindow]\ngeometry=@ByteArray(\\x1)\n\n[Appearance]\nstandard_dialogs=xdgdesktopportal\n");
        // The same key in another section is not ours.
        assert_eq!(key("[Other]\nstandard_dialogs=xdgdesktopportal\n", "Appearance", DIALOGS), None);
    }
}
