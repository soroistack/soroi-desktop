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

fn parse(v: &Value) -> Option<Resets> {
    let grants = v.get("cedar_ember")?.get("grants")?.as_array()?;
    let mut r = Resets::default();
    for g in grants.iter().filter(|g| g.get("usable_now").and_then(Value::as_bool) == Some(true)) {
        let left = g.get("resets_left").and_then(Value::as_u64).unwrap_or(0) as u32;
        if left == 0 {
            continue;
        }
        r.left += left;
        let end = g.get("ends_at").and_then(Value::as_str).map_or(0, iso_time);
        if end > 0 && (r.use_by == 0 || end < r.use_by) {
            r.use_by = end;
        }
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
        assert_eq!(parse(&v), Some(Resets { left: 2, use_by: 1_796_940_000 }));
        assert_eq!(parse(&serde_json::json!({"cedar_ember": {"grants": []}})), Some(Resets::default()));
        assert_eq!(parse(&serde_json::json!({})), None);
    }
}
