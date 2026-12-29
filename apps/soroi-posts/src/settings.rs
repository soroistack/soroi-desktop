//! ~/.config/soroi-posts/settings: `theme=`, `server=`, `work=` and `login=`. The Soroi account lives in a file of its own.

use std::path::PathBuf;

use crate::account::DEFAULT_SERVER;
use crate::theme::Choice;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Sends a report to Soroi Errors after a crash. Bug reports are always sent by hand.
    pub crash_reports: bool,
    /// Whether this computer looks for threads and posts.
    pub work: bool,
    /// The Claude Code login to use, like "claude-personal". Empty: the first one with Rove.
    pub login: String,
    /// The Soroi Posts server that "Connect to Soroi" opens.
    pub server: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Choice::System,
            crash_reports: true,
            work: true,
            login: String::new(),
            server: DEFAULT_SERVER.to_string(),
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("soroi-posts").join("settings"))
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
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match k.trim() {
                "theme" => s.theme = Choice::from_key(v).unwrap_or(s.theme),
                "server" if v.starts_with("http") => s.server = v.trim_end_matches('/').to_string(),
                "work" => s.work = v != "false",
                "login" => s.login = v.to_string(),
                "crash_reports" => s.crash_reports = v.trim() != "false",
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        format!(
            "theme={}\ncrash_reports={}\nwork={}\nlogin={}\nserver={}\n",
            self.theme.key(),
            self.crash_reports,
            self.work,
            self.login,
            self.server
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
            eprintln!("soroi-posts: cannot save settings to {}: {e}", p.display());
            soroi_desktop_report::capture(&e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip() {
        let s = Settings {
            theme: Choice::System,
            crash_reports: false,
            work: false,
            login: "claude-personal".into(),
            server: "http://posts.soroi.localhost:3215".into(),
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
        assert_eq!(Settings::parse("server=ftp://x\nfoo=1").server, DEFAULT_SERVER);
    }
}
