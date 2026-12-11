const VIDEO: &[&str] = &["mkv", "mp4", "m4v", "webm", "avi", "mov", "wmv", "flv", "mpg", "mpeg", "ts", "m2ts", "ogv"];
const AUDIO: &[&str] = &["mp3", "flac", "ogg", "opus", "m4a", "aac", "wav", "wma", "alac"];

fn ext(path: &str) -> String {
    path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

pub fn is_media(path: &str) -> bool {
    let e = ext(path);
    VIDEO.contains(&e.as_str()) || AUDIO.contains(&e.as_str())
}

pub fn mime(path: &str) -> &'static str {
    match ext(path).as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mkv" => "video/x-matroska",
        "webm" => "video/webm",
        "avi" => "video/x-msvideo",
        "mov" => "video/quicktime",
        "ts" | "m2ts" => "video/mp2t",
        "mpg" | "mpeg" => "video/mpeg",
        "ogv" => "video/ogg",
        "mp3" => "audio/mpeg",
        "flac" => "audio/flac",
        "ogg" | "opus" => "audio/ogg",
        "m4a" | "aac" => "audio/mp4",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    }
}

pub fn size(b: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut u = 0;
    while v >= 1000.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    match u {
        0 => format!("{b} B"),
        _ if v < 10.0 => format!("{v:.1} {}", UNITS[u]),
        _ => format!("{v:.0} {}", UNITS[u]),
    }
}

pub fn speed(bps: f64) -> String {
    if bps < 1024.0 { "0 KB/s".into() } else { format!("{}/s", size(bps as u64)) }
}

pub fn eta(secs: u64) -> String {
    match secs {
        0..60 => format!("{secs} s"),
        60..3600 => format!("{} min", secs / 60),
        3600..86_400 => format!("{} h {} min", secs / 3600, secs % 3600 / 60),
        _ => format!("{} days", secs / 86_400),
    }
}

pub fn count(n: u64) -> String {
    match n {
        0..1000 => n.to_string(),
        1000..10_000 => format!("{:.1}k", n as f64 / 1000.0),
        10_000..1_000_000 => format!("{}k", n / 1000),
        _ => format!("{:.1}M", n as f64 / 1_000_000.0),
    }
}

/// Percent-encodes everything but unreserved characters.
pub fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        match b[i] {
            b'%' if i + 2 < b.len() => match (hex(b[i + 1]), hex(b[i + 2])) {
                (Some(h), Some(l)) => {
                    out.push((h * 16 + l) as u8);
                    i += 3;
                    continue;
                }
                _ => out.push(b'%'),
            },
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The `dn` name of a magnet link, or a short form of the link.
pub fn link_name(link: &str) -> String {
    if let Some(q) = link.strip_prefix("magnet:?") {
        if let Some(dn) = q.split('&').find_map(|kv| kv.strip_prefix("dn=")) {
            return decode(dn);
        }
        if let Some(h) = q.split('&').find_map(|kv| kv.strip_prefix("xt=urn:btih:")) {
            return format!("Magnet {}", &h[..h.len().min(12)]);
        }
    }
    let last = link.trim_end_matches('/').rsplit('/').next().unwrap_or(link);
    decode(last.split('?').next().unwrap_or(last))
}

/// True for text that Swarm can add: a magnet link, an info hash, a torrent URL or file.
pub fn is_addable(s: &str) -> bool {
    let s = s.trim();
    s.starts_with("magnet:?")
        || (s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        || ((s.starts_with("http://") || s.starts_with("https://")) && !s.contains(char::is_whitespace))
        || (s.ends_with(".torrent") && std::path::Path::new(s).is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(size(512), "512 B");
        assert_eq!(size(1536), "1.5 KB");
        assert_eq!(size(734_003_200), "700 MB");
        assert_eq!(size(4_400_000_000), "4.1 GB");
    }

    #[test]
    fn links() {
        let m = "magnet:?xt=urn:btih:0123456789abcdef0123456789abcdef01234567&dn=Big+Buck%20Bunny&tr=x";
        assert_eq!(link_name(m), "Big Buck Bunny");
        assert_eq!(link_name("magnet:?xt=urn:btih:0123456789abcdef"), "Magnet 0123456789ab");
        assert_eq!(link_name("https://archive.org/download/x/x_archive.torrent"), "x_archive.torrent");
        assert!(is_addable(m));
        assert!(!is_addable("hello"));
        assert_eq!(decode("a%2"), "a%2");
        assert_eq!(encode("a b/ö"), "a%20b%2F%C3%B6");
    }

    #[test]
    fn media() {
        assert!(is_media("Show/S01E01.MKV"));
        assert!(!is_media("readme.txt"));
        assert_eq!(mime("a.mp4"), "video/mp4");
    }
}
