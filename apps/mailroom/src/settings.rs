use std::path::PathBuf;

use crate::theme::Choice;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Sends a report to Soroi Errors after a crash. Bug reports are always sent by hand.
    pub crash_reports: bool,
    /// Where apps send mail. Mailpit's port, so `.env` files need no change.
    pub smtp: String,
    /// The browser view and the Mailpit-style API.
    pub http: String,
    /// The newest mails to keep. 0 keeps all.
    pub keep: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Choice::System,
            crash_reports: true,
            smtp: "127.0.0.1:1025".into(),
            http: "127.0.0.1:8025".into(),
            keep: 500,
        }
    }
}

pub fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("mailroom").join("settings"))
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
                "smtp" if !v.is_empty() => s.smtp = v.to_string(),
                "http" => s.http = v.to_string(),
                "keep" => s.keep = v.parse().unwrap_or(s.keep),
                "crash_reports" => s.crash_reports = v.trim() != "false",
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        format!(
            "theme={}\ncrash_reports={}\nsmtp={}\nhttp={}\nkeep={}\n",
            self.theme.key(),
            self.crash_reports,
            self.smtp,
            self.http,
            self.keep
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
            eprintln!("mailroom: cannot save settings to {}: {e}", p.display());
            soroi_desktop_report::capture(&e);
        }
    }

    pub fn smtp_url(&self) -> String {
        format!("smtp://{}:{}", self.smtp_host(), self.smtp_port())
    }

    pub fn smtp_port(&self) -> &str {
        self.smtp.rsplit_once(':').map_or(self.smtp.as_str(), |(_, p)| p)
    }

    pub fn smtp_host(&self) -> &str {
        self.smtp.rsplit_once(':').map_or("127.0.0.1", |(h, _)| h)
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
            smtp: "0.0.0.0:2525".into(),
            http: "".into(),
            keep: 0,
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
        assert_eq!(Settings::parse("theme=neon\nfoo=bar\nkeep=x"), Settings::default());
        assert_eq!(s.smtp_port(), "2525");
        assert_eq!(s.smtp_url(), "smtp://0.0.0.0:2525");
    }
}
