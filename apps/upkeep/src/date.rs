//! Just enough date handling for pacman.log, apt's history.log and the news feed. Times are Unix seconds in UTC.

use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> i64 {
    unix(SystemTime::now())
}

pub fn unix(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Days since 1970-01-01 for a civil date. Howard Hinnant's algorithm.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { yoe + era * 400 + 1 } else { yoe + era * 400 }, m, d)
}

fn num(s: &str) -> Option<i64> {
    s.parse().ok()
}

/// `+0200` or `-0530` as seconds east of UTC.
fn offset(s: &str) -> Option<i64> {
    let (sign, rest) = match s.as_bytes().first()? {
        b'+' => (1, &s[1..]),
        b'-' => (-1, &s[1..]),
        _ => return if s == "GMT" || s == "UTC" || s == "Z" { Some(0) } else { None },
    };
    let rest = rest.replace(':', "");
    if rest.len() != 4 {
        return None;
    }
    Some(sign * (num(&rest[..2])? * 3600 + num(&rest[2..])? * 60))
}

/// A pacman.log stamp: `2026-11-18T16:57:48+0200`.
pub fn parse_log(s: &str) -> Option<i64> {
    if s.len() < 19 {
        return None;
    }
    let (y, mo, d) = (num(&s[0..4])?, num(&s[5..7])?, num(&s[8..10])?);
    let (h, mi, se) = (num(&s[11..13])?, num(&s[14..16])?, num(&s[17..19])?);
    let off = if s.len() > 19 { offset(&s[19..])? } else { 0 };
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + se - off)
}

/// A local time without a zone, like `2026-12-01  21:48:17` in apt's history.log.
pub fn parse_local(s: &str) -> Option<i64> {
    let mut it = s.split_whitespace();
    let t = parse_log(&format!("{}T{}", it.next()?, it.next()?))?;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let tt = t as libc::time_t;
    // SAFETY: localtime_r writes into our own tm and reads only tt.
    if unsafe { libc::localtime_r(&tt, &mut tm) }.is_null() {
        return Some(t);
    }
    Some(t - tm.tm_gmtoff as i64)
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// An RSS date: `Wed, 21 Oct 2026 13:58:42 +0000`.
pub fn parse_rss(s: &str) -> Option<i64> {
    let s = s.split_once(", ").map_or(s, |(_, r)| r);
    let mut it = s.split_whitespace();
    let d = num(it.next()?)?;
    let mon = it.next()?;
    let mo = MONTHS.iter().position(|m| *m == mon)? as i64 + 1;
    let y = num(it.next()?)?;
    let mut hms = it.next()?.split(':');
    let (h, mi) = (num(hms.next()?)?, num(hms.next()?)?);
    let se = hms.next().and_then(num).unwrap_or(0);
    let off = it.next().and_then(offset).unwrap_or(0);
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + se - off)
}

/// `18 Nov 2026`, in UTC.
pub fn day(t: i64) -> String {
    let (y, m, d) = civil_from_days(t.div_euclid(86_400));
    format!("{d} {} {y}", MONTHS[(m - 1) as usize])
}

/// Local time of day, `16:57`. Uses the C library for the time zone.
pub fn clock(t: i64) -> String {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let tt = t as libc::time_t;
    // SAFETY: localtime_r writes into our own tm and reads only tt.
    if unsafe { libc::localtime_r(&tt, &mut tm) }.is_null() {
        return String::new();
    }
    format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
}

/// `just now`, `5 min ago`, `3 h ago`, `12 days ago`.
pub fn ago(t: i64, now: i64) -> String {
    let s = (now - t).max(0);
    match s {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", s / 60),
        3600..86_400 => format!("{} h ago", s / 3600),
        86_400..172_800 => "yesterday".into(),
        _ => format!("{} days ago", s / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_both_formats() {
        // 2026-11-18 14:57:48 UTC.
        let log = parse_log("2026-11-18T16:57:48+0200").unwrap();
        assert_eq!(day(log), "18 Nov 2026");
        assert_eq!(log % 86_400, 14 * 3600 + 57 * 60 + 48);
        let rss = parse_rss("Wed, 21 Oct 2026 13:58:42 +0000").unwrap();
        assert_eq!(day(rss), "21 Oct 2026");
        assert_eq!(parse_rss("Thu, 01 Jan 1970 00:00:00 +0000"), Some(0));
        assert!(parse_log("garbage").is_none());
    }

    #[test]
    fn ages() {
        assert_eq!(ago(0, 30), "just now");
        assert_eq!(ago(0, 600), "10 min ago");
        assert_eq!(ago(0, 86_400 * 12 + 5), "12 days ago");
    }
}
