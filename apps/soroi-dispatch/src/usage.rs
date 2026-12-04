//! Each login's usage limits from Claude Code's `/usage` command. It sends no prompt and uses no tokens.

use std::path::Path;
use std::process::{Command, Stdio};

use crate::accounts::Account;
use crate::store::Usage;

/// Runs `claude -p /usage` for one login. Takes about 3 seconds, so call it off the UI thread.
pub fn fetch(program: &str, account: &Account, home: &Path) -> Option<Usage> {
    let mut cmd = Command::new(program);
    cmd.args(["-p", "/usage", "--no-session-persistence", "--setting-sources", ""])
        .current_dir(home)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .env_remove("CLAUDECODE")
        .env_remove("CLAUDE_CODE_ENTRYPOINT")
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("ANTHROPIC_AUTH_TOKEN");
    match &account.dir {
        Some(d) => cmd.env("CLAUDE_CONFIG_DIR", d),
        None => cmd.env_remove("CLAUDE_CONFIG_DIR"),
    };
    let out = cmd.output().ok()?;
    parse(&String::from_utf8_lossy(&out.stdout), crate::format::now())
}

/// Reads `Current session: 18% used · resets Dec 4, 4:29pm (Europe/Tallinn)` and the
/// `Current week (all models)` line.
pub fn parse(text: &str, now: i64) -> Option<Usage> {
    let line = |label: &str| {
        let l = text.lines().map(str::trim).find(|l| l.starts_with(label))?;
        let rest = l[label.len()..].trim_start_matches(':').trim();
        let pct: f32 = rest.split('%').next()?.trim().parse().ok()?;
        let reset = rest.split_once("resets ").map_or(0, |(_, w)| when(w, now));
        Some((pct / 100.0, reset))
    };
    let (five_hour, five_reset) = line("Current session")?;
    let (seven_day, seven_reset) = line("Current week (all models)").unwrap_or((0.0, 0));
    Some(Usage { five_hour, seven_day, five_reset, seven_reset })
}

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// `Dec 4, 4:29pm (Europe/Tallinn)` or `6am` in local time, as Unix seconds. 0 when unreadable.
fn when(text: &str, now: i64) -> i64 {
    let text = text.split(" (").next().unwrap_or_default().trim();
    let (date, time) = text.rsplit_once(", ").unwrap_or(("", text));
    let time = time.to_lowercase();
    let pm = time.ends_with("pm");
    let Some(clock) = time.strip_suffix("am").or_else(|| time.strip_suffix("pm")) else { return 0 };
    let (h, m) = clock.split_once(':').unwrap_or((clock, "0"));
    let (Ok(h), Ok(m)) = (h.trim().parse::<i32>(), m.trim().parse::<i32>()) else { return 0 };
    let hour = h % 12 + if pm { 12 } else { 0 };
    let today = local(now);
    let (month, day) = match date.split_once(' ') {
        Some((mon, d)) => {
            let Some(i) = MONTHS.iter().position(|x| mon.to_lowercase().starts_with(x)) else { return 0 };
            let Ok(d) = d.trim().parse::<i32>() else { return 0 };
            (i as i32, d)
        }
        None => (today.tm_mon, today.tm_mday),
    };
    let at = |year: i32| {
        let mut tm = today;
        (tm.tm_year, tm.tm_mon, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec, tm.tm_isdst) =
            (year, month, day, hour, m, 0, -1);
        // SAFETY: mktime only reads and normalises the struct we own.
        unsafe { libc::mktime(&mut tm) as i64 }
    };
    let t = at(today.tm_year);
    // A reset date in January seen in December is next year.
    if t < now - 86_400 { at(today.tm_year + 1) } else { t }
}

pub fn local(now: i64) -> libc::tm {
    // SAFETY: localtime_r writes only into the zeroed struct we pass.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&(now as libc::time_t), &mut tm);
        tm
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_usage() {
        let now = 1_764_850_000; // 2025-12-04 around noon UTC.
        let text = "You are currently using your subscription\n\n\
                    Current session: 18% used · resets Dec 4, 4:29pm (Europe/Tallinn)\n\
                    Current week (all models): 46% used · resets Dec 6, 6am (Europe/Tallinn)\n";
        let u = parse(text, now).unwrap();
        assert_eq!((u.five_hour, u.seven_day), (0.18, 0.46));
        assert!(u.five_reset > now && u.five_reset - now < 86_400, "{}", u.five_reset - now);
        assert!(u.seven_reset - u.five_reset > 86_400);
        assert_eq!(local(u.five_reset).tm_min, 29);
        assert!(parse("Not logged in", now).is_none());
    }
}
