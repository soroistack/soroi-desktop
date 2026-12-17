//! Claude Code logins. Each one is a `CLAUDE_CONFIG_DIR`, or none for plain `claude`.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::format::expand;

#[derive(Clone, Debug, PartialEq)]
pub struct Account {
    pub name: String,
    /// `CLAUDE_CONFIG_DIR`. None: plain `claude`, which reads `~/.claude.json` and `~/.claude/`.
    pub dir: Option<PathBuf>,
    /// The login's e-mail, from Claude Code's own config. Empty when it is not logged in.
    pub email: String,
    /// The name you gave the login in Settings, like "Work". Empty: `name`.
    pub label: String,
    /// The login's plan and its price in US dollars a month, like ("Max 5x", 100.0). None: not
    /// logged in, or a plan with no list price (Team, Enterprise).
    pub plan: Option<(&'static str, f64)>,
}

impl Account {
    fn new(name: &str, dir: Option<PathBuf>, home: &Path) -> Account {
        let c = config(dir.as_deref(), home);
        let email = c.pointer("/oauthAccount/emailAddress").and_then(Value::as_str).unwrap_or_default().to_string();
        Account { name: name.to_string(), dir, email, label: String::new(), plan: plan(&c) }
    }

    /// The login's own effort for a model, from its settings.json. Read on each call, so a
    /// change there counts at once. Empty: Claude Code's default.
    pub fn effort(&self, model: &str) -> String {
        let home = dirs::home_dir().unwrap_or_default();
        let file = self.dir.clone().unwrap_or_else(|| home.join(".claude")).join("settings.json");
        let v: Value =
            std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        effort_in(&v, model)
    }

    /// The name to show: your own name for the login, else the alias or folder name.
    pub fn shown(&self) -> &str {
        if self.label.is_empty() { &self.name } else { &self.label }
    }

    /// The login's "Enabled by default" for Claude in Chrome (`/chrome` in Claude Code). Read on
    /// each turn, so a change there counts at once. `claude -p` ignores it without `--chrome`.
    pub fn chrome(&self) -> bool {
        let home = dirs::home_dir().unwrap_or_default();
        config(self.dir.as_deref(), &home).get("claudeInChromeDefaultEnabled").and_then(Value::as_bool) == Some(true)
    }

    /// Where Claude Code keeps this login's sessions.
    pub fn projects(&self, home: &Path) -> PathBuf {
        self.dir.clone().unwrap_or_else(|| home.join(".claude")).join("projects")
    }

    /// The transcript of a session of this login, in any project folder.
    pub fn session_file(&self, session: &str, home: &Path) -> Option<PathBuf> {
        let file = format!("{session}.jsonl");
        std::fs::read_dir(self.projects(home)).ok()?.flatten().map(|e| e.path().join(&file)).find(|p| p.is_file())
    }
}

/// Tokens in the session's context after its last main reply, read from the end of its file.
/// Runs `claude auth login` for the login. Claude Code opens the browser and waits for the sign-in
/// there. Stops it after 10 minutes. Returns the last line of its output on failure.
pub fn sign_in(program: &str, account: &Account, home: &Path) -> Result<(), String> {
    let mut cmd = Command::new(program);
    match &account.dir {
        Some(d) => cmd.env("CLAUDE_CONFIG_DIR", d),
        None => cmd.env_remove("CLAUDE_CONFIG_DIR"),
    };
    let mut child = cmd
        .args(["auth", "login"])
        .current_dir(home)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_remove("CLAUDECODE")
        .env_remove("CLAUDE_CODE_ENTRYPOINT")
        .spawn()
        .map_err(|e| e.to_string())?;
    let start = Instant::now();
    while child.try_wait().map_err(|e| e.to_string())?.is_none() {
        if start.elapsed() > Duration::from_secs(600) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("no sign-in in 10 minutes".into());
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    Err(text.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("claude auth login failed").to_string())
}

pub fn last_context(file: &Path) -> Option<u64> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(file).ok()?;
    let len = f.metadata().ok()?.len();
    let start = len.saturating_sub(2 << 20);
    f.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    text.lines().rev().filter(|l| l.contains("\"usage\"")).find_map(|l| {
        let v: Value = serde_json::from_str(l).ok()?;
        let main =
            v.get("type")?.as_str()? == "assistant" && v.get("isSidechain").and_then(Value::as_bool) != Some(true);
        let u = v.pointer("/message/usage").filter(|_| main)?;
        let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or_default();
        Some(n("input_tokens") + n("cache_read_input_tokens") + n("cache_creation_input_tokens")).filter(|&n| n > 0)
    })
}

/// Claude Code's own config of the login: `.claude.json` in its folder, or `~/.claude.json`.
fn config(dir: Option<&Path>, home: &Path) -> Value {
    let file = match dir {
        Some(d) => d.join(".claude.json"),
        None => home.join(".claude.json"),
    };
    std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Claude Code keeps effort per model in `modelSettings.<model id>.effortLevel`, and the old
/// single `effortLevel` at the top level.
fn effort_in(settings: &Value, model: &str) -> String {
    let id = model.split('[').next().unwrap_or(model).trim();
    let own = settings.get("modelSettings").and_then(|m| m.get(id)).and_then(|m| m.get("effortLevel"));
    own.or_else(|| settings.get("effortLevel")).and_then(Value::as_str).unwrap_or_default().to_string()
}

/// The plan from Claude Code's cached account info. The `.credentials.json` copy can be stale.
fn plan(config: &Value) -> Option<(&'static str, f64)> {
    let a = config.get("oauthAccount")?;
    let s = |k: &str| a.get(k).and_then(Value::as_str).unwrap_or_default();
    match (s("organizationRateLimitTier"), s("organizationType")) {
        (t, _) if t.ends_with("max_20x") => Some(("Max 20x", 200.0)),
        (t, _) if t.ends_with("max_5x") => Some(("Max 5x", 100.0)),
        (_, "claude_pro") => Some(("Pro", 20.0)),
        _ => None,
    }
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

/// Puts the names from the `names` setting (`claude:Work,claudep:Personal`) on the logins.
/// Tasks keep the login's own name, so a new name changes only what you see.
pub fn apply_names(accounts: &mut [Account], setting: &str) {
    for a in accounts.iter_mut() {
        a.label = setting
            .split(',')
            .filter_map(|p| p.split_once(':'))
            .find(|(n, _)| n.trim() == a.name)
            .map(|(_, l)| l.trim().to_string())
            .unwrap_or_default();
    }
}

/// The `names` setting for these logins: `name:label` for each login with a name of its own.
pub fn names_setting(accounts: &[Account]) -> String {
    let clean = |s: &str| s.replace([',', ':'], " ").trim().to_string();
    accounts
        .iter()
        .filter(|a| !a.label.trim().is_empty() && a.label.trim() != a.name)
        .map(|a| format!("{}:{}", a.name, clean(&a.label)))
        .collect::<Vec<_>>()
        .join(",")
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
    let Some(found) = from.session_file(session, home) else {
        return to.session_file(session, home).is_some();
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
    fn reads_effort_per_model() {
        let v: Value = serde_json::from_str(
            r#"{"effortLevel":"low","modelSettings":{"claude-opus-5-5":{"effortLevel":"high"},"claude-opus-5":{"effortLevel":"xhigh"}}}"#,
        )
        .unwrap();
        assert_eq!(effort_in(&v, "claude-opus-5-5"), "high");
        assert_eq!(effort_in(&v, "claude-opus-5-5[1m]"), "high");
        assert_eq!(effort_in(&v, "claude-opus-5"), "xhigh");
        assert_eq!(effort_in(&v, "claude-haiku-5-5"), "low");
        assert_eq!(effort_in(&Value::Null, "claude-opus-5-5"), "");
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
    fn names_logins() {
        let mut a = find("claude:, claudep:/x", Path::new("/nowhere"));
        apply_names(&mut a, "claudep:Personal, other:X");
        assert_eq!((a[0].shown(), a[1].shown()), ("claude", "Personal"));
        a[0].label = "Work, main".into();
        assert_eq!(names_setting(&a), "claude:Work  main,claudep:Personal");
    }

    #[test]
    fn carries_a_session() {
        let root = std::env::temp_dir().join(format!("dispatch-carry-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let a = Account::new("a", Some(root.join("a")), &root);
        let b = Account::new("b", Some(root.join("b")), &root);
        std::fs::create_dir_all(root.join("a/projects/-x")).unwrap();
        std::fs::write(root.join("a/projects/-x/s1.jsonl"), "{}").unwrap();
        assert!(carry_session("s1", &a, &b, &root));
        assert!(root.join("b/projects/-x/s1.jsonl").is_file());
        assert!(!carry_session("s2", &a, &b, &root));
        let _ = std::fs::remove_dir_all(&root);
    }
}
