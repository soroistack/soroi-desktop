//! Dates in local time: today's date for new entries and short labels for the list.

use std::time::SystemTime;

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEKDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

fn local(secs: i64) -> libc::tm {
    let t = secs as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // localtime_r only fills `tm`.
    unsafe { libc::localtime_r(&t, &mut tm) };
    tm
}

fn now_secs() -> i64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn ymd(tm: &libc::tm) -> String {
    format!("{:04}-{:02}-{:02}", tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday)
}

/// "2026-12-05" in local time. `days_ago` 1 is yesterday.
pub fn today(days_ago: i64) -> String {
    ymd(&local(now_secs() - days_ago * 86_400))
}

pub fn is_day(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && s.split('-').all(|p| p.chars().all(|c| c.is_ascii_digit()))
        && (1..=12).contains(&s[5..7].parse::<u32>().unwrap_or(0))
        && (1..=31).contains(&s[8..10].parse::<u32>().unwrap_or(0))
}

/// Day of the week for a "YYYY-MM-DD" date (Sakamoto's method). 0 is Sunday.
fn weekday(y: i32, m: u32, d: u32) -> usize {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    ((y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + d as i32) % 7) as usize
}

/// "Today", "Yesterday", "Wed 3 Dec", or "3 Dec 2025" in another year.
pub fn label(day: &str) -> String {
    if day == today(0) {
        return "Today".into();
    }
    if day == today(1) {
        return "Yesterday".into();
    }
    if !is_day(day) {
        return day.to_string();
    }
    let (y, m, d) = (day[0..4].parse::<i32>().unwrap_or(0), day[5..7].parse::<u32>().unwrap_or(1), day[8..10].parse::<u32>().unwrap_or(1));
    let month = MONTHS[(m.clamp(1, 12) - 1) as usize];
    if day[0..4] == today(0)[0..4] { format!("{} {d} {month}", WEEKDAYS[weekday(y, m, d)]) } else { format!("{d} {month} {y}") }
}

/// "14:05" today, "3 Dec" this year, else "3 Dec 2025", for an ISO time like "2026-12-04T22:59:17.611Z".
pub fn when(iso: &str) -> String {
    let Some(secs) = parse_iso(iso) else { return String::new() };
    let (a, b) = (local(secs), local(now_secs()));
    let month = MONTHS[a.tm_mon.clamp(0, 11) as usize];
    if a.tm_year == b.tm_year && a.tm_yday == b.tm_yday {
        format!("{:02}:{:02}", a.tm_hour, a.tm_min)
    } else if a.tm_year == b.tm_year {
        format!("{} {month}", a.tm_mday)
    } else {
        format!("{} {month} {}", a.tm_mday, a.tm_year + 1900)
    }
}

/// Seconds since 1970 for a UTC ISO time.
pub fn parse_iso(iso: &str) -> Option<i64> {
    if iso.len() < 19 || !is_day(&iso[..10]) {
        return None;
    }
    let n = |r: std::ops::Range<usize>| iso.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    let (hh, mm, ss) = (n(11..13)?, n(14..16)?, n(17..19)?);
    // Days from civil (Howard Hinnant).
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hh * 3600 + mm * 60 + ss)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_dates() {
        assert!(is_day("2026-12-05"));
        assert!(!is_day("2026-13-05"));
        assert!(!is_day("5.12.2026"));
        assert_eq!(weekday(2026, 12, 5), 6);
        assert_eq!(parse_iso("1970-01-02T00:00:01.000Z"), Some(86_401));
        assert_eq!(label(&today(0)), "Today");
        assert_eq!(label("2020-02-29"), "29 Feb 2020");
    }
}
