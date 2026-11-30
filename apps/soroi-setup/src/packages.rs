//! Installs the apps: AUR packages through paru or yay, or a build from a source checkout.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::catalog::App;

/// True when the app's binary is on PATH or in ~/.local/bin, where scripts/install.sh puts it.
pub fn installed(bin: &str) -> bool {
    let mut dirs: Vec<PathBuf> =
        std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    if let Some(home) = dirs::home_dir() {
        dirs.push(home.join(".local/bin"));
    }
    dirs.iter().any(|d| d.join(bin).is_file())
}

/// The first AUR helper on PATH.
pub fn helper() -> Option<&'static str> {
    ["paru", "yay"].into_iter().find(|h| installed(h))
}

/// The names in `pkgs` that the AUR has. Err when the AUR cannot be reached.
pub fn on_aur(pkgs: &[String]) -> Result<Vec<String>, String> {
    if pkgs.is_empty() {
        return Ok(Vec::new());
    }
    let query: Vec<String> = pkgs.iter().map(|p| format!("arg[]={p}")).collect();
    let url = format!("https://aur.archlinux.org/rpc/v5/info?{}", query.join("&"));
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .user_agent(concat!("soroi-setup/", env!("CARGO_PKG_VERSION")))
        .build()
        .new_agent();
    let body =
        agent.get(&url).call().map_err(|e| e.to_string())?.body_mut().read_to_string().map_err(|e| e.to_string())?;
    let json: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    Ok(json["results"]
        .as_array()
        .map(|r| r.iter().filter_map(|p| p["Name"].as_str().map(String::from)).collect())
        .unwrap_or_default())
}

/// Runs the AUR helper in this terminal, so it can ask for the sudo password and show its own prompts.
pub fn install_aur(helper: &str, pkgs: &[String], yes: bool, reinstall: bool) -> Result<(), String> {
    let mut cmd = Command::new(helper);
    cmd.arg("-S");
    if !reinstall {
        cmd.arg("--needed");
    }
    if yes {
        cmd.arg("--noconfirm");
    }
    cmd.args(pkgs);
    let status = cmd.status().map_err(|e| format!("cannot run {helper}: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("{helper} failed ({status})")) }
}

/// A Soroi Desktop checkout has scripts/install.sh and the app folders.
pub fn check_source(dir: &Path) -> Result<PathBuf, String> {
    let dir = std::fs::canonicalize(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    if dir.join("scripts/install.sh").is_file() && dir.join("apps").is_dir() {
        Ok(dir)
    } else {
        Err(format!("{} is not a soroi-desktop checkout: it has no scripts/install.sh", dir.display()))
    }
}

/// Builds and installs each app with the checkout's scripts/install.sh.
pub fn install_source(dir: &Path, apps: &[&App]) -> Result<(), String> {
    for app in apps {
        let status = Command::new("bash")
            .arg(dir.join("scripts/install.sh"))
            .arg(app.name)
            .current_dir(dir)
            .status()
            .map_err(|e| format!("cannot run scripts/install.sh: {e}"))?;
        if !status.success() {
            return Err(format!("scripts/install.sh {} failed ({status})", app.name));
        }
    }
    Ok(())
}
