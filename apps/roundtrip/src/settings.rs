use std::path::PathBuf;

use crate::theme::Choice;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Sends a report to Soroi Errors after a crash. Bug reports are always sent by hand.
    pub crash_reports: bool,
    /// The project that was open.
    pub project: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { theme: Choice::System, crash_reports: true, project: String::new() }
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("roundtrip").join("settings"))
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
                "project" => s.project = v.trim().into(),
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        format!("theme={}\ncrash_reports={}\nproject={}\n", self.theme.key(), self.crash_reports, self.project)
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
            eprintln!("roundtrip: cannot save settings to {}: {e}", p.display());
            soroi_desktop_report::capture(&e);
        }
    }
}
