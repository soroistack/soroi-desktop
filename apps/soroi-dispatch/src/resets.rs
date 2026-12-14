//! Limit resets a login holds, the ones `/limit-reset` in Claude Code uses. Claude Code's own
//! `/usage` leaves them out, so Dispatch asks claude.ai with the login's token.

use std::path::Path;
use std::time::Duration;

use serde_json::Value;

use crate::accounts::Account;

const URL: &str = "https://api.anthropic.com/api/oauth/usage?cedar_ember=1&skip_spend=1";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resets {
    /// Resets you can use now.
    pub left: u32,
    /// When the first of them can no longer be used, in Unix seconds. 0: not known.
    pub use_by: i64,
    /// Every grant claude.ai lists, also the used ones, in its own order.
    pub grants: Vec<Grant>,
}

/// One gift of resets, like "One full limit reset (November 2026)".
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grant {
    pub label: String,
    pub left: u32,
    pub total: u32,
    /// The limits a reset refills: `five_hour`, `seven_day`, `seven_day_overage_included`.
    pub clears: Vec<String>,
    /// Unix seconds. 0: not known.
    pub starts_at: i64,
    pub ends_at: i64,
    pub usable_now: bool,
    /// Claude Code's "frees up only what Fable used this week": the weekly limit gets back only that model's use.
    pub gives_back_weekly: bool,
}

impl Grant {
    /// What one reset refills, in the words of the top bar: "5h and 7d limits".
    pub fn refills(&self) -> String {
        let five = self.clears.iter().any(|c| c == "five_hour");
        let seven = self.clears.iter().any(|c| c == "seven_day");
        let what = match (five, seven) {
            (true, true) => "5h and 7d limits",
            (true, false) => "5h limit",
            (false, true) => "7d limit",
            (false, false) => "limits",
        };
        if self.gives_back_weekly {
            format!("Refills the {what}. Of the 7d limit it frees only what that model used this week")
        } else {
            format!("Refills the {what}")
        }
    }
}

/// True when Claude Code has `/limit-reset` on for the login. claude.ai turns it on and off with
/// the `tengu_cedar_ember` feature, which Claude Code keeps in `.claude.json`. Without it the
/// command is "Unknown command", though claude.ai still lists the resets.
/// True when under 4 days are left to use a reset that ends at `ends_at`.
pub fn ends_soon(ends_at: i64, now: i64) -> bool {
    ends_at > 0 && (ends_at - now + 86_399) / 86_400 < 4
}

pub fn command_on(account: &Account, home: &Path) -> bool {
    let file = match &account.dir {
        Some(d) => d.join(".claude.json"),
        None => home.join(".claude.json"),
    };
    let Some(v) = std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else {
        return false;
    };
    let flag = v.get("cachedGrowthBookFeatures").and_then(|f| f.get("tengu_cedar_ember"));
    flag.and_then(|f| f.get("enabled")).and_then(Value::as_bool) == Some(true)
}

/// Asks claude.ai which resets the login holds. None when the login has no token file (macOS keeps
/// it in the Keychain), the token has run out, or the call fails. `version` is Claude Code's own
/// version: claude.ai offers resets only to a client that names itself as Claude Code.
pub fn fetch(account: &Account, home: &Path, version: &str, now: i64) -> Option<Resets> {
    let dir = account.dir.clone().unwrap_or_else(|| home.join(".claude"));
    let creds: Value = serde_json::from_str(&std::fs::read_to_string(dir.join(".credentials.json")).ok()?).ok()?;
    let oauth = creds.get("claudeAiOauth")?;
    let token = oauth.get("accessToken")?.as_str()?;
    // Claude Code refreshes the token when it runs. A run-out one would only get a 401.
    if oauth.get("expiresAt").and_then(Value::as_i64).is_some_and(|ms| ms / 1000 <= now) {
        return None;
    }
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(20))).build(),
    );
    let body = agent
        .get(URL)
        .header("Authorization", &format!("Bearer {token}"))
        .header("anthropic-beta", "oauth-2025-04-20")
        .header("User-Agent", &format!("claude-cli/{version} (external, cli)"))
        .call()
        .ok()?
        .body_mut()
        .read_to_string()
        .ok()?;
    parse(&serde_json::from_str(&body).ok()?)
}

/// Opens a terminal that runs `claude /limit-reset` for the login in `folder`, so Claude Code's own
/// picker uses the reset. Returns the terminal's name. `folder` should be one Claude Code already
/// trusts, else it asks about the folder first.
pub fn open_command(program: &str, account: &Account, folder: &Path) -> Result<String, String> {
    let mut env = String::new();
    if let Some(d) = &account.dir {
        env = format!("CLAUDE_CONFIG_DIR={} ", quote(&d.to_string_lossy()));
    }
    let line = format!("cd {} && {env}{} /limit-reset", quote(&folder.to_string_lossy()), quote(program));
    if cfg!(target_os = "macos") {
        let script = format!(
            "tell application \"Terminal\" to do script \"{}\"\ntell application \"Terminal\" to activate",
            line.replace('\\', "\\\\").replace('"', "\\\"")
        );
        return run("osascript", &["-e".into(), script]).map(|()| "Terminal".into());
    }
    // A plain `claude` login must not take Dispatch's own CLAUDE_CONFIG_DIR, if it has one.
    let shell = if account.dir.is_none() { format!("unset CLAUDE_CONFIG_DIR; {line}") } else { line };
    let sh = || vec!["sh".to_string(), "-c".to_string(), shell.clone()];
    for term in terminals() {
        let args: Vec<String> = match term.as_str() {
            "kitty" | "foot" | "xdg-terminal-exec" => sh(),
            "wezterm" => [vec!["start".into(), "--".into()], sh()].concat(),
            "gnome-terminal" => [vec!["--".into()], sh()].concat(),
            _ => [vec!["-e".into()], sh()].concat(),
        };
        if run(&term, &args).is_ok() {
            return Ok(term);
        }
    }
    Err(format!("No terminal found. Run this yourself: {}", shell.trim_start_matches("unset CLAUDE_CONFIG_DIR; ")))
}

/// `$TERMINAL` first, then common terminals.
fn terminals() -> Vec<String> {
    let mut v: Vec<String> = std::env::var("TERMINAL").ok().filter(|t| !t.trim().is_empty()).into_iter().collect();
    for t in
        ["xdg-terminal-exec", "kitty", "ghostty", "foot", "alacritty", "wezterm", "konsole", "gnome-terminal", "xterm"]
    {
        if !v.iter().any(|x| x == t) {
            v.push(t.to_string());
        }
    }
    v
}

fn run(program: &str, args: &[String]) -> Result<(), String> {
    std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Single quotes for sh.
fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn parse(v: &Value) -> Option<Resets> {
    let grants = v.get("cedar_ember")?.get("grants")?.as_array()?;
    let mut r = Resets::default();
    for g in grants {
        let num = |k: &str| g.get(k).and_then(Value::as_u64).unwrap_or(0) as u32;
        let time = |k: &str| g.get(k).and_then(Value::as_str).map_or(0, iso_time);
        let grant = Grant {
            label: g.get("label").and_then(Value::as_str).unwrap_or("Limit reset").to_string(),
            left: num("resets_left"),
            total: num("resets_total"),
            clears: g
                .get("clears")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default(),
            starts_at: time("starts_at"),
            ends_at: time("ends_at"),
            usable_now: g.get("usable_now").and_then(Value::as_bool) == Some(true),
            gives_back_weekly: g.get("gives_back_weekly").and_then(Value::as_bool) == Some(true),
        };
        if grant.usable_now && grant.left > 0 {
            r.left += grant.left;
            if grant.ends_at > 0 && (r.use_by == 0 || grant.ends_at < r.use_by) {
                r.use_by = grant.ends_at;
            }
        }
        r.grants.push(grant);
    }
    Some(r)
}

/// `2026-12-10T22:00:00+00:00` or `...Z` as Unix seconds. 0 when unreadable.
fn iso_time(s: &str) -> i64 {
    let num = |a: usize, b: usize| s.get(a..b).and_then(|x| x.parse::<i64>().ok());
    let (Some(y), Some(mo), Some(d), Some(h), Some(mi), Some(sec)) =
        (num(0, 4), num(5, 7), num(8, 10), num(11, 13), num(14, 16), num(17, 19))
    else {
        return 0;
    };
    // Days since 1970-01-01 (Howard Hinnant's days_from_civil).
    let y2 = if mo <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (if mo > 2 { mo - 3 } else { mo + 9 }) + 2) / 5 + d - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    let tail = s.get(19..).unwrap_or_default().trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let offset = match tail.as_bytes().first() {
        Some(b'+' | b'-') => {
            let sign = if tail.starts_with('-') { -1 } else { 1 };
            let oh = tail.get(1..3).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
            let om = tail.get(4..6).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
            sign * (oh * 3600 + om * 60)
        }
        _ => 0,
    };
    days * 86_400 + h * 3600 + mi * 60 + sec - offset
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_times() {
        assert_eq!(iso_time("1970-01-01T00:00:00Z"), 0);
        assert_eq!(iso_time("2026-12-10T22:00:00+00:00"), 1_796_940_000);
        assert_eq!(iso_time("2026-12-11T00:00:00.5+02:00"), 1_796_940_000);
        assert_eq!(iso_time("soon"), 0);
    }

    #[test]
    fn counts_usable_resets() {
        let v = serde_json::json!({"cedar_ember": {"grants": [
            {"resets_left": 1, "usable_now": true, "ends_at": "2027-03-09T07:59:00+00:00"},
            {"resets_left": 1, "usable_now": true, "ends_at": "2026-12-10T22:00:00+00:00"},
            {"resets_left": 0, "usable_now": false, "ends_at": "2026-11-01T00:00:00+00:00"},
            {"resets_left": 2, "usable_now": false, "ends_at": "2026-11-01T00:00:00+00:00"}
        ]}});
        let r = parse(&v).unwrap();
        assert_eq!((r.left, r.use_by, r.grants.len()), (2, 1_796_940_000, 4));
        assert_eq!(parse(&serde_json::json!({"cedar_ember": {"grants": []}})), Some(Resets::default()));
        assert_eq!(parse(&serde_json::json!({})), None);
    }

    #[test]
    fn reads_the_command_switch() {
        let dir = std::env::temp_dir().join(format!("dispatch-resets-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = Account {
            name: "x".into(),
            dir: Some(dir.clone()),
            email: String::new(),
            label: String::new(),
            plan: None,
        };
        let write = |v: serde_json::Value| std::fs::write(dir.join(".claude.json"), v.to_string()).unwrap();
        write(serde_json::json!({"cachedGrowthBookFeatures": {"tengu_cedar_ember": {"enabled": true}}}));
        assert!(command_on(&a, &dir));
        write(serde_json::json!({"cachedGrowthBookFeatures": {"other": true}}));
        assert!(!command_on(&a, &dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn quotes_for_sh() {
        assert_eq!(quote("/home/a b"), "'/home/a b'");
        assert_eq!(quote("it's"), "'it'\\''s'");
    }

    #[test]
    fn reads_a_grant() {
        let v = serde_json::json!({"cedar_ember": {"grants": [{
            "label": "New model launch: one Fable reset", "resets_total": 1, "resets_left": 1,
            "starts_at": "2026-11-09T18:00:00+00:00", "ends_at": "2027-03-09T07:59:00+00:00",
            "clears": ["five_hour", "seven_day_overage_included"], "usable_now": true, "gives_back_weekly": true
        }]}});
        let g = &parse(&v).unwrap().grants[0];
        assert_eq!((g.left, g.total, g.usable_now), (1, 1, true));
        assert_eq!(g.refills(), "Refills the 5h limit. Of the 7d limit it frees only what that model used this week");
    }
}
