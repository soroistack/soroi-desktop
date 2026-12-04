use std::path::PathBuf;

use crate::theme::Choice;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// The Claude Code program. Empty: `claude` on PATH.
    pub claude: String,
    /// `--model`. Empty: Claude Code's own default.
    pub model: String,
    /// `--permission-mode`. Empty: Claude Code's own default.
    pub permission_mode: String,
    /// The folder a new task starts in when no task was made yet.
    pub folder: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Choice::System,
            claude: String::new(),
            model: String::new(),
            permission_mode: String::new(),
            folder: String::new(),
        }
    }
}

fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("soroi-dispatch").join("settings"))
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
            let v = v.trim().to_string();
            match k.trim() {
                "theme" => s.theme = Choice::from_key(&v).unwrap_or(s.theme),
                "claude" => s.claude = v,
                "model" => s.model = v,
                "permission_mode" => s.permission_mode = v,
                "folder" => s.folder = v,
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        format!(
            "theme={}\nclaude={}\nmodel={}\npermission_mode={}\nfolder={}\n",
            self.theme.key(),
            self.claude,
            self.model,
            self.permission_mode,
            self.folder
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
            eprintln!("soroi-dispatch: cannot save settings to {}: {e}", p.display());
        }
    }

    pub fn program(&self) -> String {
        if self.claude.trim().is_empty() {
            "claude".into()
        } else {
            crate::format::expand(&self.claude).display().to_string()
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
            claude: "~/.local/bin/claude".into(),
            model: "opus".into(),
            permission_mode: "acceptEdits".into(),
            folder: "~/Code".into(),
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
        assert_eq!(Settings::parse("theme=neon\nfoo=bar"), Settings::default());
        assert_eq!(Settings::default().program(), "claude");
    }
}
