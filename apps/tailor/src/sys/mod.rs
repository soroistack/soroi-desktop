pub mod apps;
pub mod claude;
pub mod cursor;
pub mod exec;
pub mod fonts;
pub mod gtk;
pub mod hypr;
pub mod icons;
pub mod ini;
pub mod light;
pub mod macos;
pub mod network;
pub mod qt;
pub mod shortcuts;
pub mod xkb;

use std::path::{Path, PathBuf};
use std::process::Command;

/// Where Tailor reads and writes. TAILOR_CONFIG_DIR moves every write to a test folder.
#[derive(Clone, Debug)]
pub struct Paths {
    pub config: PathBuf,
    pub home: PathBuf,
    /// False in tests: no gsettings, hyprctl or other commands that change the live session.
    pub live: bool,
}

impl Paths {
    pub fn system() -> Paths {
        let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
        match std::env::var_os("TAILOR_CONFIG_DIR") {
            Some(d) => Paths { config: PathBuf::from(d), home, live: false },
            None => Paths { config: dirs::config_dir().unwrap_or_else(|| home.join(".config")), home, live: true },
        }
    }

    pub fn conf(&self, rel: &str) -> PathBuf {
        self.config.join(rel)
    }
}

/// Runs a program with fixed arguments, never through a shell. Returns trimmed stdout.
pub fn run(program: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(program).args(args).output().map_err(|e| format!("cannot run {program}: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() { format!("{program} failed") } else { err });
    }
    Ok(stdout)
}

pub fn has(program: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()))
        .unwrap_or(false)
}

/// Data folders in lookup order: the user's first, then XDG_DATA_DIRS.
pub fn data_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    v.extend(dirs::data_dir());
    let data = std::env::var("XDG_DATA_DIRS").ok().filter(|v| !v.is_empty()).unwrap_or("/usr/local/share:/usr/share".into());
    v.extend(data.split(':').filter(|d| !d.is_empty()).map(PathBuf::from));
    v.dedup();
    v
}

pub fn subdirs(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<(String, PathBuf)> = rd
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    v.sort();
    v
}

/// Case-insensitive sort that keeps the first of each name, so user folders win over system ones.
pub fn sort_unique<T>(v: &mut Vec<T>, name: impl Fn(&T) -> &str) {
    v.sort_by_key(|x| name(x).to_lowercase());
    v.dedup_by(|a, b| name(a) == name(b));
}
