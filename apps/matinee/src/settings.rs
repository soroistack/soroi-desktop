use std::path::PathBuf;

use crate::theme::Choice;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Sends a report to Soroi Errors after a crash. Bug reports are always sent by hand.
    pub crash_reports: bool,
    pub volume: f64,
    pub muted: bool,
    pub sub_scale: f64,
    /// Plays the next file of the folder when one ends.
    pub autoplay: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Choice::System,
            crash_reports: true,
            volume: 100.0,
            muted: false,
            sub_scale: 1.0,
            autoplay: true,
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("matinee").join("settings"))
}

impl Settings {
    pub fn load() -> Settings {
        path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| Settings::parse(&t)).unwrap_or_default()
    }

    /// Unknown keys are skipped, so settings files from other versions still load.
    fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim();
            match k.trim() {
                "theme" => s.theme = Choice::from_key(v).unwrap_or(s.theme),
                "crash_reports" => s.crash_reports = v != "false",
                "volume" => {
                    s.volume = v
                        .parse()
                        .ok()
                        .filter(|x: &f64| (0.0..=crate::player::VOLUME_MAX).contains(x))
                        .unwrap_or(s.volume)
                }
                "muted" => s.muted = v == "true",
                "sub_scale" => {
                    s.sub_scale = v.parse().ok().filter(|x: &f64| (0.3..=3.0).contains(x)).unwrap_or(s.sub_scale)
                }
                "autoplay" => s.autoplay = v != "false",
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        format!(
            "theme={}\ncrash_reports={}\nvolume={:.0}\nmuted={}\nsub_scale={:.2}\nautoplay={}\n",
            self.theme.key(),
            self.crash_reports,
            self.volume,
            self.muted,
            self.sub_scale,
            self.autoplay
        )
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        let write = || -> std::io::Result<()> {
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let tmp = p.with_extension("tmp");
            std::fs::write(&tmp, self.serialize())?;
            std::fs::rename(tmp, &p)
        };
        if let Err(e) = write() {
            eprintln!("matinee: cannot save settings to {}: {e}", p.display());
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
            crash_reports: false,
            volume: 120.0,
            muted: true,
            sub_scale: 1.5,
            autoplay: false,
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
    }

    #[test]
    fn bad_lines_are_skipped() {
        let s = Settings::parse("theme=neon\nnonsense\nvolume=900\nsub_scale=abc\nmuted=true");
        assert_eq!(s.theme, Choice::System);
        assert_eq!(s.volume, 100.0);
        assert_eq!(s.sub_scale, 1.0);
        assert!(s.muted);
    }
}
