use std::path::PathBuf;

use crate::theme::Choice;

/// Which program makes the connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Client {
    /// OpenSSH when it is installed, else the built-in client.
    Auto,
    OpenSsh,
    BuiltIn,
}

impl Client {
    pub fn key(self) -> &'static str {
        match self {
            Client::Auto => "auto",
            Client::OpenSsh => "openssh",
            Client::BuiltIn => "built-in",
        }
    }

    fn from_key(s: &str) -> Option<Client> {
        [Client::Auto, Client::OpenSsh, Client::BuiltIn].into_iter().find(|c| c.key() == s)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Sends a report to Soroi Errors after a crash. Bug reports are always sent by hand.
    pub crash_reports: bool,
    pub client: Client,
    /// Checks each host's SSH port on start and on refresh.
    pub check: bool,
    pub tailscale: bool,
    pub lan: bool,
    /// The terminal program. Empty: $TERMINAL, then the first one found.
    pub terminal: String,
    /// Host keys ("cfg:web") pinned to the top.
    pub pins: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Choice::System,
            crash_reports: true,
            client: Client::Auto,
            check: true,
            tailscale: true,
            lan: true,
            terminal: String::new(),
            pins: Vec::new(),
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("gangway").join("settings"))
}

impl Settings {
    pub fn load() -> Settings {
        let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        Settings::parse(&text)
    }

    /// Unknown keys are skipped, so settings files from other versions still load.
    fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let v = v.trim();
            match k.trim() {
                "theme" => s.theme = Choice::from_key(v).unwrap_or(s.theme),
                "client" => s.client = Client::from_key(v).unwrap_or(s.client),
                "check" => s.check = v != "false",
                "tailscale" => s.tailscale = v != "false",
                "lan" => s.lan = v != "false",
                "terminal" => s.terminal = v.to_string(),
                "pins" => s.pins = v.split(',').map(str::trim).filter(|p| !p.is_empty()).map(String::from).collect(),
                "crash_reports" => s.crash_reports = v.trim() != "false",
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        format!(
            "theme={}\ncrash_reports={}\nclient={}\ncheck={}\ntailscale={}\nlan={}\nterminal={}\npins={}\n",
            self.theme.key(),
            self.crash_reports,
            self.client.key(),
            self.check,
            self.tailscale,
            self.lan,
            self.terminal,
            self.pins.join(",")
        )
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        let write = || -> std::io::Result<()> {
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&p, self.serialize())
        };
        if let Err(e) = write() {
            eprintln!("gangway: cannot save settings to {}: {e}", p.display());
            soroi_desktop_report::capture(&e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Palette;

    #[test]
    fn settings_round_trip() {
        let s = Settings {
            theme: Choice::Fixed(Palette::Nord),
            crash_reports: false,
            client: Client::BuiltIn,
            check: false,
            tailscale: false,
            lan: true,
            terminal: "foot".into(),
            pins: vec!["cfg:web".into(), "ts:pi".into()],
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
        assert_eq!(Settings::parse("theme=neon\nclient=telnet\nfoo=bar"), Settings::default());
    }
}
