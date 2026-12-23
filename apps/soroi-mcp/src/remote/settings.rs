//! What the person allowed, in ~/.config/soroi-mcp/remote.json, and the state of the link, in the
//! state folder. Only the person's commands write the settings, only the link writes its state.

use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

const SERVER: &str = "https://account.soroi.dev";

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub server: String,
    /// This computer's password at Soroi. Empty means off.
    pub key: String,
    /// Tool names.
    pub allowed: Vec<String>,
    pub folders: Vec<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { server: SERVER.into(), key: String::new(), allowed: Vec::new(), folders: Vec::new() }
    }
}

/// How the link is now. The link writes it, `remote status` reads it.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    /// connecting, confirm, connected or offline.
    pub now: String,
    /// Why it stopped, for the person.
    pub note: String,
    /// True once Soroi knew the key.
    pub linked: bool,
    /// True when Soroi no longer takes the key.
    pub ended: bool,
}

fn settings_file() -> PathBuf {
    dirs::config_dir().unwrap_or_default().join("soroi-mcp/remote.json")
}

/// A file in the state folder: the state, the log and the lock.
pub fn state_file(name: &str) -> PathBuf {
    dirs::state_dir().or_else(dirs::data_local_dir).unwrap_or_default().join("soroi-mcp").join(name)
}

fn read<T: DeserializeOwned + Default>(file: &Path) -> T {
    std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Replaces the file in one step, readable only by the person.
pub fn write(file: &Path, text: &str) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", file.display());
    std::fs::create_dir_all(file.parent().unwrap_or(file)).map_err(fail)?;
    let new = file.with_extension(format!("{}.new", std::process::id()));
    let mut f =
        std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&new).map_err(fail)?;
    f.write_all(text.as_bytes()).map_err(fail)?;
    std::fs::rename(&new, file).map_err(fail)
}

impl Settings {
    pub fn load() -> Settings {
        read(&settings_file())
    }

    pub fn change<R>(edit: impl FnOnce(&mut Settings) -> R) -> Result<R, String> {
        let mut s = Settings::load();
        let r = edit(&mut s);
        write(&settings_file(), &serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?)?;
        Ok(r)
    }

    /// What Soroi stores instead of the key.
    fn key_hash(&self) -> String {
        Sha256::digest(self.key.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
    }

    /// The person compares it with the code in the browser.
    pub fn code(&self) -> String {
        let h = self.key_hash().to_uppercase();
        format!("{} {}", &h[..4], &h[4..8])
    }

    /// The page where the person confirms this computer. It has the hash of the key, never the key.
    pub fn link(&self) -> String {
        let name: String = computer()
            .bytes()
            .map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") })
            .collect();
        format!("{}/computer?key={}&name={name}", self.server, self.key_hash())
    }
}

impl State {
    pub fn load() -> State {
        read(&state_file("state.json"))
    }

    pub fn save(&self) {
        if let Err(e) =
            serde_json::to_string(self).map_err(|e| e.to_string()).and_then(|t| write(&state_file("state.json"), &t))
        {
            eprintln!("soroi-mcp: {e}");
        }
    }
}

pub fn new_key() -> Result<String, String> {
    let mut b = [0u8; 32];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .map_err(|e| format!("no random numbers: {e}"))?;
    Ok(b.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn computer() -> String {
    let name = crate::apps::run("uname", &["-n"], None).unwrap_or_default();
    if name.is_empty() { "Computer".into() } else { name.chars().take(60).collect() }
}

/// The key goes to the server, so plain http only works for a server on this computer.
pub fn safe_server(url: &str) -> bool {
    if url.starts_with("https://") {
        return true;
    }
    let Some(rest) = url.strip_prefix("http://") else { return false };
    let host = rest.split(['/', ':', '?', '#']).next().unwrap_or_default();
    !rest.contains('@') && (host == "localhost" || host == "127.0.0.1" || host.ends_with(".localhost"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_only_goes_to_a_safe_server() {
        for ok in ["https://account.soroi.dev", "http://account.soroi.localhost:3075", "http://127.0.0.1:1"] {
            assert!(safe_server(ok), "{ok}");
        }
        for bad in [
            "http://soroi.dev",
            "http://localhost.evil.com",
            "http://localhost@evil.com",
            "http://localhost:x@evil.com",
            "ftp://localhost",
        ] {
            assert!(!safe_server(bad), "{bad}");
        }
    }

    #[test]
    fn the_link_has_no_key_in_it() {
        let s = Settings { key: new_key().unwrap(), ..Default::default() };
        assert!(!s.link().contains(&s.key));
        assert!(s.link().contains(&s.code().replace(' ', "").to_lowercase()));
    }
}
