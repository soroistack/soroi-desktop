//! Soroi Files in the sidebar. Files serves WebDAV at `<server>/dav/`, so GVfs mounts it like
//! any network share and the normal listing, copy, preview and open-with work on the mount.
//! The login is an API token (`fi_…`) from a browser sign-in. It is the WebDAV password.
//! Nothing connects until the person turns it on in Settings.

pub mod sign;
pub mod signin;

use std::path::{Path, PathBuf};
use std::time::Duration;

pub const DEFAULT_SERVER: &str = "https://files.soroi.dev";

/// The sidebar and the mount list show this name.
pub const LABEL: &str = "Soroi Files";

/// GVfs asks for a user. Files reads only the password.
pub const DAV_USER: &str = "soroi";

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Account {
    pub server: String,
    pub token: String,
    pub workspace: String,
    pub email: String,
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("burrow").join("soroi-files"))
}

impl Account {
    pub fn load() -> Option<Account> {
        let text = std::fs::read_to_string(path()?).ok()?;
        let a = Account::parse(&text);
        (!a.token.is_empty() && !a.server.is_empty()).then_some(a)
    }

    fn parse(text: &str) -> Account {
        let mut a = Account::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim().to_string();
            match k.trim() {
                "server" => a.server = v,
                "token" => a.token = v,
                "workspace" => a.workspace = v,
                "email" => a.email = v,
                _ => {}
            }
        }
        a
    }

    fn serialize(&self) -> String {
        let clean = |s: &str| s.replace(['\n', '\r'], " ");
        format!(
            "server={}\ntoken={}\nworkspace={}\nemail={}\n",
            clean(&self.server),
            clean(&self.token),
            clean(&self.workspace),
            clean(&self.email)
        )
    }

    /// Writes the account readable only by this user: the token opens the person's files.
    pub fn save(&self) -> Result<(), String> {
        let p = path().ok_or("No config folder.")?;
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        use std::io::Write;
        opts.open(&p).and_then(|mut f| f.write_all(self.serialize().as_bytes())).map_err(|e| e.to_string())
    }

    /// Forgets the token on this computer. Soroi keeps it until it expires or the person revokes it in Account.
    pub fn forget() {
        if let Some(p) = path() {
            let _ = std::fs::remove_file(p);
        }
    }

    pub fn dav_uri(&self) -> String {
        dav_uri(&self.server)
    }
}

/// The GVfs location of a Files server: `https://files.soroi.dev` is `davs://files.soroi.dev/dav/`.
pub fn dav_uri(server: &str) -> String {
    let s = server.trim().trim_end_matches('/');
    match s.split_once("://") {
        Some(("http", rest)) => format!("dav://{rest}/dav/"),
        Some((_, rest)) => format!("davs://{rest}/dav/"),
        None => format!("davs://{s}/dav/"),
    }
}

/// The WebDAV URL of a path inside the mount, like `https://files.soroi.dev/dav/My%20files/a.txt`.
pub fn dav_url(server: &str, rel: &Path) -> String {
    let rel = crate::fs::trash::percent_encode(&rel.to_string_lossy());
    format!("{}/dav/{}", server.trim().trim_end_matches('/'), rel.trim_start_matches('/'))
}

/// Puts an item in the Soroi Files trash with one WebDAV DELETE. GVfs deletes only empty folders,
/// and deleting a folder file by file would fill the trash with loose files.
pub fn trash(account: &Account, rel: &Path) -> Result<(), String> {
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(60))).http_status_as_error(false).build(),
    );
    let url = dav_url(&account.server, rel);
    let resp = agent
        .delete(&url)
        .header("Authorization", &format!("Bearer {}", account.token))
        .call()
        .map_err(|e| format!("No connection to Soroi Files: {e}"))?;
    let status = resp.status().as_u16();
    if (200..300).contains(&status) {
        return Ok(());
    }
    let body = resp.into_body().read_to_string().unwrap_or_default();
    Err(match status {
        401 => "Soroi Files refused this computer's sign-in. Connect again in Settings.".into(),
        _ if body.trim().is_empty() => format!("Soroi Files answered {status}."),
        _ => body.trim().to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dav_locations() {
        assert_eq!(dav_uri("https://files.soroi.dev"), "davs://files.soroi.dev/dav/");
        assert_eq!(dav_uri("http://files.soroi.localhost:3225/"), "dav://files.soroi.localhost:3225/dav/");
        assert_eq!(dav_uri("files.example.com"), "davs://files.example.com/dav/");
        assert_eq!(dav_url("http://x:3225/", Path::new("My files/a#b.txt")), "http://x:3225/dav/My%20files/a%23b.txt");
    }

    #[test]
    fn account_round_trip() {
        let a = Account { server: "https://files.soroi.dev".into(), token: "fi_x".into(), workspace: "Acme\nInc".into(), email: "a@b.c".into() };
        let back = Account::parse(&a.serialize());
        assert_eq!(back.token, "fi_x");
        assert_eq!(back.workspace, "Acme Inc");
    }
}
