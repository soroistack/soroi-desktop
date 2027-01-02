//! ~/.config/soroi-chat/settings: `theme=`, `server=`, `notifications=`, `background=` and `crash_reports=`. The account lives in a file of its own.

use std::path::PathBuf;

use crate::account::DEFAULT_SERVER;
use crate::theme::Choice;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Desktop notifications for mentions and direct messages.
    pub notifications: bool,
    pub background: bool,
    /// Sends a report to Soroi after a crash. Bug reports are always sent by hand.
    pub crash_reports: bool,
    /// The Soroi Chat server that "Connect to Soroi" opens.
    pub server: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Choice::System,
            notifications: true,
            background: true,
            crash_reports: true,
            server: DEFAULT_SERVER.to_string(),
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("soroi-chat").join("settings"))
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
                "notifications" => s.notifications = v != "false",
                "background" => s.background = v != "false",
                "crash_reports" => s.crash_reports = v != "false",
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        format!(
            "theme={}\nnotifications={}\nbackground={}\ncrash_reports={}\nserver={}\n",
            self.theme.key(),
            self.notifications,
            self.background,
            self.crash_reports,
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
            eprintln!("soroi-chat: cannot save settings to {}: {e}", p.display());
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
            notifications: false,
            background: false,
            crash_reports: false,
            server: "http://chat.soroi.localhost:3205".into(),
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
        assert_eq!(Settings::parse("theme=neon\nserver=ftp://x\nnonsense"), Settings::default());
    }
}
