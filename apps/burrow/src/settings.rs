use std::path::PathBuf;

use crate::fs::SortKey;
use crate::theme::Choice;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Sends a report to Soroi Errors after a crash. Bug reports are always sent by hand.
    pub crash_reports: bool,
    pub sort: SortKey,
    pub desc: bool,
    pub hidden: bool,
    /// Network shares this person connected to, newest first. The sidebar offers them again.
    pub servers: Vec<String>,
    /// The Soroi Files server that Settings signs in to. Only a self-hosted Files changes it.
    pub files_server: String,
    /// Adds "Send to Sign" to the file menu. Off by default: most people never sign files.
    pub sign: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Choice::System,
            crash_reports: true,
            sort: SortKey::Name,
            desc: false,
            hidden: false,
            servers: Vec::new(),
            files_server: crate::soroi::DEFAULT_SERVER.to_string(),
            sign: false,
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("burrow").join("settings"))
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
                "sort" => s.sort = SortKey::from_key(v).unwrap_or(s.sort),
                "desc" => s.desc = v == "true",
                "hidden" => s.hidden = v == "true",
                "server" if !v.is_empty() => s.servers.push(v.to_string()),
                "files_server" if !v.is_empty() => s.files_server = v.to_string(),
                "sign" => s.sign = v == "true",
                "crash_reports" => s.crash_reports = v.trim() != "false",
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        let mut out = format!(
            "theme={}\ncrash_reports={}\nsort={}\ndesc={}\nhidden={}\n",
            self.theme.key(),
            self.crash_reports,
            self.sort.key(),
            self.desc,
            self.hidden
        );
        for s in &self.servers {
            out.push_str(&format!("server={s}\n"));
        }
        out.push_str(&format!("files_server={}\nsign={}\n", self.files_server, self.sign));
        out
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
            eprintln!("burrow: cannot save settings to {}: {e}", p.display());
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
            theme: Choice::Fixed(Palette::Nord), crash_reports: false,
            sort: SortKey::Modified,
            desc: true,
            hidden: true,
            servers: vec!["smb://nas/photos/".into(), "sftp://me@host/".into()],
            files_server: "http://files.soroi.localhost:3225".into(),
            sign: true,
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
        assert_eq!(Settings::parse("theme=neon\nnonsense"), Settings::default());
    }
}
