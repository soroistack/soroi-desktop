use std::time::{SystemTime, UNIX_EPOCH};

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Local calendar time: year, month (1-12), day, hour, minute.
fn local(secs: i64) -> (i32, u32, u32, u32, u32) {
    // SAFETY: localtime_r only writes into `tm`.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let t = secs as libc::time_t;
    unsafe { libc::localtime_r(&t, &mut tm) };
    (tm.tm_year + 1900, tm.tm_mon as u32 + 1, tm.tm_mday as u32, tm.tm_hour as u32, tm.tm_min as u32)
}

/// For list rows: "5 min", "3 h", "2 d", then "Dec 3", and "Dec 3, 2024" for another year.
pub fn ago(at: i64, now: i64) -> String {
    let s = (now - at).max(0);
    match s {
        0..60 => "now".into(),
        60..3600 => format!("{} min", s / 60),
        3600..86_400 => format!("{} h", s / 3600),
        86_400..604_800 => format!("{} d", s / 86_400),
        _ => {
            let (y, m, d, ..) = local(at);
            let day = format!("{} {d}", MONTHS[m as usize - 1]);
            if y == local(now).0 { day } else { format!("{day}, {y}") }
        }
    }
}

/// "Dec 3, 2026 14:05"
pub fn date_time(at: i64) -> String {
    let (y, m, d, h, mi) = local(at);
    format!("{} {d}, {y} {h:02}:{mi:02}", MONTHS[m as usize - 1])
}

pub fn count(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

/// The file name and the folder before it.
pub fn split_path(p: &str) -> (&str, &str) {
    match p.trim_end_matches('/').rfind('/') {
        Some(i) => (&p[i + 1..], &p[..i]),
        None => (p, ""),
    }
}
