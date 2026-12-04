//! Claude Code logins. Each one is a `CLAUDE_CONFIG_DIR`, or none for plain `claude`.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::format::expand;

#[derive(Clone, Debug, PartialEq)]
pub struct Account {
    pub name: String,
    /// `CLAUDE_CONFIG_DIR`. None: plain `claude`, which reads `~/.claude.json` and `~/.claude/`.
    pub dir: Option<PathBuf>,
    /// The login's e-mail, from Claude Code's own config. Empty when it is not logged in.
    pub email: String,
    /// `effortLevel` from the login's settings.json. Empty: Claude Code's default.
    pub effort: String,
}

impl Account {
    fn new(name: &str, dir: Option<PathBuf>, home: &Path) -> Account {
        let email = email(dir.as_deref(), home);
        let settings = dir.clone().unwrap_or_else(|| home.join(".claude")).join("settings.json");
        let v: Value =
            std::fs::read_to_string(settings).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let effort = v.get("effortLevel").and_then(Value::as_str).unwrap_or_default().to_string();
        Account { name: name.to_string(), dir, email, effort }
    }

    /// Where Claude Code keeps this login's sessions.
    pub fn projects(&self, home: &Path) -> PathBuf {
        self.dir.clone().unwrap_or_else(|| home.join(".claude")).join("projects")
    }
}

fn email(dir: Option<&Path>, home: &Path) -> String {
    let file = match dir {
        Some(d) => d.join(".claude.json"),
        None => home.join(".claude.json"),
    };
    let Ok(text) = std::fs::read_to_string(file) else { return String::new() };
    let v: Value = serde_json::from_str(&text).unwrap_or_default();
    v.pointer("/oauthAccount/emailAddress").and_then(Value::as_str).unwrap_or_default().to_string()
}

fn same(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y)
}

/// The logins from the `accounts` setting (`name:dir` pairs, comma separated, empty dir for plain
/// `claude`). Without it: plain `claude`, shell aliases that set `CLAUDE_CONFIG_DIR`, and other
/// `~/.claude-*` folders with a login.
pub fn find(setting: &str, home: &Path) -> Vec<Account> {
    if !setting.trim().is_empty() {
        return setting
            .split(',')
            .filter_map(|p| {
                let (name, dir) = p.split_once(':').unwrap_or((p, ""));
                let name = name.trim();
                let dir = dir.trim();
                (!name.is_empty()).then(|| Account::new(name, (!dir.is_empty()).then(|| expand(dir)), home))
            })
            .collect();
    }
    let mut out = vec![Account::new("claude", None, home)];
    let add = |name: &str, dir: PathBuf, out: &mut Vec<Account>| {
        if !out.iter().any(|a| a.dir.as_deref().is_some_and(|d| same(d, &dir)) || a.name == name) {
            out.push(Account::new(name, Some(dir), home));
        }
    };
    for f in [".bash_aliases", ".bashrc", ".zshrc", ".zsh_aliases", ".config/fish/config.fish"] {
        let text = std::fs::read_to_string(home.join(f)).unwrap_or_default();
        for (name, dir) in aliases(&text, home) {
            add(&name, dir, &mut out);
        }
    }
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(home)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let n = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            n.starts_with(".claude-") && p.join(".claude.json").is_file()
        })
        .collect();
    dirs.sort();
    for d in dirs {
        let name = d.file_name().and_then(|n| n.to_str()).unwrap_or_default().trim_start_matches('.').to_string();
        add(&name, d, &mut out);
    }
    out
}

/// `alias claudep='CLAUDE_CONFIG_DIR=$HOME/.claude-personal claude'` gives ("claudep", ~/.claude-personal).
fn aliases(text: &str, home: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("alias ") else { continue };
        let (name, body) = rest.split_once(['=', ' ']).unwrap_or((rest, ""));
        let body = body.trim().trim_matches(['\'', '"']);
        let Some(at) = body.find("CLAUDE_CONFIG_DIR=") else { continue };
        let value = body[at + "CLAUDE_CONFIG_DIR=".len()..].split_whitespace().next().unwrap_or_default();
        if !body.split_whitespace().any(|w| w == "claude" || w.ends_with("/claude")) {
            continue;
        }
        let value = value.trim_matches(['\'', '"']);
        let home_s = home.display().to_string();
        let dir = value.replace("${HOME}", &home_s).replace("$HOME", &home_s);
        out.push((name.trim().to_string(), expand(&dir)));
    }
    out
}

/// Makes a session readable by another login, so `--resume` works there. Copies the session file
/// when the two logins keep sessions apart. Returns false when the file is gone.
pub fn carry_session(session: &str, from: &Account, to: &Account, home: &Path) -> bool {
    let file = format!("{session}.jsonl");
    let (src, dst) = (from.projects(home), to.projects(home));
    let found =
        std::fs::read_dir(&src).into_iter().flatten().flatten().map(|e| e.path().join(&file)).find(|p| p.is_file());
    let Some(found) = found else {
        let there = std::fs::read_dir(&dst).into_iter().flatten().flatten().any(|e| e.path().join(&file).is_file());
        return there;
    };
    let folder = found.parent().and_then(Path::file_name).map(PathBuf::from).unwrap_or_default();
    let target = dst.join(folder).join(&file);
    if target.is_file() || same(&src, &dst) {
        return true;
    }
    target.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::copy(&found, &target).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_aliases() {
        let home = Path::new("/home/u");
        let text = "alias ll='ls -la'\nalias claudep='CLAUDE_CONFIG_DIR=$HOME/.claude-personal claude'\n\
                    alias cw=\"CLAUDE_CONFIG_DIR=~/.claude-work claude --verbose\"\nalias x='CLAUDE_CONFIG_DIR=/a other'";
        assert_eq!(
            aliases(text, home),
            vec![
                ("claudep".into(), PathBuf::from("/home/u/.claude-personal")),
                ("cw".into(), expand("~/.claude-work")),
            ]
        );
    }

    #[test]
    fn reads_the_setting() {
        let home = Path::new("/nowhere");
        let a = find("work:, me:/x/.claude-me", home);
        assert_eq!(a.len(), 2);
        assert_eq!((a[0].name.as_str(), a[0].dir.clone()), ("work", None));
        assert_eq!((a[1].name.as_str(), a[1].dir.clone()), ("me", Some(PathBuf::from("/x/.claude-me"))));
    }

    #[test]
    fn carries_a_session() {
        let root = std::env::temp_dir().join(format!("dispatch-carry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let a = Account { name: "a".into(), dir: Some(root.join("a")), email: String::new(), effort: String::new() };
        let b = Account { name: "b".into(), dir: Some(root.join("b")), email: String::new(), effort: String::new() };
        std::fs::create_dir_all(root.join("a/projects/-x")).unwrap();
        std::fs::write(root.join("a/projects/-x/s1.jsonl"), "{}").unwrap();
        assert!(carry_session("s1", &a, &b, &root));
        assert!(root.join("b/projects/-x/s1.jsonl").is_file());
        assert!(!carry_session("s2", &a, &b, &root));
        let _ = std::fs::remove_dir_all(&root);
    }
}
