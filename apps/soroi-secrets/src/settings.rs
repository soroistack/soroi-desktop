//! ~/.config/soroi-secrets/settings, `key=value` lines. Commands allowed for `run` live in
//! `run-allowed` next to it, one JSON object per line.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::theme::Choice;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub theme: Choice,
    /// Sends a report to Soroi Errors after a crash. Bug reports are always sent by hand.
    pub crash_reports: bool,
    /// Locks after this many idle minutes. 0 never locks on its own.
    pub lock_minutes: u32,
    /// Clears a copied value from the clipboard after this many seconds.
    pub clear_clipboard_secs: u32,
    pub backups: bool,
    pub backup_dir: PathBuf,
}

pub fn config_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("SOROI_SECRETS_CONFIG") {
        return PathBuf::from(dir);
    }
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("soroi-secrets")
}

pub fn default_backup_dir() -> PathBuf {
    crate::store::Store::default_dir().join("backups")
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Choice::System,
            crash_reports: true,
            lock_minutes: 10,
            clear_clipboard_secs: 30,
            backups: true,
            backup_dir: default_backup_dir(),
        }
    }
}

impl Settings {
    pub fn load() -> Settings {
        Settings::parse(&std::fs::read_to_string(config_dir().join("settings")).unwrap_or_default())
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
                "lock_minutes" => s.lock_minutes = v.parse().unwrap_or(s.lock_minutes),
                "clear_clipboard_secs" => {
                    s.clear_clipboard_secs = v.parse().unwrap_or(s.clear_clipboard_secs)
                }
                "backups" => s.backups = v != "off",
                "backup_dir" if !v.is_empty() => s.backup_dir = PathBuf::from(v),
                "crash_reports" => s.crash_reports = v.trim() != "false",
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        format!(
            "theme={}\ncrash_reports={}\nlock_minutes={}\nclear_clipboard_secs={}\nbackups={}\nbackup_dir={}\n",
            self.theme.key(),
            self.crash_reports,
            self.lock_minutes,
            self.clear_clipboard_secs,
            if self.backups { "on" } else { "off" },
            self.backup_dir.display()
        )
    }

    pub fn save(&self) {
        let p = config_dir().join("settings");
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(config_dir())?;
            std::fs::write(&p, self.serialize())
        };
        if let Err(e) = write() {
            eprintln!(
                "soroi-secrets: cannot save settings to {}: {e}",
                p.display()
            );
            soroi_desktop_report::capture(&e);
        }
    }
}

/// "Always allow this command here" for `soroi-secrets run`. The references are part of the
/// rule, so a changed `.env` that asks for more secrets needs a new approval.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RunRule {
    pub cwd: String,
    pub command: Vec<String>,
    pub refs: Vec<String>,
}

fn rules_path() -> PathBuf {
    config_dir().join("run-allowed")
}

pub fn run_rules() -> Vec<RunRule> {
    std::fs::read_to_string(rules_path())
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

impl RunRule {
    /// The same folder, command and set of references. Their order does not matter.
    fn same(&self, other: &RunRule) -> bool {
        let sorted = |r: &RunRule| {
            let mut v = r.refs.clone();
            v.sort();
            v
        };
        self.cwd == other.cwd && self.command == other.command && sorted(self) == sorted(other)
    }
}

pub fn run_allowed(rule: &RunRule) -> bool {
    run_rules().iter().any(|r| r.same(rule))
}

pub fn save_run_rules(rules: &[RunRule]) -> Result<(), String> {
    let text: String = rules
        .iter()
        .filter_map(|r| serde_json::to_string(r).ok())
        .map(|l| l + "\n")
        .collect();
    crate::store::write_private(&rules_path(), text.as_bytes())
}

pub fn allow_run(rule: RunRule) -> Result<(), String> {
    let mut rules = run_rules();
    if !rules.iter().any(|r| r.same(&rule)) {
        rules.push(rule);
    }
    save_run_rules(&rules)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::Palette;

    #[test]
    fn run_rules_ignore_reference_order() {
        let rule = |refs: [&str; 2]| RunRule {
            cwd: "/p".into(),
            command: vec!["npm".into()],
            refs: refs.map(String::from).to_vec(),
        };
        assert!(
            rule(["secret://a/b", "secret://a/c"]).same(&rule(["secret://a/c", "secret://a/b"]))
        );
        assert!(
            !rule(["secret://a/b", "secret://a/c"]).same(&rule(["secret://a/b", "secret://a/d"]))
        );
    }

    #[test]
    fn settings_round_trip() {
        let s = Settings {
            theme: Choice::Fixed(Palette::Nord), crash_reports: false,
            lock_minutes: 0,
            clear_clipboard_secs: 45,
            backups: false,
            backup_dir: "/tmp/b".into(),
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
        assert_eq!(
            Settings::parse("theme=neon\nlock_minutes=x\nnonsense"),
            Settings::default()
        );
    }
}
