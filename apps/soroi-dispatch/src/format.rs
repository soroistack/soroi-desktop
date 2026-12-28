use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// How long ago, short: "now", "12 m", "3 h", "2 d".
pub fn ago(at: i64, now: i64) -> String {
    let d = (now - at).max(0);
    match d {
        0..60 => "now".into(),
        60..3600 => format!("{} m", d / 60),
        3600..86_400 => format!("{} h", d / 3600),
        _ => format!("{} d", d / 86_400),
    }
}

/// The path with `~` for the home folder.
pub fn tilde(path: &Path) -> String {
    let s = path.display().to_string();
    match dirs::home_dir().map(|h| h.display().to_string()) {
        Some(h) if s == h => "~".into(),
        Some(h) => s.strip_prefix(&format!("{h}/")).map_or(s.clone(), |r| format!("~/{r}")),
        None => s,
    }
}

/// Reads `~` and `~/x` as the home folder.
pub fn expand(s: &str) -> PathBuf {
    let s = s.trim();
    match (s, dirs::home_dir()) {
        ("~", Some(h)) => h,
        (s, Some(h)) if s.starts_with("~/") => h.join(&s[2..]),
        (s, _) => PathBuf::from(s),
    }
}

/// The last part of a path, for cards.
pub fn folder_name(path: &Path) -> String {
    path.file_name().map_or_else(|| tilde(path), |n| n.to_string_lossy().into_owned())
}

pub fn count(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

/// The first `max` characters on one line, with "…" when cut.
pub fn line(s: &str, max: usize) -> String {
    let one: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= max {
        return one;
    }
    let cut: String = one.chars().take(max.saturating_sub(1)).collect();
    format!("{}\u{2026}", cut.trim_end())
}

/// `claude-opus-5-5` gives "Opus 5.5". Other ids come back as they are.
pub fn model_name(id: &str) -> String {
    let id = id.split('[').next().unwrap_or(id).trim();
    let Some(rest) = id.strip_prefix("claude-") else { return id.to_string() };
    let mut parts = rest.split('-').filter(|p| !(p.len() == 8 && p.chars().all(|c| c.is_ascii_digit())));
    let Some(family) = parts.next() else { return id.to_string() };
    let mut name: String = family.chars().take(1).flat_map(char::to_uppercase).chain(family.chars().skip(1)).collect();
    let version: Vec<&str> = parts.collect();
    if !version.is_empty() {
        name.push(' ');
        name.push_str(&version.join("."));
    }
    name
}

/// A token count, like "850", "312k" or "1.2M".
pub fn tokens(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..1_000_000 => format!("{}k", n / 1_000),
        _ => {
            let m = format!("{:.1}", n as f64 / 1_000_000.0);
            format!("{}M", m.trim_end_matches(".0"))
        }
    }
}

/// An effort level as Claude Code names it, like "High" or "XHigh".
pub fn effort_name(level: &str) -> String {
    match level.trim() {
        "xhigh" => "XHigh".to_string(),
        l => l.chars().take(1).flat_map(char::to_uppercase).chain(l.chars().skip(1)).collect(),
    }
}

/// Time until `at` (Unix seconds), like "1h 30m" or "2d 4h". Empty when it has passed.
pub fn until(at: i64, now: i64) -> String {
    let s = at - now;
    if at <= 0 || s <= 0 {
        return String::new();
    }
    let (d, h, m) = (s / 86400, s % 86400 / 3600, s % 3600 / 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else {
        format!("{}m", m.max(1))
    }
}

/// When a limit window starts over, in local time: `today 18:40`, `tomorrow 06:00` or `Thu 06:00`.
pub fn day_time(at: i64, now: i64) -> String {
    if at <= 0 || at <= now {
        return String::new();
    }
    let (a, n) = (crate::usage::local(at), crate::usage::local(now));
    let days = (a.tm_year - n.tm_year) * 366 + (a.tm_yday - n.tm_yday);
    let day = match days {
        0 => "today".to_string(),
        1 => "tomorrow".to_string(),
        _ => ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][a.tm_wday.clamp(0, 6) as usize].to_string(),
    };
    format!("{day} {:02}:{:02}", a.tm_hour, a.tm_min)
}

/// A day in local time, like `Dec 10`. Empty when `at` is 0.
pub fn date(at: i64) -> String {
    if at <= 0 {
        return String::new();
    }
    let a = crate::usage::local(at);
    let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{} {}", months[a.tm_mon.clamp(0, 11) as usize], a.tm_mday)
}

/// A day and time in local time, like `Dec 25, 09:59`, with the year when it is not this one.
pub fn date_time(at: i64, now: i64) -> String {
    let (a, n) = (crate::usage::local(at), crate::usage::local(now));
    let year = if a.tm_year == n.tm_year { String::new() } else { format!(", {}", a.tm_year + 1900) };
    format!("{}{year}, {:02}:{:02}", date(at), a.tm_hour, a.tm_min)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_token_counts() {
        assert_eq!(tokens(850), "850");
        assert_eq!(tokens(312_153), "312k");
        assert_eq!(tokens(1_000_000), "1M");
        assert_eq!(tokens(1_250_000), "1.2M");
    }

    #[test]
    fn names_models_and_waits() {
        assert_eq!(model_name("claude-opus-5-5"), "Opus 5.5");
        assert_eq!(model_name("claude-haiku-5-5[1m]"), "Haiku 5.5");
        assert_eq!(model_name("claude-sonnet-4-5-20250929"), "Sonnet 4.5");
        assert_eq!(model_name("gpt"), "gpt");
        assert_eq!(effort_name("high"), "High");
        assert_eq!(effort_name("xhigh"), "XHigh");
        assert_eq!(effort_name(""), "");
        assert_eq!(until(100 + 5400, 100), "1h 30m");
        assert_eq!(until(100 + 2 * 86400 + 4 * 3600, 100), "2d 4h");
        assert_eq!(until(50, 100), "");
        let now = 1_764_850_000;
        assert!(day_time(now + 60, now).starts_with("today "));
        assert_eq!(day_time(now + 3 * 86400, now).split(' ').next().map(str::len), Some(3));
        assert_eq!(day_time(now - 1, now), "");
    }

    #[test]
    fn helpers() {
        assert_eq!(ago(0, 40), "now");
        assert_eq!(ago(0, 7300), "2 h");
        assert_eq!(count(1, "task"), "1 task");
        assert_eq!(line("a\n  b c", 10), "a b c");
        assert_eq!(line("abcdefghijkl", 6), "abcde\u{2026}");
        assert_eq!(folder_name(Path::new("/x/soroi")), "soroi");
    }
}
