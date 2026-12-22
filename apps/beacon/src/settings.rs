use std::path::PathBuf;

use crate::features::emoji::TONES;
use crate::theme::Choice;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Sends a report to Soroi Errors after a crash. Bug reports are always sent by hand.
    pub crash_reports: bool,
    /// An index into `TONES`.
    pub emoji_tone: usize,
    pub claude: Claude,
}

/// How Beacon runs Claude Code. The defaults answer fast and cannot change files.
#[derive(Clone, Debug, PartialEq)]
pub struct Claude {
    pub binary: String,
    pub model: String,
    pub effort: String,
    /// Empty means $CLAUDE_CONFIG_DIR, or Claude's own default.
    pub config_dir: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Choice::System,
            crash_reports: true,
            emoji_tone: 0,
            claude: Claude {
                binary: "claude".into(),
                model: "haiku".into(),
                effort: "low".into(),
                config_dir: String::new(),
            },
        }
    }
}

pub fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("beacon").join("settings"))
}

impl Settings {
    pub fn load() -> Settings {
        let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        Settings::parse(&text)
    }

    /// Unknown keys and bad lines are skipped.
    fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let v = v.trim().to_string();
            match k.trim() {
                "theme" => s.theme = Choice::from_key(&v).unwrap_or(s.theme),
                "claude_binary" if !v.is_empty() => s.claude.binary = v,
                "claude_model" if !v.is_empty() => s.claude.model = v,
                "claude_effort" if !v.is_empty() => s.claude.effort = v,
                "claude_config_dir" => s.claude.config_dir = v,
                "emoji_tone" => s.emoji_tone = TONES.iter().position(|(key, ..)| *key == v).unwrap_or(0),
                "crash_reports" => s.crash_reports = v.trim() != "false",
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        let c = &self.claude;
        format!(
            "theme={}\ncrash_reports={}\nemoji_tone={}\nclaude_binary={}\nclaude_model={}\nclaude_effort={}\nclaude_config_dir={}\n",
            self.theme.key(),
            self.crash_reports,
            TONES[self.emoji_tone].0,
            c.binary,
            c.model,
            c.effort,
            c.config_dir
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
            eprintln!("beacon: cannot save settings to {}: {e}", p.display());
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
        let mut s = Settings { theme: Choice::Fixed(Palette::Nord), emoji_tone: 3, ..Settings::default() };
        s.claude.model = "sonnet".into();
        s.claude.config_dir = "~/.claude-personal".into();
        assert_eq!(Settings::parse(&s.serialize()), s);
    }

    #[test]
    fn bad_lines_keep_defaults() {
        let s = Settings::parse("theme=neon\nclaude_model=\nnonsense\nfoo=bar");
        assert_eq!(s, Settings::default());
    }
}
