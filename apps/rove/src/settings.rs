use std::fs::{File, OpenOptions};
use std::io::{Read, Result, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

/// Which Rove this is. Each kind has its own logins, window and socket, and works at the same time as the others.
#[derive(Clone, PartialEq)]
pub enum Run {
    Main,
    /// A second Rove with its own logins, like one for each brand. It lets in the same AI apps as the first one.
    Space(String),
    Demo,
}

/// The name becomes the name of a folder.
pub fn is_space(name: &str) -> bool {
    (1..=40).contains(&name.len()) && name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

/// Where this run keeps its files. The demo shares only the block lists.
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
    pub fn new(run: &Run) -> Dirs {
        let home = PathBuf::from(".");
        let data = dirs::data_dir().unwrap_or(home.clone()).join("rove");
        let config = dirs::config_dir().unwrap_or(home.clone()).join("rove");
        let (data, config) = match run {
            Run::Main => (data, config),
            Run::Space(name) => (data.join("spaces").join(name), config),
            Run::Demo => {
                let dir = std::env::temp_dir().join(format!("rove-demo-{}", std::process::id()));
                (dir.clone(), dir)
            }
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
