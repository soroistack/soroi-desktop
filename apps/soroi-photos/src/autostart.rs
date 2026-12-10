//! Keeps the backup running. Linux with systemd: a user service that starts with the graphical session and
//! starts again 10 s after a crash. Hyprland, Sway and other compositors without a session manager do not
//! read ~/.config/autostart, so the XDG entry is only the fallback without systemd. macOS: Homebrew's
//! `brew services start soroi-photos` runs the menu bar item instead.

#[cfg(target_os = "linux")]
mod linux {
    use std::path::PathBuf;
    use std::process::Command;

    pub const UNIT: &str = "soroi-photos.service";
    const TARGET: &str = "graphical-session.target";

    fn config(rest: &[&str]) -> Option<PathBuf> {
        let mut p = dirs::config_dir()?;
        p.extend(rest);
        Some(p)
    }

    pub fn unit_path() -> Option<PathBuf> {
        config(&["systemd", "user", UNIT])
    }

    fn wants_path() -> Option<PathBuf> {
        config(&["systemd", "user", &format!("{TARGET}.wants"), UNIT])
    }

    pub fn desktop_path() -> Option<PathBuf> {
        config(&["autostart", "soroi-photos-tray.desktop"])
    }

    /// True when a systemd user manager runs for this login.
    pub fn has_systemd() -> bool {
        dirs::runtime_dir().is_some_and(|d| d.join("systemd").join("private").exists())
    }

    /// The service file. `--tray` exits with 2 when another tray runs, so systemd does not start it again then.
    pub fn unit_text(exe: &str) -> String {
        format!(
            "[Unit]\n\
             Description=Photos backup to Soroi Photos\n\
             PartOf={TARGET}\n\
             After={TARGET}\n\
             \n\
             [Service]\n\
             ExecStart=\"{exe}\" --tray\n\
             Restart=on-failure\n\
             RestartSec=10\n\
             RestartPreventExitStatus=2\n\
             \n\
             [Install]\n\
             WantedBy={TARGET}\n"
        )
    }

    pub fn systemctl(args: &[&str]) -> Result<(), String> {
        let out = Command::new("systemctl").arg("--user").args(args).output().map_err(|e| format!("systemctl: {e}"))?;
        if out.status.success() {
            return Ok(());
        }
        Err(format!("systemctl --user {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()))
    }

    fn remove(p: Option<PathBuf>) -> Result<(), String> {
        match p.map(std::fs::remove_file) {
            Some(Err(e)) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }

    pub fn is_on() -> bool {
        wants_path().is_some_and(|p| p.exists()) || desktop_path().is_some_and(|p| p.exists())
    }

    /// True when systemd runs the tray, so a start goes through it and a crash restarts it.
    pub fn supervised() -> bool {
        has_systemd() && wants_path().is_some_and(|p| p.exists())
    }

    pub fn set(on: bool) -> Result<(), String> {
        if !on {
            if unit_path().is_some_and(|p| p.exists()) {
                // Leaves a running tray alone. "Quit" in its menu stops it.
                systemctl(&["disable", UNIT])?;
                remove(unit_path())?;
                systemctl(&["daemon-reload"])?;
            }
            return remove(desktop_path());
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe = exe.display().to_string();
        if has_systemd() {
            let p = unit_path().ok_or("No config folder.")?;
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(&p, unit_text(&exe)).map_err(|e| e.to_string())?;
            systemctl(&["daemon-reload"])?;
            systemctl(&["enable", UNIT])?;
            return remove(desktop_path());
        }
        let p = desktop_path().ok_or("No config folder.")?;
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let body = format!(
            "[Desktop Entry]\nType=Application\nName=Photos backup\nComment=Backs up photo folders to Soroi Photos from the tray\nExec={exe} --tray\nIcon=soroi-photos\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
        );
        std::fs::write(&p, body).map_err(|e| e.to_string())
    }

    /// Version 0.1.0 wrote only the XDG entry, which Hyprland never starts. Moves it to the systemd service.
    pub fn migrate() {
        if has_systemd()
            && desktop_path().is_some_and(|p| p.exists())
            && let Err(e) = set(true)
        {
            eprintln!("soroi-photos: cannot move the login start to systemd: {e}");
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux::{is_on, migrate, set, supervised};

#[cfg(target_os = "linux")]
/// Starts the tray through systemd. Returns false when systemd does not run it.
pub fn start_service() -> bool {
    supervised() && linux::systemctl(&["start", linux::UNIT]).is_ok()
}

#[cfg(not(target_os = "linux"))]
pub fn is_on() -> bool {
    false
}

#[cfg(not(target_os = "linux"))]
pub fn set(_on: bool) -> Result<(), String> {
    Ok(())
}

#[cfg(not(target_os = "linux"))]
pub fn migrate() {}

#[cfg(not(target_os = "linux"))]
pub fn start_service() -> bool {
    false
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::linux::unit_text;

    #[test]
    fn unit_starts_with_the_session_and_restarts_after_a_crash() {
        let u = unit_text("/usr/bin/soroi-photos");
        assert!(u.contains("ExecStart=\"/usr/bin/soroi-photos\" --tray\n"));
        assert!(u.contains("Restart=on-failure\n"));
        assert!(u.contains("RestartPreventExitStatus=2\n"));
        assert!(u.contains("WantedBy=graphical-session.target\n"));
        assert!(u.contains("PartOf=graphical-session.target\n"));
    }
}
