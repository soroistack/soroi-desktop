//! ~/.config/soroi-photos/settings: the theme, the server, the watched folders and pause.
//! The window writes it and the tray reads it again every few seconds. The account lives in a file of its own.

use std::path::{Path, PathBuf};

use crate::account::DEFAULT_SERVER;
use crate::theme::Choice;

pub const DEFAULT_SCAN_MINUTES: u32 = 5;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Sends a report to Soroi Errors after a crash. Bug reports are always sent by hand.
    pub crash_reports: bool,
    /// The Soroi Photos server that "Connect to Soroi" opens.
    pub server: String,
    /// The folders to back up, with their subfolders.
    pub folders: Vec<PathBuf>,
    pub paused: bool,
    /// How often the folders are looked through for new and changed files.
    pub scan_minutes: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Choice::System,
            crash_reports: true,
            server: DEFAULT_SERVER.to_string(),
            folders: Vec::new(),
            paused: false,
            scan_minutes: DEFAULT_SCAN_MINUTES,
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("soroi-photos").join("settings"))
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
                "crash_reports" => s.crash_reports = v != "false",
                "folder" if !v.is_empty() => s.folders.push(PathBuf::from(v)),
                "paused" => s.paused = v == "true",
                "scan_minutes" => s.scan_minutes = v.parse().ok().filter(|m| (1..=1440).contains(m)).unwrap_or(s.scan_minutes),
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        let mut out = format!(
            "theme={}\ncrash_reports={}\nserver={}\npaused={}\nscan_minutes={}\n",
            self.theme.key(),
            self.crash_reports,
            self.server,
            self.paused,
            self.scan_minutes
        );
        for f in &self.folders {
            out.push_str(&format!("folder={}\n", f.display().to_string().replace(['\n', '\r'], "")));
        }
        out
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        let write = || -> std::io::Result<()> {
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            // Write and rename, so the tray never reads half a file.
            let tmp = p.with_extension("tmp");
            std::fs::write(&tmp, self.serialize())?;
            std::fs::rename(&tmp, &p)
        };
        if let Err(e) = write() {
            eprintln!("soroi-photos: cannot save settings to {}: {e}", p.display());
            soroi_desktop_report::capture(&e);
        }
    }

    /// Adds a folder unless it, or a folder around it, is in the list already.
    /// Folders inside the new one leave the list, because the new one covers them.
    pub fn add_folder(&mut self, folder: &Path) -> Result<(), String> {
        if !folder.is_dir() {
            return Err(format!("{} is not a folder.", folder.display()));
        }
        if let Some(f) = self.folders.iter().find(|f| folder.starts_with(f)) {
            return Err(format!("{} is backed up already.", f.display()));
        }
        self.folders.retain(|f| !f.starts_with(folder));
        self.folders.push(folder.to_path_buf());
        Ok(())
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
            server: "http://photos.soroi.localhost:3140".into(),
            folders: vec!["/home/mari/Pictures".into(), "/mnt/nas/Camera".into()],
            paused: true,
            scan_minutes: 15,
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
        let odd = Settings::parse("server=ftp://x\nscan_minutes=0\nfoo=1");
        assert_eq!(odd.server, DEFAULT_SERVER);
        assert_eq!(odd.scan_minutes, DEFAULT_SCAN_MINUTES);
    }

    #[test]
    fn a_folder_covers_its_subfolders() {
        let root = std::env::temp_dir().join(format!("soroi-photos-settings-{}", std::process::id()));
        let inner = root.join("2026");
        std::fs::create_dir_all(&inner).unwrap();
        let mut s = Settings::default();
        s.add_folder(&inner).unwrap();
        s.add_folder(&root).unwrap();
        assert_eq!(s.folders, vec![root.clone()]);
        assert!(s.add_folder(&inner).is_err());
        assert!(s.add_folder(&root.join("missing")).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
