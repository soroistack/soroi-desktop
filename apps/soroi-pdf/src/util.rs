//! Ids, times and names, shared by the library, sync and the views.

use std::time::SystemTime;

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub fn random_u64() -> u64 {
    use std::io::Read;
    let mut buf = [0u8; 8];
    if std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut buf)).is_ok() {
        return u64::from_le_bytes(buf);
    }
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    h.finish()
}

/// A random UUID v4. The web app keeps the same ids, so a synced PDF has one id everywhere.
pub fn new_id() -> String {
    let (a, b) = (random_u64(), random_u64());
    let hi = (a & 0xffff_ffff_ffff_0fff) | 0x4000;
    let lo = (b & 0x3fff_ffff_ffff_ffff) | 0x8000_0000_0000_0000;
    format!("{:08x}-{:04x}-{:04x}-{:04x}-{:012x}", hi >> 32, (hi >> 16) & 0xffff, hi & 0xffff, lo >> 48, lo & 0xffff_ffff_ffff)
}

/// A file name with one ".pdf" at the end and no path parts or control characters, like the web app.
pub fn pdf_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c == '/' || c == '\\' || c.is_control() { ' ' } else { c }).collect();
    let mut base = clean.trim().to_string();
    if base.to_lowercase().ends_with(".pdf") {
        base.truncate(base.len() - 4);
    }
    let base = base.trim();
    let base = if base.is_empty() { "Untitled" } else { base };
    let base: String = base.chars().take(200).collect();
    format!("{base}.pdf")
}

pub fn stem(name: &str) -> &str {
    name.strip_suffix(".pdf").or_else(|| name.strip_suffix(".PDF")).unwrap_or(name)
}

/// "Lease (pages 2-3).pdf" for the pages split out of "Lease.pdf". `pages` are 0-based.
pub fn split_name(name: &str, pages: &[usize]) -> String {
    let mut sorted = pages.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < sorted.len() {
        let start = sorted[i];
        let mut end = start;
        while i + 1 < sorted.len() && sorted[i + 1] == end + 1 {
            i += 1;
            end = sorted[i];
        }
        parts.push(if start == end { format!("{}", start + 1) } else { format!("{}-{}", start + 1, end + 1) });
        i += 1;
    }
    let word = if sorted.len() == 1 { "page" } else { "pages" };
    format!("{} ({word} {}).pdf", stem(name), parts.join(", "))
}

pub fn format_bytes(n: u64) -> String {
    if n < 1024 {
        format!("{n} B")
    } else if n < 1024 * 1024 {
        format!("{:.0} KB", n as f64 / 1024.0)
    } else {
        format!("{:.1} MB", n as f64 / (1024.0 * 1024.0))
    }
}

/// A folder with the home folder shown as `~`.
pub fn home_short(dir: &str) -> String {
    match dirs::home_dir().map(|h| h.display().to_string()) {
        Some(h) if dir.starts_with(&h) => format!("~{}", &dir[h.len()..]),
        _ => dir.to_string(),
    }
}

/// "14:05" today, else "3 Dec" this year, else "3 Dec 2025". Local time.
pub fn when(ms: u64) -> String {
    let secs = (ms / 1000) as libc::time_t;
    let local = |t: libc::time_t| {
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        // localtime_r only fills `tm`.
        unsafe { libc::localtime_r(&t, &mut tm) };
        tm
    };
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as libc::time_t;
    let (a, b) = (local(secs), local(now));
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let month = MONTHS[a.tm_mon.clamp(0, 11) as usize];
    if a.tm_year == b.tm_year && a.tm_yday == b.tm_yday {
        format!("{:02}:{:02}", a.tm_hour, a.tm_min)
    } else if a.tm_year == b.tm_year {
        format!("{} {month}", a.tm_mday)
    } else {
        format!("{} {month} {}", a.tm_mday, a.tm_year + 1900)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_like_the_web_app() {
        assert_eq!(pdf_name("a/b\\c.PDF"), "a b c.pdf");
        assert_eq!(pdf_name("   "), "Untitled.pdf");
        assert_eq!(split_name("Offer.pdf", &[1, 2]), "Offer (pages 2-3).pdf");
        assert_eq!(split_name("Offer.pdf", &[4]), "Offer (page 5).pdf");
        assert_eq!(split_name("Offer.pdf", &[0, 2, 3]), "Offer (pages 1, 3-4).pdf");
    }
}
