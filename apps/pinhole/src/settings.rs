use std::path::PathBuf;

use crate::export::{Format, Recipe};
use crate::theme::Choice;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Sends a report to Soroi Errors after a crash. Bug reports are always sent by hand.
    pub crash_reports: bool,
    pub strip: bool,
    pub details: bool,
    /// Seconds per image in the slideshow.
    pub slide: u32,
    /// The last choices in the optimize dialog.
    pub export: Recipe,
}

pub const SLIDE_CHOICES: [u32; 5] = [2, 4, 8, 15, 30];

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Choice::System,
            crash_reports: true,
            strip: true,
            details: false,
            slide: 4,
            export: Recipe::default(),
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("pinhole").join("settings"))
}

impl Settings {
    pub fn load() -> Settings {
        path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .map(|t| Settings::parse(&t))
            .unwrap_or_default()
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
                "strip" => s.strip = v != "false",
                "details" => s.details = v == "true",
                "slide" => s.slide = v.parse().ok().filter(|n| *n > 0).unwrap_or(s.slide),
                "crash_reports" => s.crash_reports = v.trim() != "false",
                "export_format" => s.export.format = Format::from_key(v).unwrap_or(s.export.format),
                "export_quality" => {
                    s.export.quality = v
                        .parse()
                        .ok()
                        .filter(|q| (1..=100).contains(q))
                        .unwrap_or(s.export.quality)
                }
                "export_size" => s.export.max_side = v.parse().unwrap_or(s.export.max_side),
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        format!(
            "theme={}\ncrash_reports={}\nstrip={}\ndetails={}\nslide={}\nexport_format={}\nexport_quality={}\nexport_size={}\n",
            self.theme.key(),
            self.crash_reports,
            self.strip,
            self.details,
            self.slide,
            self.export.format.key(),
            self.export.quality,
            self.export.max_side,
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
            eprintln!("pinhole: cannot save settings to {}: {e}", p.display());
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
            strip: false,
            details: true,
            slide: 8,
            export: Recipe { format: Format::Webp, quality: 70, max_side: 1920 },
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
    }

    #[test]
    fn bad_lines_are_skipped() {
        let s = Settings::parse("theme=neon\nnonsense\nslide=0\nslide=abc\ndetails=true");
        assert_eq!(s.theme, Choice::System);
        assert_eq!(s.slide, 4);
        assert!(s.details);
    }
}
