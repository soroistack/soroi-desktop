use std::path::PathBuf;

use crate::format::expand;
use crate::theme::Choice;

/// The modes `claude --permission-mode` takes. The settings view steps through them.
pub const MODES: [&str; 6] = ["auto", "acceptEdits", "manual", "plan", "dontAsk", "bypassPermissions"];
/// Model aliases for `--model`. Empty: Claude Code's default. The file takes any model id.
pub const MODELS: [&str; 4] = ["", "opus", "sonnet", "haiku"];
/// Levels for `--effort`. Empty: the login's own default.
pub const EFFORTS: [&str; 6] = ["", "low", "medium", "high", "xhigh", "max"];
/// Days a card stays in Done before Dispatch cleans up after it. 0: never.
pub const CLEANUP_DAYS: [u32; 5] = [0, 1, 3, 7, 14];

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Sends a report to Soroi Errors after a crash. Bug reports are always sent by hand.
    pub crash_reports: bool,
    /// The folder every new task starts in. Empty: the home folder.
    pub folder: String,
    /// The login new tasks use, by account name. Empty: the first one found.
    pub account: String,
    /// `name:dir` pairs, comma separated. Empty: Dispatch finds the logins itself.
    pub accounts: String,
    /// `name:label` pairs, comma separated: the names you gave your logins, like `claude:Work`.
    pub names: String,
    /// Read from older settings files only. Picks `account` by its folder.
    pub config_dir: String,
    /// `--permission-mode`. `auto` works like Claude Code in auto mode.
    pub permission_mode: String,
    /// `--model`. Empty: Claude Code's own default.
    pub model: String,
    /// `--effort`. Empty: the login's own default.
    pub effort: String,
    /// The Claude Code program. Empty: `claude` on PATH.
    pub claude: String,
    /// Days a card stays in Done before its cleanup turn. 0: never.
    pub cleanup_days: u32,
    /// Marking a card done sets its Soroi Issues ticket to Done, through the login's Soroi connector.
    pub close_tickets: bool,
    /// The Done column shows the live graph instead of the done cards.
    pub done_graph: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Choice::System,
            crash_reports: true,
            folder: String::new(),
            account: String::new(),
            accounts: String::new(),
            names: String::new(),
            config_dir: String::new(),
            permission_mode: "auto".into(),
            model: String::new(),
            effort: String::new(),
            claude: String::new(),
            cleanup_days: 7,
            close_tickets: false,
            done_graph: false,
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
                "account" => s.account = v,
                "accounts" => s.accounts = v,
                "names" => s.names = v,
                "config_dir" => s.config_dir = v,
                "permission_mode" => s.permission_mode = v,
                "model" => s.model = v,
                "effort" => s.effort = v,
                "claude" => s.claude = v,
                "cleanup_days" => s.cleanup_days = v.parse().unwrap_or(s.cleanup_days),
                "crash_reports" => s.crash_reports = v.trim() != "false",
                "close_tickets" => s.close_tickets = v == "true",
                "done_graph" => s.done_graph = v == "true",
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        format!(
            "theme={}\ncrash_reports={}\nfolder={}\naccount={}\naccounts={}\nnames={}\npermission_mode={}\nmodel={}\neffort={}\nclaude={}\ncleanup_days={}\nclose_tickets={}\ndone_graph={}\n",
            self.theme.key(),
            self.crash_reports,
            self.folder,
            self.account,
            self.accounts,
            self.names,
            self.permission_mode,
            self.model,
            self.effort,
            self.claude,
            self.cleanup_days,
            self.close_tickets,
            self.done_graph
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
            soroi_desktop_report::capture(&e);
        }
    }

    pub fn program(&self) -> String {
        if self.claude.trim().is_empty() { "claude".into() } else { expand(&self.claude).display().to_string() }
    }

    pub fn folder_path(&self) -> PathBuf {
        if self.folder.trim().is_empty() { dirs::home_dir().unwrap_or_default() } else { expand(&self.folder) }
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
            folder: "~/Code".into(),
            account: "claudep".into(),
            accounts: "claude:, claudep:~/.claude-personal".into(),
            names: "claude:Work,claudep:Personal".into(),
            config_dir: String::new(),
            permission_mode: "acceptEdits".into(),
            model: "opus".into(),
            effort: "high".into(),
            claude: "~/.local/bin/claude".into(),
            cleanup_days: 3,
            close_tickets: true,
            done_graph: true,
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
        assert_eq!(Settings::parse("theme=neon\nfoo=bar"), Settings::default());
        assert_eq!(Settings::default().program(), "claude");
        assert_eq!(Settings::default().permission_mode, "auto");
        assert_eq!(Settings::parse("config_dir=~/.claude-x").config_dir, "~/.claude-x");
        assert_eq!(Settings::parse("cleanup_days=0").cleanup_days, 0);
        assert_eq!(Settings::parse("cleanup_days=x").cleanup_days, 7);
    }
}
