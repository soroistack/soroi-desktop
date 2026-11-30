//! Makes Burrow the file chooser of this user's apps, and undoes it. Only files in the home folder change.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Command;

use zbus::blocking::Connection;
use zbus::blocking::fdo::DBusProxy;

use super::{BUS_NAME, SERVE, toolkits};

const INTERFACE: &str = "org.freedesktop.impl.portal.FileChooser";

struct Files {
    portal: PathBuf,
    service: PathBuf,
    config: PathBuf,
    config_dir: PathBuf,
}

/// The first desktop named in XDG_CURRENT_DESKTOP picks the config file that xdg-desktop-portal reads first.
fn desktop() -> Option<String> {
    let s = std::env::var("XDG_CURRENT_DESKTOP").ok()?;
    s.split(':').next().map(str::to_lowercase).filter(|s| !s.is_empty())
}

fn files() -> Result<Files, String> {
    let data = dirs::data_dir().ok_or("no data folder")?;
    let config_dir = dirs::config_dir().ok_or("no config folder")?;
    let config = config_dir.join("xdg-desktop-portal");
    let name = desktop().map_or("portals.conf".to_string(), |d| format!("{d}-portals.conf"));
    Ok(Files {
        portal: data.join("xdg-desktop-portal/portals/burrow.portal"),
        service: data.join(format!("dbus-1/services/{BUS_NAME}.service")),
        config: config.join(name),
        config_dir,
    })
}

pub fn install() -> Result<(), String> {
    let f = files()?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    write(&f.portal, &format!("[portal]\nDBusName={BUS_NAME}\nInterfaces={INTERFACE};\n"))?;
    write(&f.service, &format!("[D-BUS Service]\nName={BUS_NAME}\nExec={} {SERVE}\n", exe.display()))?;
    // This user's file hides the system's, so a new one starts as its copy.
    let old = match std::fs::read_to_string(&f.config) {
        Ok(s) => s,
        Err(e) if e.kind() == ErrorKind::NotFound => system_config(&f.config),
        Err(e) => return Err(format!("{}: {e}", f.config.display())),
    };
    write(&f.config, &with_burrow(&old))?;
    let hints = toolkits::install(&f.config_dir)?;
    restart()?;
    println!("Burrow is now the file chooser.\n  {}\n  {}\n  {}\nUndo: burrow --remove-portal", f.portal.display(), f.service.display(), f.config.display());
    print_hints(&hints);
    Ok(())
}

pub fn remove() -> Result<(), String> {
    let f = files()?;
    for p in [&f.portal, &f.service] {
        match std::fs::remove_file(p) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(format!("{}: {e}", p.display())),
            _ => {}
        }
    }
    if let Ok(old) = std::fs::read_to_string(&f.config) {
        let new = without_burrow(&old);
        // What is left is the copy of the system file, so the system file can serve again.
        if new.trim() == system_config(&f.config).trim() {
            std::fs::remove_file(&f.config).map_err(|e| e.to_string())?;
        } else {
            write(&f.config, &new)?;
        }
    }
    let hints = toolkits::remove(&f.config_dir)?;
    restart()?;
    println!("Burrow is no longer the file chooser.");
    print_hints(&hints);
    Ok(())
}

fn print_hints(hints: &[String]) {
    for h in hints {
        println!("{h}");
    }
}

pub fn write(p: &Path, s: &str) -> Result<(), String> {
    let run = || -> std::io::Result<()> {
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        std::fs::write(p, s)
    };
    run().map_err(|e| format!("{}: {e}", p.display()))
}

/// The portal config that applies without this user's file.
fn system_config(user: &Path) -> String {
    let name = user.file_name().unwrap_or_default();
    ["/etc/xdg", "/etc", "/usr/local/share", "/usr/share"]
        .iter()
        .flat_map(|d| [Path::new(d).join("xdg-desktop-portal").join(name), Path::new(d).join("xdg-desktop-portal/portals.conf")])
        .find_map(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_else(|| "[preferred]\ndefault=*\n".into())
}

fn is_ours(line: &str) -> bool {
    line.split_once('=').is_some_and(|(k, _)| k.trim() == INTERFACE)
}

/// Sets the chooser line in `[preferred]`. GTK stays second, for when Burrow is gone.
fn with_burrow(old: &str) -> String {
    let mut out: Vec<String> = old.lines().filter(|l| !is_ours(l)).map(String::from).collect();
    let line = format!("{INTERFACE}=burrow;gtk");
    match out.iter().position(|l| l.trim() == "[preferred]") {
        Some(i) => {
            let end = out[i + 1..].iter().position(|l| l.trim().starts_with('[') || l.trim().is_empty()).map_or(out.len(), |n| i + 1 + n);
            out.insert(end, line);
        }
        None => out.extend(["[preferred]".into(), line]),
    }
    out.join("\n") + "\n"
}

fn without_burrow(old: &str) -> String {
    old.lines().filter(|l| !is_ours(l)).collect::<Vec<_>>().join("\n") + "\n"
}

/// Makes D-Bus read the new service, stops an old one and restarts the portal, which reads its config at start.
fn restart() -> Result<(), String> {
    let bus = || -> zbus::Result<()> {
        let conn = Connection::session()?;
        let dbus = DBusProxy::new(&conn)?;
        dbus.reload_config()?;
        if let Ok(pid) = dbus.get_connection_unix_process_id(BUS_NAME.try_into()?) {
            // SAFETY: the pid owns Burrow's own bus name.
            unsafe { libc::kill(pid as i32, libc::SIGTERM) };
        }
        Ok(())
    };
    bus().map_err(|e| format!("cannot reach the session bus: {e}"))?;
    let ok = Command::new("systemctl").args(["--user", "try-restart", "xdg-desktop-portal.service"]).status().is_ok_and(|s| s.success());
    if !ok {
        println!("Log out and in again to finish.");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_keeps_the_other_portals() {
        let old = "[preferred]\ndefault=hyprland;gtk";
        let new = with_burrow(old);
        assert_eq!(new, "[preferred]\ndefault=hyprland;gtk\norg.freedesktop.impl.portal.FileChooser=burrow;gtk\n");
        assert_eq!(with_burrow(&new), new);
        assert_eq!(without_burrow(&new).trim(), old);
        assert_eq!(with_burrow("[preferred]\ndefault=gtk\norg.freedesktop.impl.portal.FileChooser = kde\n\n[x]\na=b\n"), "[preferred]\ndefault=gtk\norg.freedesktop.impl.portal.FileChooser=burrow;gtk\n\n[x]\na=b\n");
        assert_eq!(with_burrow(""), "[preferred]\norg.freedesktop.impl.portal.FileChooser=burrow;gtk\n");
    }
}
