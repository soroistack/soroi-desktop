use std::path::{Path, PathBuf};

use crate::theme::Choice;

const RECENT: usize = 12;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Sends a report to Soroi Errors after a crash. Bug reports are always sent by hand.
    pub crash_reports: bool,
    /// The repositories opened last, newest first.
    pub recent: Vec<PathBuf>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { theme: Choice::System, crash_reports: true, recent: Vec::new() }
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("bough").join("settings"))
}

impl Settings {
    pub fn load() -> Settings {
        Settings::parse(&path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default())
    }

    /// Unknown keys are skipped, so settings files from other versions still load.
    fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            match k.trim() {
                "theme" => s.theme = Choice::from_key(v).unwrap_or(s.theme),
                "crash_reports" => s.crash_reports = v.trim() != "false",
                "recent" if !v.is_empty() => s.recent.push(PathBuf::from(v)),
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        let mut out = format!("theme={}\ncrash_reports={}\n", self.theme.key(), self.crash_reports);
        for r in &self.recent {
            out.push_str(&format!("recent={}\n", r.display()));
        }
        out
    }

    pub fn opened(&mut self, repo: &Path) {
        self.recent.retain(|r| r != repo);
        self.recent.insert(0, repo.to_path_buf());
        self.recent.truncate(RECENT);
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
            eprintln!("bough: cannot save settings to {}: {e}", p.display());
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
        let mut s = Settings { theme: Choice::Fixed(Palette::Nord), crash_reports: false, recent: Vec::new() };
        for p in ["/a", "/b = c", "/a"] {
            s.opened(Path::new(p));
        }
        assert_eq!(s.recent, [PathBuf::from("/a"), PathBuf::from("/b = c")]);
        assert_eq!(Settings::parse(&s.serialize()), s);
        assert_eq!(Settings::parse("theme=neon\nfoo=bar\nrecent="), Settings::default());
    }
}
