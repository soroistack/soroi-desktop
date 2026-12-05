//! "Catch with the window closed": a login service that runs `mailroom --serve`.
//! Linux: a systemd user unit. macOS: a LaunchAgent.

/// The running binary. After an update the old path ends in " (deleted)".
fn exe() -> Result<String, String> {
    let p = std::env::current_exe().map_err(|e| e.to_string())?;
    let s = p.to_string_lossy();
    Ok(s.strip_suffix(" (deleted)").unwrap_or(&s).to_string())
}

#[cfg(target_os = "macos")]
const LABEL: &str = "dev.soroi.mailroom";

#[cfg(target_os = "macos")]
pub fn installed() -> bool {
    soroi_desktop_mac::has_launch_agent(LABEL)
}

#[cfg(target_os = "macos")]
pub fn set(on: bool) -> Result<(), String> {
    if on {
        soroi_desktop_mac::install_launch_agent(LABEL, &[&exe()?, "--serve"])
    } else {
        soroi_desktop_mac::remove_launch_agent(LABEL)
    }
}

#[cfg(not(target_os = "macos"))]
fn unit() -> Option<std::path::PathBuf> {
    Some(dirs::config_dir()?.join("systemd").join("user").join("mailroom.service"))
}

#[cfg(not(target_os = "macos"))]
pub fn installed() -> bool {
    unit().is_some_and(|p| p.is_file())
}

#[cfg(not(target_os = "macos"))]
fn systemctl(args: &[&str]) -> Result<(), String> {
    let out = std::process::Command::new("systemctl")
        .arg("--user")
        .args(args)
        .output()
        .map_err(|e| format!("systemctl: {e}"))?;
    if out.status.success() { Ok(()) } else { Err(String::from_utf8_lossy(&out.stderr).trim().to_string()) }
}

#[cfg(not(target_os = "macos"))]
pub fn set(on: bool) -> Result<(), String> {
    let path = unit().ok_or("No config folder.")?;
    if !on {
        let _ = systemctl(&["disable", "--now", "mailroom.service"]);
        if let Err(e) = std::fs::remove_file(&path)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Err(e.to_string());
        }
        return systemctl(&["daemon-reload"]);
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let body = format!(
        "[Unit]\nDescription=Mailroom, catches mail that local apps send\n\n[Service]\nExecStart=\"{}\" --serve\nRestart=on-failure\nRestartSec=5\n\n[Install]\nWantedBy=default.target\n",
        exe()?
    );
    std::fs::write(&path, body).map_err(|e| e.to_string())?;
    systemctl(&["daemon-reload"])?;
    systemctl(&["enable", "--now", "mailroom.service"])
}
