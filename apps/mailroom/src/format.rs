use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Local calendar time: year, month (1-12), day, hour, minute, second, UTC offset in seconds.
pub fn local(secs: i64) -> (i32, u32, u32, u32, u32, u32, i64) {
    // SAFETY: localtime_r only writes into `tm`.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let t = secs as libc::time_t;
    unsafe { libc::localtime_r(&t, &mut tm) };
    (
        tm.tm_year + 1900,
        tm.tm_mon as u32 + 1,
        tm.tm_mday as u32,
        tm.tm_hour as u32,
        tm.tm_min as u32,
        tm.tm_sec as u32,
        tm.tm_gmtoff as i64,
    )
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// For list rows: "14:05" today, "Dec 3" this year, "Dec 3, 2025" before.
pub fn short_time(ms: i64, now_ms: i64) -> String {
    let (y, m, d, h, mi, ..) = local(ms / 1000);
    let (ny, nm, nd, ..) = local(now_ms / 1000);
    if (y, m, d) == (ny, nm, nd) {
        format!("{h:02}:{mi:02}")
    } else if y == ny {
        format!("{} {d}", MONTHS[m as usize - 1])
    } else {
        format!("{} {d}, {y}", MONTHS[m as usize - 1])
    }
}

/// For the mail header: "Dec 3, 2026 14:05:09".
pub fn long_time(ms: i64) -> String {
    let (y, m, d, h, mi, s, _) = local(ms / 1000);
    format!("{} {d}, {y} {h:02}:{mi:02}:{s:02}", MONTHS[m as usize - 1])
}

/// RFC 3339 in local time with its offset, as Mailpit's API writes it.
pub fn rfc3339(ms: i64) -> String {
    let (y, m, d, h, mi, s, off) = local(ms / 1000);
    let sign = if off < 0 { '-' } else { '+' };
    let off = off.abs();
    format!(
        "{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{:03}{sign}{:02}:{:02}",
        ms.rem_euclid(1000),
        off / 3600,
        off % 3600 / 60
    )
}

pub fn bytes(n: u64) -> String {
    let kb = n as f64 / 1024.0;
    if n < 1024 {
        format!("{n} B")
    } else if kb < 1024.0 {
        format!("{kb:.0} kB")
    } else {
        format!("{:.1} MB", kb / 1024.0)
    }
}

pub fn count(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(bytes(900), "900 B");
        assert_eq!(bytes(5 * 1024), "5 kB");
        assert_eq!(bytes(3 * 1024 * 1024 / 2), "1.5 MB");
    }

    #[test]
    fn rfc3339_has_offset() {
        let s = rfc3339(1_700_000_000_123);
        assert!(s.contains(".123"), "{s}");
        assert!(s.len() == 29, "{s}");
    }
}
