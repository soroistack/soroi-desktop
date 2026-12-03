//! Installs the apps: AUR packages through paru or yay, .deb packages from the GitHub release
//! through apt, or a build from a source checkout.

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

/// The full path of a program on PATH, in ~/.local/bin or in Homebrew's bin folder.
pub fn which(bin: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> =
        std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    if let Some(home) = dirs::home_dir() {
        dirs.push(home.join(".local/bin"));
    }
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    dirs.into_iter().map(|d| d.join(bin)).find(|p| p.is_file())
}

/// The Homebrew tap that holds the Soroi Desktop formulae.
pub const TAP: &str = "soroistack/soroi-desktop";
const TAP_URL: &str = "https://github.com/soroistack/soroi-desktop";

pub fn brew_formula(app: &App) -> String {
    format!("{TAP}/{}", app.name)
}

/// Taps the Soroi repository once, then installs the formulae. brew needs no sudo.
pub fn install_brew(formulae: &[String], reinstall: bool) -> Result<(), String> {
    let brew = which("brew").ok_or("installing on macOS needs Homebrew, from https://brew.sh")?;
    let tapped = Command::new(&brew)
        .arg("tap")
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).lines().any(|l| l.trim() == TAP));
    if !tapped {
        let status = Command::new(&brew).args(["tap", TAP, TAP_URL]).status().map_err(|e| format!("brew tap: {e}"))?;
        if !status.success() {
            return Err(format!("brew tap {TAP} failed ({status})"));
        }
    }
    let status = Command::new(&brew)
        .arg(if reinstall { "reinstall" } else { "install" })
        .args(formulae)
        .status()
        .map_err(|e| format!("cannot run brew: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("brew install failed ({status})")) }
}

/// The first AUR helper on PATH.
pub fn helper() -> Option<&'static str> {
    ["paru", "yay"].into_iter().find(|h| installed(h))
}

fn agent(timeout: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout)))
        .user_agent(concat!("soroi-setup/", env!("CARGO_PKG_VERSION")))
        .build()
        .new_agent()
}

/// The names in `pkgs` that the AUR has. Err when the AUR cannot be reached.
pub fn on_aur(pkgs: &[String]) -> Result<Vec<String>, String> {
    if pkgs.is_empty() {
        return Ok(Vec::new());
    }
    let query: Vec<String> = pkgs.iter().map(|p| format!("arg[]={p}")).collect();
    let url = format!("https://aur.archlinux.org/rpc/v5/info?{}", query.join("&"));
    let agent = agent(10);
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

/// The Soroi apt repository. Its key and source file sit next to the indexes.
const APT_REPO: &str = "https://apt.soroi.dev";
const KEYRING: &str = "/usr/share/keyrings/soroi-archive-keyring.gpg";
const SOURCES: &str = "/etc/apt/sources.list.d/soroi.sources";

/// Debian, Ubuntu and their relatives.
pub fn apt() -> bool {
    installed("apt-get") && installed("dpkg")
}

fn download(url: &str, to: &Path) -> Result<(), String> {
    let mut res = agent(60).get(url).call().map_err(|e| format!("{url}: {e}"))?;
    let mut file = std::fs::File::create(to).map_err(|e| format!("{}: {e}", to.display()))?;
    std::io::copy(&mut res.body_mut().as_reader(), &mut file).map_err(|e| format!("{url}: {e}"))?;
    Ok(())
}

/// Runs a command as root: directly for root, else through sudo, which asks for the password here.
fn as_root(args: &[&str]) -> Result<(), String> {
    let root = unsafe { libc::geteuid() } == 0;
    let mut cmd = Command::new(if root { args[0] } else { "sudo" });
    cmd.args(if root { &args[1..] } else { args });
    let status = cmd.status().map_err(|e| format!("cannot run {}: {e}", args[0]))?;
    if status.success() { Ok(()) } else { Err(format!("{} failed ({status})", args.join(" "))) }
}

/// Adds the Soroi apt repository once: its key and a source file. apt then checks every package
/// against the key, and `apt upgrade` updates the apps with the rest of the system.
fn add_repo() -> Result<(), String> {
    if Path::new(KEYRING).is_file() && Path::new(SOURCES).is_file() {
        return Ok(());
    }
    println!("  Adding the Soroi apt repository");
    let dir = std::env::temp_dir().join(format!("soroi-setup-{}", std::process::id()));
    // create_dir fails when the folder is there, so no other user can plant files in it first.
    std::fs::create_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let result = (|| {
        let key = dir.join("soroi.gpg");
        let sources = dir.join("soroi.sources");
        download(&format!("{APT_REPO}/soroi.gpg"), &key)?;
        download(&format!("{APT_REPO}/soroi.sources"), &sources)?;
        as_root(&["install", "-Dm644", &key.to_string_lossy(), KEYRING])?;
        as_root(&["install", "-Dm644", &sources.to_string_lossy(), SOURCES])
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// Installs the packages from the Soroi apt repository, with their dependencies.
pub fn install_apt(pkgs: &[String], yes: bool, reinstall: bool) -> Result<(), String> {
    add_repo()?;
    as_root(&["apt-get", "update"])?;
    let mut args = vec!["apt-get", "install"];
    if yes {
        args.push("-y");
    }
    if reinstall {
        args.push("--reinstall");
    }
    args.extend(pkgs.iter().map(String::as_str));
    as_root(&args)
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
