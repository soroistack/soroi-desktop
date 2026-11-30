use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// A short age: "40 s", "12 min", "3 h 5 min", "2 d 4 h".
pub fn age(started: i64, now: i64) -> String {
    let d = (now - started).max(0);
    match d {
        0..60 => format!("{d} s"),
        60..3600 => format!("{} min", d / 60),
        3600..86_400 if d % 3600 < 60 => format!("{} h", d / 3600),
        3600..86_400 => format!("{} h {} min", d / 3600, d % 3600 / 60),
        _ if d % 86_400 < 3600 => format!("{} d", d / 86_400),
        _ => format!("{} d {} h", d / 86_400, d % 86_400 / 3600),
    }
}

/// One unit only, for list rows.
pub fn short_age(started: i64, now: i64) -> String {
    let d = (now - started).max(0);
    match d {
        0..60 => format!("{d} s"),
        60..3600 => format!("{} min", d / 60),
        3600..86_400 => format!("{} h", d / 3600),
        _ => format!("{} d", d / 86_400),
    }
}

pub fn bytes(n: u64) -> String {
    let mb = n as f64 / (1024.0 * 1024.0);
    if mb >= 1024.0 {
        format!("{:.1} GB", mb / 1024.0)
    } else if mb >= 10.0 {
        format!("{mb:.0} MB")
    } else {
        format!("{mb:.1} MB")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages() {
        assert_eq!(age(0, 40), "40 s");
        assert_eq!(age(0, 3600 * 3 + 300), "3 h 5 min");
        assert_eq!(age(0, 7200), "2 h");
        assert_eq!(age(0, 86_400 * 2 + 4 * 3600), "2 d 4 h");
        assert_eq!(short_age(0, 7300), "2 h");
    }

    #[test]
    fn sizes() {
        assert_eq!(bytes(5 * 1024 * 1024), "5.0 MB");
        assert_eq!(bytes(150 * 1024 * 1024), "150 MB");
        assert_eq!(bytes(1536 * 1024 * 1024), "1.5 GB");
    }
}
