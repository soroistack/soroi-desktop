use std::path::{Path, PathBuf};

use crate::backend::{self, Effect};
use crate::builtin;
use crate::library::{self, Kind};
use crate::theme::Choice;

/// One still picture, or a set that changes with the time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Picture,
    Timed,
}

impl Mode {
    fn key(self) -> &'static str {
        match self {
            Mode::Picture => "picture",
            Mode::Timed => "timed",
        }
    }

    fn from_key(k: &str) -> Option<Mode> {
        [Mode::Picture, Mode::Timed]
            .into_iter()
            .find(|m| m.key() == k)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Picture {
    /// A built-in wallpaper by key, saved as `builtin:<key>`.
    Builtin(String),
    File(PathBuf),
}

impl Picture {
    pub fn path(&self) -> PathBuf {
        match self {
            Picture::Builtin(k) => builtin::still_path(k),
            Picture::File(p) => p.clone(),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Picture::Builtin(k) => builtin::label(k).to_string(),
            Picture::File(p) => p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        }
    }

    fn key(&self) -> String {
        match self {
            Picture::Builtin(k) => format!("builtin:{k}"),
            Picture::File(p) => p.display().to_string(),
        }
    }

    fn parse(v: &str) -> Picture {
        match v.strip_prefix("builtin:") {
            Some(k) => Picture::Builtin(k.to_string()),
            None => Picture::File(expand(v)),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Sends a report to Soroi Errors after a crash. Bug reports are always sent by hand.
    pub crash_reports: bool,
    pub mode: Mode,
    /// The still picture for `Mode::Picture`.
    pub picture: Picture,
    /// How the screen moves to a picture you pick.
    pub effect: Effect,
    /// The folder that holds one sub folder per set.
    pub library: PathBuf,
    /// The active set, by folder name.
    pub set: String,
    /// Minutes between images for sets that are not named by hour.
    pub every: u32,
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
            crash_reports: true,
            mode: Mode::Picture,
            picture: Picture::Builtin(builtin::DEFAULT.to_string()),
            effect: Effect::Grow,
            library,
            set: String::new(),
            every: 60,
            link: None,
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("backdrop").join("settings"))
}

impl Settings {
    /// Reads the settings file. On the first run, it keeps the wallpaper the daemon shows and saves it.
    pub fn load() -> Settings {
        match path().and_then(|p| std::fs::read_to_string(p).ok()) {
            Some(text) => Settings::parse(&text),
            None => {
                let s = Settings::import();
                s.save();
                s
            }
        }
    }

    /// Keeps the wallpaper on screen. A folder named by hour, `<library>/<set>/<hour>.jpg`, stays a
    /// timed set. Any other image stays on as the picture.
    fn import() -> Settings {
        let mut s = Settings::default();
        if let Some(shown) = backend::query().into_iter().next()
            && let Some(set_dir) = shown.parent()
            && let Some(library) = set_dir.parent()
        {
            let by_hour = library::read_set(set_dir)
                .is_some_and(|set| set.kind == Kind::ByHour && set.images.len() > 1);
            if by_hour {
                s.mode = Mode::Timed;
                s.library = library.to_path_buf();
                s.set = set_dir
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
            } else {
                s.picture = Picture::File(shown.clone());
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
        let (mut mode, mut pin) = (None, None);
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let v = v.trim();
            match k.trim() {
                "theme" => s.theme = Choice::from_key(v).unwrap_or(s.theme),
                "mode" => {
                    mode = Mode::from_key(v);
                }
                "picture" if !v.is_empty() => s.picture = Picture::parse(v),
                "effect" => s.effect = Effect::from_key(v).unwrap_or(s.effect),
                "library" if !v.is_empty() => s.library = expand(v),
                "set" => s.set = v.to_string(),
                "every" => s.every = v.parse().ok().filter(|n| *n > 0).unwrap_or(s.every),
                "pin" => {
                    pin = (!v.is_empty()).then(|| expand(v));
                }
                "link" => s.link = (!v.is_empty()).then(|| expand(v)),
                "crash_reports" => s.crash_reports = v.trim() != "false",
                _ => {}
            }
        }
        // Files from 0.2 have no mode. A pin there was a still picture, else a set rotated.
        s.mode = match (mode, pin) {
            (Some(m), _) => m,
            (None, Some(p)) => {
                s.picture = Picture::File(p);
                Mode::Picture
            }
            (None, None) if s.set.is_empty() => Mode::Picture,
            (None, None) => Mode::Timed,
        };
        s
    }

    fn serialize(&self) -> String {
        let opt = |p: &Option<PathBuf>| {
            p.as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        };
        // A 0.2 rotation that still runs reads only `pin`, so it shows the picture too.
        let pin = (self.mode == Mode::Picture).then(|| self.picture.path());
        format!(
            "theme={}\ncrash_reports={}\nmode={}\npicture={}\neffect={}\nlibrary={}\nset={}\nevery={}\npin={}\nlink={}\n",
            self.theme.key(),
            self.crash_reports,
            self.mode.key(),
            self.picture.key(),
            self.effect.key(),
            self.library.display(),
            self.set,
            self.every,
            opt(&pin),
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
            soroi_desktop_report::capture(&e);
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
            theme: Choice::Fixed(Palette::Nord), crash_reports: false,
            mode: Mode::Timed,
            picture: Picture::File(PathBuf::from("/w/lakeside/3.jpg")),
            effect: Effect::Wave,
            library: PathBuf::from("/w"),
            set: "lakeside".into(),
            every: 30,
            link: Some(PathBuf::from("/w/current.jpg")),
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
        let still = Settings {
            mode: Mode::Picture,
            picture: Picture::Builtin("fjord".into()),
            link: None,
            ..s
        };
        assert_eq!(Settings::parse(&still.serialize()), still);
    }

    #[test]
    fn old_files_keep_working() {
        let pinned = Settings::parse("set=lakeside\npin=/w/lakeside/3.jpg\n");
        assert_eq!(pinned.mode, Mode::Picture);
        assert_eq!(
            pinned.picture,
            Picture::File(PathBuf::from("/w/lakeside/3.jpg"))
        );
        assert_eq!(Settings::parse("set=lakeside\npin=\n").mode, Mode::Timed);
        assert_eq!(Settings::parse("theme=nord\n").mode, Mode::Picture);
    }

    #[test]
    fn a_picture_writes_the_old_pin_too() {
        let s = Settings::default();
        let text = s.serialize();
        let pin = format!("pin={}", builtin::still_path(builtin::DEFAULT).display());
        assert!(text.lines().any(|l| l == pin), "{text}");
    }

    #[test]
    fn bad_lines_are_skipped() {
        let s = Settings::parse("theme=neon\nnonsense\nevery=0\nevery=abc\nset=sea");
        assert_eq!(s.theme, Choice::System);
        assert_eq!(s.every, 60);
        assert_eq!(s.set, "sea");
    }
}
