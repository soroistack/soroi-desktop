//! Dates from the API are ISO 8601 in UTC, like `2026-11-30T09:15:00.000Z`.

use std::time::{SystemTime, UNIX_EPOCH};

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Seconds since 1970 for an ISO date, or None when it does not parse.
pub fn parse_iso(s: &str) -> Option<i64> {
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let days = days_from_civil(n(0..4)?, n(5..7)?, n(8..10)?);
    Some(days * 86400 + n(11..13)? * 3600 + n(14..16)? * 60 + n(17..19)?)
}

pub fn iso(secs: i64) -> String {
    let (y, m, d) = civil_from_days(secs.div_euclid(86400));
    let t = secs.rem_euclid(86400);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000Z", t / 3600, t / 60 % 60, t % 60)
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// "just now", "5 min ago", "3 h ago", "2 d ago", then the date.
pub fn relative(iso_date: &str, now: i64) -> String {
    let Some(t) = parse_iso(iso_date) else { return String::new() };
    let ago = (now - t).max(0);
    match ago {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", ago / 60),
        3600..86400 => format!("{} h ago", ago / 3600),
        86400..604800 => format!("{} d ago", ago / 86400),
        _ => {
            let (y, m, d) = civil_from_days(t.div_euclid(86400));
            let (ny, _, _) = civil_from_days(now.div_euclid(86400));
            let month = MONTHS[(m - 1) as usize];
            if y == ny {
                format!("{d} {month}")
            } else {
                format!("{d} {month} {y}")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_round_trip() {
        let t = parse_iso("2026-11-30T09:15:07.123Z").unwrap();
        assert_eq!(iso(t), "2026-11-30T09:15:07.000Z");
        assert_eq!(parse_iso("1970-01-01T00:00:00Z"), Some(0));
    }

    #[test]
    fn relative_times() {
        let now = parse_iso("2026-11-30T12:00:00Z").unwrap();
        assert_eq!(relative("2026-11-30T11:59:30Z", now), "just now");
        assert_eq!(relative("2026-11-30T11:40:00Z", now), "20 min ago");
        assert_eq!(relative("2026-11-30T07:00:00Z", now), "5 h ago");
        assert_eq!(relative("2026-11-01T07:00:00Z", now), "1 Nov");
        assert_eq!(relative("2025-11-01T07:00:00Z", now), "1 Nov 2025");
    }
}
