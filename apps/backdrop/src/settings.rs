use std::path::{Path, PathBuf};

use crate::backend;
use crate::library;
use crate::theme::Choice;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// The folder that holds one sub folder per set.
    pub library: PathBuf,
    /// The active set, by folder name.
    pub set: String,
    /// Minutes between images for sets that are not named by hour.
    pub every: u32,
    /// One image that stays on. It pauses the rotation.
    pub pin: Option<PathBuf>,
    /// A symlink that always points at the shown image, for lock screens.
    pub link: Option<PathBuf>,
}

pub const EVERY_CHOICES: [u32; 7] = [5, 15, 30, 60, 120, 240, 1440];

impl Default for Settings {
    fn default() -> Self {
        let library = dirs::picture_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default()
            .join("Wallpapers");
        Settings {
            theme: Choice::System,
            library,
            set: String::new(),
            every: 60,
            pin: None,
            link: None,
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("backdrop").join("settings"))
}

impl Settings {
    /// Reads the settings file. On the first run, it imports the setup that awww shows now and saves it.
    pub fn load() -> Settings {
        match path().and_then(|p| std::fs::read_to_string(p).ok()) {
            Some(text) => Settings::parse(&text),
            None => {
                let s = Settings::import();
                if s.library.is_dir() {
                    s.save();
                }
                s
            }
        }
    }

    /// The wallpaper on screen names the library and the set: `<library>/<set>/<image>`.
    fn import() -> Settings {
        let mut s = Settings::default();
        if let Some(shown) = backend::query().into_iter().next()
            && let Some(set_dir) = shown.parent()
            && let Some(library) = set_dir.parent()
        {
            s.library = library.to_path_buf();
            s.set = set_dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            // Pins the image when the folder holds one image only, so nothing changes.
            if library::read_set(set_dir).is_none_or(|set| set.images.len() < 2) {
                s.pin = Some(shown.clone());
            }
            s.link = find_link(library);
        }
        if s.set.is_empty()
            && let Some(first) = library::scan(&s.library).into_iter().next()
        {
            s.set = first.name;
        }
        s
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
                "library" if !v.is_empty() => s.library = expand(v),
                "set" => s.set = v.to_string(),
                "every" => s.every = v.parse().ok().filter(|n| *n > 0).unwrap_or(s.every),
                "pin" => s.pin = (!v.is_empty()).then(|| expand(v)),
                "link" => s.link = (!v.is_empty()).then(|| expand(v)),
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        let opt = |p: &Option<PathBuf>| {
            p.as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        };
        format!(
            "theme={}\nlibrary={}\nset={}\nevery={}\npin={}\nlink={}\n",
            self.theme.key(),
            self.library.display(),
            self.set,
            self.every,
            opt(&self.pin),
            opt(&self.link),
        )
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        let write = || -> std::io::Result<()> {
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            // Writes a temp file first, so the rotation never reads a half-written file.
            let tmp = p.with_extension("tmp");
            std::fs::write(&tmp, self.serialize())?;
            std::fs::rename(tmp, &p)
        };
        if let Err(e) = write() {
            eprintln!("backdrop: cannot save settings to {}: {e}", p.display());
        }
    }
}

/// A symlink named `current.*` in the library, like the one hyprlock reads.
fn find_link(library: &Path) -> Option<PathBuf> {
    std::fs::read_dir(library)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.file_stem().is_some_and(|s| s == "current")
                && p.symlink_metadata()
                    .is_ok_and(|m| m.file_type().is_symlink())
        })
}

fn expand(v: &str) -> PathBuf {
    match v.strip_prefix("~/") {
        Some(rest) => dirs::home_dir().unwrap_or_default().join(rest),
        None => PathBuf::from(v),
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
            library: PathBuf::from("/w"),
            set: "lakeside".into(),
            every: 30,
            pin: Some(PathBuf::from("/w/lakeside/3.jpg")),
            link: Some(PathBuf::from("/w/current.jpg")),
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
        let none = Settings {
            pin: None,
            link: None,
            ..s
        };
        assert_eq!(Settings::parse(&none.serialize()), none);
    }

    #[test]
    fn bad_lines_are_skipped() {
        let s = Settings::parse("theme=neon\nnonsense\nevery=0\nevery=abc\nset=sea");
        assert_eq!(s.theme, Choice::System);
        assert_eq!(s.every, 60);
        assert_eq!(s.set, "sea");
    }
}
