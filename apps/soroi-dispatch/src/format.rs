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

#[cfg(test)]
mod tests {
    use super::*;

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
