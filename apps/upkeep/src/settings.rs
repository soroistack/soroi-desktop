use std::path::PathBuf;

use crate::list::SortKey;
use crate::theme::Choice;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Sends a report to Soroi Errors after a crash. Bug reports are always sent by hand.
    pub crash_reports: bool,
    pub sort: SortKey,
    pub desc: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { theme: Choice::System, crash_reports: true, sort: SortKey::Risk, desc: true }
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("upkeep").join("settings"))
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
                "crash_reports" => s.crash_reports = v.trim() != "false",
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        format!(
            "theme={}\ncrash_reports={}\nsort={}\ndesc={}\n",
            self.theme.key(),
            self.crash_reports,
            self.sort.key(),
            self.desc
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
            eprintln!("upkeep: cannot save settings to {}: {e}", p.display());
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
        let s =
            Settings { theme: Choice::Fixed(Palette::Nord), crash_reports: false, sort: SortKey::Size, desc: false };
        assert_eq!(Settings::parse(&s.serialize()), s);
        assert_eq!(Settings::parse("theme=neon\nnonsense"), Settings::default());
    }
}
