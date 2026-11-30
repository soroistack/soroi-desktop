/// A transfer rate in bytes, like browsers show it: `820 B/s`, `48 KB/s`, `6.2 MB/s`.
pub fn rate(bps: f64) -> String {
    format!("{}/s", bytes(bps as u64))
}

/// Decimal units, the same as download sizes in browsers and speed tests.
pub fn bytes(b: u64) -> String {
    let b = b as f64;
    if b < 1000.0 {
        format!("{b:.0} B")
    } else if b < 1e6 {
        format!("{:.0} KB", b / 1e3)
    } else if b < 1e9 {
        let m = b / 1e6;
        if m < 10.0 { format!("{m:.1} MB") } else { format!("{m:.0} MB") }
    } else {
        let g = b / 1e9;
        if g < 100.0 { format!("{g:.1} GB") } else { format!("{g:.0} GB") }
    }
}

/// The same rate in megabits, as internet plans state it.
pub fn mbits(bps: f64) -> String {
    let m = bps * 8.0 / 1e6;
    if m < 10.0 { format!("{m:.1} Mbit/s") } else { format!("{m:.0} Mbit/s") }
}

/// How long ago a Unix time was: `just now`, `5 min ago`, `3 h ago`, `12 days ago`.
pub fn ago(unix: u64, now: u64) -> String {
    if unix == 0 {
        return "never".into();
    }
    let s = now.saturating_sub(unix);
    match s {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", s / 60),
        3600..86_400 => format!("{} h ago", s / 3600),
        86_400..172_800 => "yesterday".into(),
        _ => format!("{} days ago", s / 86_400),
    }
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_and_sizes() {
        assert_eq!(rate(820.0), "820 B/s");
        assert_eq!(rate(48_200.0), "48 KB/s");
        assert_eq!(rate(6_240_000.0), "6.2 MB/s");
        assert_eq!(bytes(18_400_000_000), "18.4 GB");
        assert_eq!(mbits(6_250_000.0), "50 Mbit/s");
    }

    #[test]
    fn relative_times() {
        assert_eq!(ago(0, 100), "never");
        assert_eq!(ago(100, 130), "just now");
        assert_eq!(ago(100, 100 + 7200), "2 h ago");
        assert_eq!(ago(100, 100 + 86_400 * 3), "3 days ago");
    }
}
