//! Text for times, sizes and file names.

/// `1:02:03` for an hour or more, else `2:03`.
pub fn time(secs: f64) -> String {
    let s = if secs.is_finite() { secs.max(0.0) as u64 } else { 0 };
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// Signed seconds with one decimal, like `+0.3 s`.
pub fn offset(secs: f64) -> String {
    let v = (secs * 10.0).round() / 10.0;
    if v == 0.0 { "0 s".into() } else { format!("{v:+.1} s") }
}

/// `1.25×`, without trailing zeros.
pub fn speed(v: f64) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    format!("{s}×")
}

pub fn bytes(n: i64) -> String {
    let n = n.max(0) as f64;
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n;
    let mut i = 0;
    while v >= 1000.0 && i < units.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    if i == 0 { format!("{n} B") } else { format!("{v:.1} {}", units[i]) }
}

/// The file name of a path or the last part of a URL, for titles and lists.
pub fn name(source: &str) -> String {
    let trimmed = source.trim_end_matches('/');
    if is_url(source) {
        let no_query = trimmed.split(['?', '#']).next().unwrap_or(trimmed);
        let host_and_path = no_query.split_once("://").map(|(_, r)| r).unwrap_or(no_query);
        return match host_and_path.split_once('/') {
            Some((host, path)) if !path.is_empty() && !host.contains("youtu") => {
                path.rsplit('/').next().unwrap_or(path).to_string()
            }
            Some((host, _)) => host.to_string(),
            None => host_and_path.to_string(),
        };
    }
    std::path::Path::new(trimmed)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| trimmed.to_string())
}

/// The folder of a path with `~` for home, or the host of a URL.
pub fn place(source: &str) -> String {
    if is_url(source) {
        let rest = source.split_once("://").map(|(_, r)| r).unwrap_or(source);
        return rest.split('/').next().unwrap_or(rest).to_string();
    }
    let dir = std::path::Path::new(source).parent().map(|p| p.display().to_string()).unwrap_or_default();
    match dirs::home_dir().map(|h| h.display().to_string()) {
        Some(h) if dir.starts_with(&h) => format!("~{}", &dir[h.len()..]),
        _ => dir,
    }
}

/// A `file://` URL with the bytes outside the URL alphabet escaped, as MPRIS wants.
pub fn file_url(path: &str) -> String {
    let mut out = String::from("file://");
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn is_url(s: &str) -> bool {
    let Some((scheme, rest)) = s.split_once("://") else { return false };
    !rest.is_empty() && !scheme.is_empty() && scheme.chars().all(|c| c.is_ascii_alphanumeric() || c == '+')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        assert_eq!(time(0.0), "0:00");
        assert_eq!(time(65.9), "1:05");
        assert_eq!(time(3723.0), "1:02:03");
        assert_eq!(time(f64::NAN), "0:00");
        assert_eq!(time(-4.0), "0:00");
    }

    #[test]
    fn offsets_and_speeds() {
        assert_eq!(offset(0.04), "0 s");
        assert_eq!(offset(0.25), "+0.3 s");
        assert_eq!(offset(-1.0), "-1.0 s");
        assert_eq!(speed(1.0), "1×");
        assert_eq!(speed(1.25), "1.25×");
        assert_eq!(speed(1.1), "1.1×");
    }

    #[test]
    fn names() {
        assert_eq!(name("/films/Dune (2021).mkv"), "Dune (2021).mkv");
        assert_eq!(name("https://example.com/v/clip.mp4?x=1"), "clip.mp4");
        assert_eq!(name("https://www.youtube.com/watch?v=abc"), "www.youtube.com");
        assert_eq!(name("https://example.com/"), "example.com");
        assert_eq!(place("https://example.com/a/b.mp4"), "example.com");
        assert!(is_url("https://a.b/c"));
        assert!(!is_url("/home/x.mkv"));
        assert!(!is_url("https://"));
        assert_eq!(file_url("/a b/ä.mkv"), "file:///a%20b/%C3%A4.mkv");
    }

    #[test]
    fn sizes() {
        assert_eq!(bytes(512), "512 B");
        assert_eq!(bytes(1_500_000), "1.5 MB");
        assert_eq!(bytes(4_200_000_000), "4.2 GB");
    }
}
