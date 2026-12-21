use std::path::PathBuf;

use crate::fs::SortKey;
use crate::theme::Choice;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Sends a report to Soroi Errors after a crash. Bug reports are always sent by hand.
    pub crash_reports: bool,
    /// Moves old items from Downloads to the trash each time Burrow opens.
    pub clean_downloads: bool,
    pub sort: SortKey,
    pub desc: bool,
    pub hidden: bool,
    /// Shows the folder as a grid of thumbnails instead of a list.
    pub grid: bool,
    /// Network shares this person connected to, newest first. The sidebar offers them again.
    pub servers: Vec<String>,
    /// The Soroi Files server that Settings signs in to. Only a self-hosted Files changes it.
    pub files_server: String,
    /// The sidebar Places in order. None shows the default places until the person adds or removes one.
    pub places: Option<Vec<PathBuf>>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Choice::System,
            crash_reports: true,
            clean_downloads: false,
            sort: SortKey::Name,
            desc: false,
            hidden: false,
            grid: false,
            servers: Vec::new(),
            files_server: crate::soroi::DEFAULT_SERVER.to_string(),
            places: None,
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
                "view" => s.grid = v == "grid",
                "server" if !v.is_empty() => s.servers.push(v.to_string()),
                "files_server" if !v.is_empty() => s.files_server = v.to_string(),
                "crash_reports" => s.crash_reports = v.trim() != "false",
                "clean_downloads" => s.clean_downloads = v == "true",
                // An empty `place=` line keeps an empty list apart from the defaults.
                "place" => {
                    let list = s.places.get_or_insert_with(Vec::new);
                    if !v.is_empty() {
                        list.push(PathBuf::from(v));
                    }
                }
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        let mut out = format!(
            "theme={}\ncrash_reports={}\nclean_downloads={}\nsort={}\ndesc={}\nhidden={}\nview={}\n",
            self.theme.key(),
            self.crash_reports,
            self.clean_downloads,
            self.sort.key(),
            self.desc,
            self.hidden,
            if self.grid { "grid" } else { "list" }
        );
        for s in &self.servers {
            out.push_str(&format!("server={s}\n"));
        }
        out.push_str(&format!("files_server={}\n", self.files_server));
        match &self.places {
            Some(list) if list.is_empty() => out.push_str("place=\n"),
            Some(list) => list.iter().for_each(|p| out.push_str(&format!("place={}\n", p.display()))),
            None => {}
        }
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
            clean_downloads: true,
            sort: SortKey::Modified,
            desc: true,
            hidden: true,
            grid: true,
            servers: vec!["smb://nas/photos/".into(), "sftp://me@host/".into()],
            files_server: "http://files.soroi.localhost:3225".into(),
            places: Some(vec!["/home/me".into(), "/home/me/My Code".into()]),
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
        let none = Settings { places: Some(Vec::new()), ..Settings::default() };
        assert_eq!(Settings::parse(&none.serialize()), none);
        assert_eq!(Settings::parse("theme=neon\nnonsense"), Settings::default());
    }
}
