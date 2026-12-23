//! The signed-in account: server, API token, person, workspace name and e-mail.
//! Stored in the config folder, readable only by the user.

use std::path::PathBuf;

pub const DEFAULT_SERVER: &str = "https://chat.soroi.dev";

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Account {
    pub server: String,
    pub token: String,
    /// The id of the person.
    pub user: String,
    pub workspace: String,
    pub email: String,
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("soroi-chat").join("account"))
}

impl Account {
    pub fn load() -> Option<Account> {
        let text = std::fs::read_to_string(path()?).ok()?;
        let a = Account::parse(&text);
        (!a.token.is_empty() && !a.server.is_empty() && !a.user.is_empty()).then_some(a)
    }

    fn parse(text: &str) -> Account {
        let mut a = Account::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim().to_string();
            match k.trim() {
                "server" => a.server = v,
                "token" => a.token = v,
                "user" => a.user = v,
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
            "server={}\ntoken={}\nuser={}\nworkspace={}\nemail={}\n",
            clean(&self.server),
            clean(&self.token),
            clean(&self.user),
            clean(&self.workspace),
            clean(&self.email)
        )
    }

    pub fn save(&self) -> Result<(), String> {
        let p = path().ok_or("No config folder.")?;
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        use std::io::Write;
        opts.open(&p)
            .and_then(|mut f| f.write_all(self.serialize().as_bytes()))
            .map_err(|e| e.to_string())
    }

    /// Forgets the token on this computer. The server keeps it until it expires or is revoked.
    pub fn forget() {
        if let Some(p) = path() {
            let _ = std::fs::remove_file(p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn account_round_trip() {
        let a = Account {
            server: "http://chat.soroi.localhost:3205".into(),
            token: "ch_abc".into(),
            user: "u1".into(),
            workspace: "Acme\nInc".into(),
            email: "mari@soroi.test".into(),
        };
        let back = Account::parse(&a.serialize());
        assert_eq!((back.token.as_str(), back.user.as_str()), ("ch_abc", "u1"));
        assert_eq!(back.workspace, "Acme Inc");
    }
}
