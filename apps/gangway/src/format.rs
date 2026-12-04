use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// How long ago, in one unit: "just now", "12 min ago", "3 h ago", "2 d ago".
pub fn ago(at: i64, now: i64) -> String {
    let d = (now - at).max(0);
    match d {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", d / 60),
        3600..86_400 => format!("{} h ago", d / 3600),
        _ => format!("{} d ago", d / 86_400),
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

/// The first letter or digit of a name, for its tile.
pub fn initial(name: &str) -> String {
    name.chars().find(|c| c.is_alphanumeric()).map_or("?".into(), |c| c.to_uppercase().collect())
}

/// A stable small number for a name, to pick its tile color.
pub fn hash(s: &str) -> u32 {
    s.bytes().fold(2_166_136_261u32, |h, b| (h ^ b as u32).wrapping_mul(16_777_619))
}

pub fn count(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages() {
        assert_eq!(ago(0, 40), "just now");
        assert_eq!(ago(0, 7300), "2 h ago");
        assert_eq!(ago(0, 86_400 * 3), "3 d ago");
        assert_eq!(count(1, "host"), "1 host");
    }
}
