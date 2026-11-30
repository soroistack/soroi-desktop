const KIB: f64 = 1024.0;

/// `812 KiB`, `48.2 MiB`, `1.24 GiB`, `3.1 TiB`.
pub fn size(b: u64) -> String {
    let b = b as f64;
    let units = ["KiB", "MiB", "GiB", "TiB"];
    if b < KIB {
        return format!("{b:.0} B");
    }
    let mut v = b / KIB;
    let mut i = 0;
    while v >= KIB && i < units.len() - 1 {
        v /= KIB;
        i += 1;
    }
    let u = units[i];
    if i == 0 || v >= 100.0 {
        format!("{v:.0} {u}")
    } else if v >= 10.0 {
        format!("{v:.1} {u}")
    } else {
        format!("{v:.2} {u}")
    }
}

/// `1 file`, `3 files`, `1.2M files`.
pub fn count(n: u64, one: &str, many: &str) -> String {
    let word = if n == 1 { one } else { many };
    format!("{} {word}", short_number(n))
}

pub fn short_number(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..10_000 => format!("{},{:03}", n / 1000, n % 1000),
        10_000..1_000_000 => format!("{}K", n / 1000),
        _ => format!("{:.1}M", n as f64 / 1e6),
    }
}

/// `42 %`, or `<1 %` for a small share that is not zero.
pub fn percent(part: u64, whole: u64) -> String {
    if whole == 0 {
        return "0 %".into();
    }
    let p = part as f64 * 100.0 / whole as f64;
    if p > 0.0 && p < 1.0 { "<1 %".into() } else { format!("{p:.0} %") }
}

/// `4.2 s` or `1 min 12 s`.
pub fn duration(secs: f64) -> String {
    if secs < 60.0 { format!("{secs:.1} s") } else { format!("{} min {} s", secs as u64 / 60, secs as u64 % 60) }
}

/// `just now`, `12 min ago`, `3 h ago`, `2 days ago`.
pub fn ago(secs: u64) -> String {
    match secs {
        0..60 => "just now".into(),
        60..3_600 => format!("{} min ago", secs / 60),
        3_600..86_400 => format!("{} h ago", secs / 3_600),
        86_400..172_800 => "yesterday".into(),
        _ => format!("{} days ago", secs / 86_400),
    }
}

/// `3 Nov 2026` in UTC, from seconds since the epoch.
pub fn day(ts: i64) -> String {
    // Howard Hinnant's days-to-civil algorithm.
    let z = ts.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    format!("{d} {} {y}", MONTHS[(m - 1) as usize])
}

/// The home folder as `~`, so long paths stay short.
pub fn tilde(path: &std::path::Path) -> String {
    let s = path.to_string_lossy().into_owned();
    match dirs::home_dir() {
        Some(h) if path.starts_with(&h) => format!("~{}", &s[h.to_string_lossy().len()..]),
        _ => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(size(512), "512 B");
        assert_eq!(size(4096), "4 KiB");
        assert_eq!(size(48 * 1024 * 1024 + 300_000), "48.3 MiB");
        assert_eq!(size(3 * 1024 * 1024 * 1024 / 2), "1.50 GiB");
        assert_eq!(size(2 * 1024u64.pow(4)), "2.00 TiB");
    }

    #[test]
    fn counts_and_percents() {
        assert_eq!(count(1, "file", "files"), "1 file");
        assert_eq!(count(12_345, "file", "files"), "12K files");
        assert_eq!(short_number(4_200), "4,200");
        assert_eq!(percent(1, 1000), "<1 %");
        assert_eq!(percent(1, 4), "25 %");
        assert_eq!(duration(72.0), "1 min 12 s");
        assert_eq!(day(0), "1 Jan 1970");
        assert_eq!(ago(7_300), "2 h ago");
        assert_eq!(day(1_764_460_800), "30 Nov 2025");
    }
}
