use std::path::PathBuf;

use crate::theme::Choice;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Sends a report to Soroi Errors after a crash. Bug reports are always sent by hand.
    pub crash_reports: bool,
    /// The person's own client id from developer.spotify.com. Public: the PKCE sign-in has no secret.
    pub client_id: String,
    /// The person closed the guide, so the next start does not open it.
    pub skip_guide: bool,
    /// Runs Spotify's player on this computer while Jukebox is open.
    pub sound: bool,
    /// How that player evens out loud and quiet songs: auto, quiet, normal, loud or off.
    pub loudness: String,
    /// That player takes the sound card for itself.
    pub exclusive: bool,
    /// Its volume at the next start.
    pub volume: u8,
}

pub const LOUDNESS: [&str; 5] = ["auto", "quiet", "normal", "loud", "off"];

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Choice::System,
            crash_reports: true,
            client_id: String::new(),
            skip_guide: false,
            sound: false,
            loudness: "auto".into(),
            exclusive: false,
            volume: 40,
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("jukebox").join("settings"))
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
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let v = v.trim();
            match k.trim() {
                "theme" => s.theme = Choice::from_key(v).unwrap_or(s.theme),
                "crash_reports" => s.crash_reports = v != "false",
                "client_id" => s.client_id = v.into(),
                "skip_guide" => s.skip_guide = v == "true",
                "sound" => s.sound = v == "true",
                "loudness" if LOUDNESS.contains(&v) => s.loudness = v.into(),
                "exclusive" => s.exclusive = v == "true",
                "volume" => s.volume = v.parse().unwrap_or(s.volume).min(100),
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        format!(
            "theme={}\ncrash_reports={}\nclient_id={}\nskip_guide={}\nsound={}\nloudness={}\n\
             exclusive={}\nvolume={}\n",
            self.theme.key(),
            self.crash_reports,
            self.client_id,
            self.skip_guide,
            self.sound,
            self.loudness,
            self.exclusive,
            self.volume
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
            eprintln!("jukebox: cannot save settings to {}: {e}", p.display());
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
            client_id: "abc123".into(),
            skip_guide: true,
            sound: true,
            loudness: "quiet".into(),
            exclusive: true,
            volume: 72,
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
        assert_eq!(Settings::parse("theme=neon\nfoo=bar"), Settings::default());
    }
}
