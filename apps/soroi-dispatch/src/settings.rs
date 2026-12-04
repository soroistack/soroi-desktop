use std::path::PathBuf;

use crate::format::expand;
use crate::theme::Choice;

/// The modes `claude --permission-mode` takes. The settings view steps through them.
pub const MODES: [&str; 6] = ["auto", "acceptEdits", "manual", "plan", "dontAsk", "bypassPermissions"];

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// The folder every new task starts in. Empty: the home folder.
    pub folder: String,
    /// `CLAUDE_CONFIG_DIR` for Claude Code: which login, settings and sessions it uses.
    /// Empty: the variable Dispatch got, else Claude Code's own default (~/.claude).
    pub config_dir: String,
    /// `--permission-mode`. `auto` works like Claude Code in auto mode.
    pub permission_mode: String,
    /// `--model`. Empty: Claude Code's own default.
    pub model: String,
    /// The Claude Code program. Empty: `claude` on PATH.
    pub claude: String,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Choice::System,
            folder: String::new(),
            config_dir: String::new(),
            permission_mode: "auto".into(),
            model: String::new(),
            claude: String::new(),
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
                "folder" => s.folder = v,
                "config_dir" => s.config_dir = v,
                "permission_mode" => s.permission_mode = v,
                "model" => s.model = v,
                "claude" => s.claude = v,
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        format!(
            "theme={}\nfolder={}\nconfig_dir={}\npermission_mode={}\nmodel={}\nclaude={}\n",
            self.theme.key(),
            self.folder,
            self.config_dir,
            self.permission_mode,
            self.model,
            self.claude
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
        if self.claude.trim().is_empty() { "claude".into() } else { expand(&self.claude).display().to_string() }
    }

    pub fn folder_path(&self) -> PathBuf {
        if self.folder.trim().is_empty() { dirs::home_dir().unwrap_or_default() } else { expand(&self.folder) }
    }

    pub fn config_path(&self) -> Option<PathBuf> {
        (!self.config_dir.trim().is_empty()).then(|| expand(&self.config_dir))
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
            folder: "~/Code".into(),
            config_dir: "~/.claude-personal".into(),
            permission_mode: "acceptEdits".into(),
            model: "opus".into(),
            claude: "~/.local/bin/claude".into(),
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
        assert_eq!(Settings::parse("theme=neon\nfoo=bar"), Settings::default());
        assert_eq!(Settings::default().program(), "claude");
        assert_eq!(Settings::default().permission_mode, "auto");
        assert_eq!(Settings::default().config_path(), None);
    }
}
