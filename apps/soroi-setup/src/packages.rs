//! Installs the apps: AUR packages through paru or yay, .deb packages from the GitHub release
//! through apt, or a build from a source checkout.

use std::collections::HashMap;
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

const SITE: &str = "https://desktop.soroi.dev";
const RELEASES: &str = "https://github.com/soroistack/soroi-desktop/releases/download";

/// Debian, Ubuntu and their relatives.
pub fn apt() -> bool {
    installed("apt-get") && installed("dpkg")
}

/// The released version of each app. The website keeps the list, and install.sh reads it too.
pub fn released() -> Result<HashMap<String, String>, String> {
    let body = agent(10)
        .get(&format!("{SITE}/versions.json"))
        .call()
        .map_err(|e| e.to_string())?
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    let json: HashMap<String, String> = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    Ok(json)
}

/// The .deb of one release. Releases have one for x86_64 only.
pub struct Deb {
    pub file: String,
    pub url: String,
}

impl Deb {
    pub fn new(app: &App, version: &str) -> Deb {
        let file = format!("{}_{version}-1_amd64.deb", app.deb_package());
        let url = format!("{RELEASES}/{}-v{version}/{file}", app.name);
        Deb { file, url }
    }
}

/// False when the release has no .deb: apps released before Debian packages came have none.
pub fn deb_exists(deb: &Deb) -> Result<bool, String> {
    match agent(10).head(&deb.url).call() {
        Ok(_) => Ok(true),
        Err(ureq::Error::StatusCode(404)) => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

fn download(url: &str, to: &Path) -> Result<(), String> {
    let mut res = agent(300).get(url).call().map_err(|e| format!("{url}: {e}"))?;
    let mut file = std::fs::File::create(to).map_err(|e| format!("{}: {e}", to.display()))?;
    std::io::copy(&mut res.body_mut().as_reader(), &mut file).map_err(|e| format!("{url}: {e}"))?;
    Ok(())
}

fn sha256(path: &Path) -> Result<String, String> {
    let out = Command::new("sha256sum").arg(path).output().map_err(|e| format!("cannot run sha256sum: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    text.split_whitespace().next().map(String::from).ok_or_else(|| format!("sha256sum failed on {}", path.display()))
}

/// Downloads each .deb, checks it against the release checksum, and installs them all with one
/// apt-get run. apt-get also installs their dependencies. It asks for the sudo password here.
pub fn install_debs(debs: &[Deb], yes: bool, reinstall: bool) -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("soroi-setup-{}", std::process::id()));
    // create_dir fails when the folder is there, so no other user can plant files in it first.
    std::fs::create_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let result = (|| {
        let mut paths = Vec::new();
        for deb in debs {
            println!("  Downloading {}", deb.file);
            let path = dir.join(&deb.file);
            download(&deb.url, &path)?;
            let sum = dir.join(format!("{}.sha256", deb.file));
            download(&format!("{}.sha256", deb.url), &sum)?;
            let wanted = std::fs::read_to_string(&sum).unwrap_or_default();
            let wanted = wanted.split_whitespace().next().unwrap_or_default();
            if wanted.is_empty() || wanted != sha256(&path)? {
                return Err(format!("the checksum of {} is wrong. Nothing was installed.", deb.file));
            }
            paths.push(path);
        }
        let root = unsafe { libc::geteuid() } == 0;
        let mut cmd = Command::new(if root { "apt-get" } else { "sudo" });
        if !root {
            cmd.arg("apt-get");
        }
        cmd.arg("install");
        if yes {
            cmd.arg("-y");
        }
        if reinstall {
            cmd.arg("--reinstall");
        }
        cmd.args(&paths);
        let status = cmd.status().map_err(|e| format!("cannot run apt-get: {e}"))?;
        if status.success() { Ok(()) } else { Err(format!("apt-get failed ({status})")) }
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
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
