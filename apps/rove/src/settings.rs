use std::fs::{File, OpenOptions};
use std::io::{Read, Result, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

/// Where this run keeps its files. The demo has its own data and socket, and shares only the block lists.
#[derive(Clone)]
pub struct Dirs {
    /// The profile of Chromium: cookies, logins, extensions, history.
    pub data: PathBuf,
    pub extension: PathBuf,
    pub lists: PathBuf,
    /// The AI apps that the person connected.
    pub apps: PathBuf,
    /// The links that AI apps made, with their cookies.
    pub links: PathBuf,
}

impl Dirs {
    pub fn new(demo: bool) -> Dirs {
        let home = PathBuf::from(".");
        let (data, config) = if demo {
            let dir = std::env::temp_dir().join(format!("rove-demo-{}", std::process::id()));
            (dir.clone(), dir)
        } else {
            (
                dirs::data_dir().unwrap_or(home.clone()).join("rove"),
                dirs::config_dir().unwrap_or(home.clone()).join("rove"),
            )
        };
        let lists = dirs::cache_dir().unwrap_or(home).join("rove");
        let extension = data.join("extension");
        for dir in [&extension, &config, &lists] {
            if let Err(e) = std::fs::create_dir_all(dir) {
                eprintln!("rove: cannot create {}: {e}", dir.display());
            }
        }
        Dirs {
            data: data.join("chromium"),
            extension,
            lists,
            apps: config.join("ai-apps.json"),
            links: data.join("ai-links.json"),
        }
    }
}

/// Writes a file that only this user can read.
pub fn save_secret(path: &Path, text: &str) -> Result<()> {
    let mut file = OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(path)?;
    file.write_all(text.as_bytes())
}

pub fn random_key() -> Result<String> {
    let mut bytes = [0u8; 16];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn file() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("rove").join("settings"))
}

pub fn crash_reports() -> bool {
    let text = file().and_then(|path| std::fs::read_to_string(path).ok()).unwrap_or_default();
    !text.lines().any(|line| line.replace(' ', "") == "crash_reports=false")
}

pub fn set_crash_reports(on: bool) {
    soroi_desktop_report::set_enabled(on);
    let Some(path) = file() else { return };
    let folder = path.parent().map_or(Ok(()), std::fs::create_dir_all);
    if let Err(e) = folder.and_then(|()| std::fs::write(&path, format!("crash_reports={on}\n"))) {
        eprintln!("rove: cannot save {}: {e}", path.display());
    }
}
