use std::path::PathBuf;

use eframe::egui::Color32;

use crate::theme::{Choice, Theme};

/// Calendar colors are theme tokens, so every palette gives them its own shade.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hue {
    Iris,
    Foam,
    Love,
    Gold,
    Rose,
    Pine,
}

impl Hue {
    pub const ALL: [Hue; 6] = [
        Hue::Iris,
        Hue::Foam,
        Hue::Gold,
        Hue::Love,
        Hue::Rose,
        Hue::Pine,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Hue::Iris => "iris",
            Hue::Foam => "foam",
            Hue::Love => "love",
            Hue::Gold => "gold",
            Hue::Rose => "rose",
            Hue::Pine => "pine",
        }
    }

    fn from_key(s: &str) -> Option<Hue> {
        Hue::ALL.into_iter().find(|h| h.key() == s)
    }

    pub fn color(self, t: &Theme) -> Color32 {
        match self {
            Hue::Iris => t.iris,
            Hue::Foam => t.foam,
            Hue::Love => t.love,
            Hue::Gold => t.gold,
            Hue::Rose => t.rose,
            Hue::Pine => t.readable(t.pine, t.surface),
        }
    }

    pub fn next(self) -> Hue {
        let i = Hue::ALL.iter().position(|h| *h == self).unwrap_or(0);
        Hue::ALL[(i + 1) % Hue::ALL.len()]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Calendar {
    /// Empty until the first sync names it from the feed.
    pub name: String,
    pub url: String,
    pub hue: Hue,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Sends a report to Soroi Errors after a crash. Bug reports are always sent by hand.
    pub crash_reports: bool,
    pub week_numbers: bool,
    pub calendars: Vec<Calendar>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Choice::System,
            crash_reports: true,
            week_numbers: true,
            calendars: Vec::new(),
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("dayglass").join("settings"))
}

impl Settings {
    /// Every saved setup gets the built-in calendar, so events can be added without a feed.
    /// Pages with a date get their own calendar once Notes is in use.
    pub fn load() -> Settings {
        let text = path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .unwrap_or_default();
        let mut s = Settings::parse(&text);
        if !s.calendars.iter().any(|c| crate::local::is_local(&c.url)) {
            let hue = s.free_hue();
            s.calendars.insert(
                0,
                Calendar {
                    name: crate::local::NAME.into(),
                    url: crate::local::URL.into(),
                    hue,
                    on: true,
                },
            );
        }
        let has_notes = s.calendars.iter().any(|c| crate::notes::is_notes(&c.url));
        if !has_notes && crate::notes::in_use() {
            let hue = s.free_hue();
            s.calendars.insert(
                1.min(s.calendars.len()),
                Calendar {
                    name: crate::notes::NAME.into(),
                    url: crate::notes::URL.into(),
                    hue,
                    on: true,
                },
            );
        }
        s
    }

    /// One `calendar=<color> <on|off> <url> <name>` line per calendar. Unknown keys are skipped.
    fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let v = v.trim();
            match k.trim() {
                "theme" => s.theme = Choice::from_key(v).unwrap_or(s.theme),
                "week_numbers" => s.week_numbers = v == "true",
                "calendar" => {
                    let mut f = v.splitn(4, ' ');
                    let (Some(hue), Some(on), Some(url)) = (f.next(), f.next(), f.next()) else {
                        continue;
                    };
                    s.calendars.push(Calendar {
                        name: f.next().unwrap_or("").trim().to_string(),
                        url: url.to_string(),
                        hue: Hue::from_key(hue).unwrap_or(Hue::Iris),
                        on: on != "off",
                    });
                }
                "crash_reports" => s.crash_reports = v.trim() != "false",
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        let mut out = format!(
            "theme={}\ncrash_reports={}\nweek_numbers={}\n",
            self.theme.key(),
            self.crash_reports,
            self.week_numbers
        );
        for c in &self.calendars {
            let on = if c.on { "on" } else { "off" };
            out.push_str(&format!(
                "calendar={} {on} {} {}\n",
                c.hue.key(),
                c.url,
                c.name.replace('\n', " ")
            ));
        }
        out
    }

    /// The file holds secret calendar links, so only the owner can read it.
    pub fn save(&self) {
        let Some(p) = path() else { return };
        let write = || -> std::io::Result<()> {
            use std::io::Write;
            #[cfg(unix)]
            use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let mut o = std::fs::OpenOptions::new();
            o.write(true).create(true).truncate(true);
            #[cfg(unix)]
            o.mode(0o600);
            let mut f = o.open(&p)?;
            #[cfg(unix)]
            f.set_permissions(std::fs::Permissions::from_mode(0o600))?;
            f.write_all(self.serialize().as_bytes())
        };
        if let Err(e) = write() {
            eprintln!("dayglass: cannot save settings to {}: {e}", p.display());
            soroi_desktop_report::capture(&e);
        }
    }

    /// The next color that no calendar uses yet.
    pub fn free_hue(&self) -> Hue {
        Hue::ALL
            .into_iter()
            .find(|h| self.calendars.iter().all(|c| c.hue != *h))
            .unwrap_or(Hue::Iris)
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
            week_numbers: false,
            calendars: vec![
                Calendar {
                    name: "Work stuff".into(),
                    url: "https://example.com/a.ics".into(),
                    hue: Hue::Foam,
                    on: true,
                },
                Calendar {
                    name: String::new(),
                    url: "webcal://x/y".into(),
                    hue: Hue::Love,
                    on: false,
                },
            ],
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
    }

    #[test]
    fn bad_lines_are_skipped() {
        let s = Settings::parse("theme=neon\ncalendar=iris\nnonsense\ncalendar=teal on https://a");
        assert_eq!(s.theme, Choice::System);
        assert_eq!(s.calendars.len(), 1);
        assert_eq!(s.calendars[0].hue, Hue::Iris);
    }
}
