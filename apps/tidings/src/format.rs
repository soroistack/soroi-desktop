use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// CLOCK_MONOTONIC in microseconds. Dunst stamps notifications with this clock (g_get_monotonic_time).
pub fn monotonic_us() -> i64 {
    let mut ts = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: clock_gettime only writes the timespec we pass.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut ts) };
    ts.tv_sec * 1_000_000 + ts.tv_nsec / 1000
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Local {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub min: u32,
    pub wday: u32,
    /// Days since 1970 in local time. Two times on the same local day have the same value.
    pub days: i64,
}

pub fn local(unix: i64) -> Local {
    let t: libc::time_t = unix as libc::time_t;
    // SAFETY: an all-zero tm is a valid value, and localtime_r only writes into it.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    unsafe { libc::localtime_r(&t, &mut tm) };
    let off = tm.tm_gmtoff;
    Local {
        year: tm.tm_year + 1900,
        month: tm.tm_mon as u32 + 1,
        day: tm.tm_mday as u32,
        hour: tm.tm_hour as u32,
        min: tm.tm_min as u32,
        wday: tm.tm_wday as u32,
        days: (unix + off).div_euclid(86_400),
    }
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WDAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// The list heading for the day of `at`: Today, Yesterday, a weekday or a date.
pub fn day_heading(at: i64, now: i64) -> String {
    let l = local(at);
    let n = local(now);
    match n.days - l.days {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=6 => WDAYS[l.wday as usize % 7].into(),
        _ if l.year == n.year => format!("{} {}", l.day, MONTHS[(l.month as usize + 11) % 12]),
        _ => format!("{} {} {}", l.day, MONTHS[(l.month as usize + 11) % 12], l.year),
    }
}

pub fn clock(at: i64) -> String {
    let l = local(at);
    format!("{:02}:{:02}", l.hour, l.min)
}

/// Short age for list rows: "now", "4 min", or the clock time.
pub fn short_age(at: i64, now: i64) -> String {
    let d = now - at;
    if d < 60 {
        "now".into()
    } else if d < 3600 {
        format!("{} min", d / 60)
    } else {
        clock(at)
    }
}

/// Long age for the detail pane: "3 minutes ago", "2 hours ago", "4 days ago".
pub fn ago(at: i64, now: i64) -> String {
    let d = (now - at).max(0);
    let (n, unit) = match d {
        0..60 => return "just now".into(),
        60..3600 => (d / 60, "minute"),
        3600..86_400 => (d / 3600, "hour"),
        _ => (d / 86_400, "day"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

pub fn full_time(at: i64) -> String {
    let l = local(at);
    format!(
        "{} {} {} {}, {:02}:{:02}",
        WDAYS[l.wday as usize % 7],
        l.day,
        MONTHS[(l.month as usize + 11) % 12],
        l.year,
        l.hour,
        l.min
    )
}

/// Removes Pango markup tags and decodes the five XML entities and numeric ones.
pub fn plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    decode_entities(&out).trim().to_string()
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        let Some(end) = tail.find(';').filter(|&e| e <= 10) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let name = &tail[1..end];
        let ch = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if name.starts_with("#x") => u32::from_str_radix(&name[2..], 16).ok().and_then(char::from_u32),
            _ if name.starts_with('#') => name[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match ch {
            Some(c) => {
                out.push(c);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The first letter or digit of an app name, for its tile.
pub fn initial(app: &str) -> String {
    app.chars().find(|c| c.is_alphanumeric()).map_or("?".into(), |c| c.to_uppercase().collect())
}

/// A stable small number for an app name, to pick its tile color.
pub fn hash(s: &str) -> u32 {
    s.bytes().fold(2_166_136_261u32, |h, b| (h ^ b as u32).wrapping_mul(16_777_619))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_markup() {
        assert_eq!(plain("<b>Hi</b> &amp; <i>bye</i> &#x41;&#66; &unknown; a&b"), "Hi & bye AB &unknown; a&b");
        assert_eq!(plain("  x < y  "), "x");
    }

    #[test]
    fn ages() {
        assert_eq!(ago(100, 100), "just now");
        assert_eq!(ago(0, 120), "2 minutes ago");
        assert_eq!(ago(0, 3600), "1 hour ago");
        assert_eq!(short_age(0, 30), "now");
        assert_eq!(short_age(0, 600), "10 min");
    }

    #[test]
    fn headings() {
        let now = 1_764_500_000;
        assert_eq!(day_heading(now - 10, now), "Today");
        assert_eq!(initial("  slack"), "S");
        assert_eq!(initial(""), "?");
    }
}
