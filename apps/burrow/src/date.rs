//! Local time for the Modified column and trash records. Times are Unix seconds.

use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// Local date and time parts: year, month 1 to 12, day, hour, minute, second.
pub fn local(t: i64) -> Option<(i32, u32, u32, u32, u32, u32)> {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let tt = t as libc::time_t;
    // SAFETY: localtime_r writes into our own tm and reads only tt.
    if unsafe { libc::localtime_r(&tt, &mut tm) }.is_null() {
        return None;
    }
    Some((tm.tm_year + 1900, tm.tm_mon as u32 + 1, tm.tm_mday as u32, tm.tm_hour as u32, tm.tm_min as u32, tm.tm_sec as u32))
}

/// Unix seconds for a local date and time, the reverse of `local`.
pub fn from_local(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> Option<i64> {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    tm.tm_year = y - 1900;
    tm.tm_mon = mo as i32 - 1;
    tm.tm_mday = d as i32;
    tm.tm_hour = h as i32;
    tm.tm_min = mi as i32;
    tm.tm_sec = s as i32;
    // Lets mktime find out whether summer time applies.
    tm.tm_isdst = -1;
    // SAFETY: mktime reads and normalizes our own tm.
    let t = unsafe { libc::mktime(&mut tm) };
    (t != -1).then_some(t as i64)
}

/// Table cell: `14:32` today, `Yesterday`, `3 Nov` this year, `3 Nov 2024` before.
pub fn short(t: i64, now: i64) -> String {
    let (Some(a), Some(b)) = (local(t), local(now)) else { return String::new() };
    if t == 0 {
        return String::new();
    }
    let (y, m, d, h, mi, _) = a;
    if (y, m, d) == (b.0, b.1, b.2) {
        return format!("{h:02}:{mi:02}");
    }
    if let Some(yd) = local(now - 86_400)
        && (y, m, d) == (yd.0, yd.1, yd.2)
    {
        return "Yesterday".into();
    }
    if y == b.0 { format!("{d} {}", MONTHS[m as usize - 1]) } else { format!("{d} {} {y}", MONTHS[m as usize - 1]) }
}

/// Details panel: `3 Nov 2026, 14:32`.
pub fn long(t: i64) -> String {
    match local(t) {
        Some((y, m, d, h, mi, _)) if t != 0 => format!("{d} {} {y}, {h:02}:{mi:02}", MONTHS[m as usize - 1]),
        _ => "Unknown".into(),
    }
}

/// `2026-11-30T14:32:05`, the local time format of .trashinfo files.
pub fn iso_local(t: i64) -> String {
    let (y, m, d, h, mi, s) = local(t).unwrap_or((1970, 1, 1, 0, 0, 0));
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        let n = now();
        assert_eq!(short(n, n).len(), 5);
        assert_eq!(short(n - 86_400, n), "Yesterday");
        assert!(short(0, n).is_empty());
        assert_eq!(iso_local(n).len(), 19);
    }
}
