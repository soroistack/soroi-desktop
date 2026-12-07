//! Downloads calendar feeds and keeps the last good copy on disk, so the app opens with data offline.

use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::{Duration, SystemTime};

use crate::{demo, ics};

/// Feeds older than this are fetched again.
pub const STALE: Duration = Duration::from_secs(10 * 60);

/// Soroi calendars refresh more often: one small request brings every calendar, and an event
/// added on the web or phone should show here within a minute.
pub const SOROI_STALE: Duration = Duration::from_secs(60);

pub fn stale_after(url: &str) -> Duration {
    if crate::soroi::is_soroi(url) {
        SOROI_STALE
    } else {
        STALE
    }
}

pub struct Done {
    pub url: String,
    pub result: Result<String, String>,
}

/// Makes the links people paste work. `webcal://` becomes `https://`. A Google embed link or a bare
/// calendar ID becomes the calendar's public iCal link, which works only for public calendars.
pub fn normalize(input: &str) -> String {
    let s = input.trim();
    if let Some(rest) = s.strip_prefix("webcal://") {
        return format!("https://{rest}");
    }
    if s.contains("calendar.google.com/calendar/embed")
        && let Some(src) = s.split(['?', '&']).find_map(|p| p.strip_prefix("src="))
    {
        return google_public(src);
    }
    let is_id = !s.contains('/') && !s.contains(' ') && s.contains('@');
    if is_id {
        google_public(&s.replace('@', "%40").replace('#', "%23"))
    } else {
        s.to_string()
    }
}

fn google_public(id: &str) -> String {
    format!("https://calendar.google.com/calendar/ical/{id}/public/basic.ics")
}

fn cache_dir() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join("dayglass"))
}

/// FNV-1a of the link. The file name must not contain the secret link itself.
fn cache_path(url: &str) -> Option<PathBuf> {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in url.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    Some(cache_dir()?.join(format!("{h:016x}.ics")))
}

pub fn read_cache(url: &str) -> Option<(String, SystemTime)> {
    if crate::local::is_local(url) {
        return crate::local::read();
    }
    if crate::notes::is_notes(url) {
        return crate::notes::read();
    }
    if demo::is_demo(url) {
        return Some((demo::feed(url), SystemTime::now()));
    }
    let p = cache_path(url)?;
    let text = std::fs::read_to_string(&p).ok()?;
    let at = std::fs::metadata(&p)
        .and_then(|m| m.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH);
    Some((text, at))
}

pub fn write_cache(url: &str, text: &str) {
    let Some(p) = cache_path(url) else { return };
    let tmp = p.with_extension("tmp");
    let ok = p
        .parent()
        .is_some_and(|d| std::fs::create_dir_all(d).is_ok())
        && std::fs::write(&tmp, text).is_ok()
        && std::fs::rename(&tmp, &p).is_ok();
    if !ok {
        eprintln!("dayglass: cannot write cache {}", p.display());
    }
}

pub fn remove_cache(url: &str) {
    if let Some(p) = cache_path(url) {
        let _ = std::fs::remove_file(p);
    }
}

/// Downloads a feed and saves it to the cache. Local paths and `file://` links are read from disk.
pub fn fetch(url: &str) -> Result<String, String> {
    if demo::is_demo(url) {
        return Ok(demo::feed(url));
    }
    if crate::soroi::is_soroi(url) {
        return crate::soroi::fetch_feed(url);
    }
    let text = if let Some(path) = url
        .strip_prefix("file://")
        .or(url.starts_with('/').then_some(url))
    {
        std::fs::read_to_string(path).map_err(|e| e.to_string())?
    } else {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .user_agent(concat!("dayglass/", env!("CARGO_PKG_VERSION")))
            .http_status_as_error(false)
            .build()
            .new_agent();
        let mut resp = agent.get(url).call().map_err(|e| short(&e.to_string()))?;
        let status = resp.status().as_u16();
        if status != 200 {
            return Err(match status {
                401 | 403 | 404 => format!("HTTP {status}: the link is wrong or no longer shared"),
                _ => format!("HTTP {status}"),
            });
        }
        resp.body_mut()
            .with_config()
            .limit(32 * 1024 * 1024)
            .read_to_string()
            .map_err(|e| short(&e.to_string()))?
    };
    if !ics::looks_like_ics(&text) {
        return Err("Not an iCal feed. Use the link that ends in .ics".into());
    }
    write_cache(url, &text);
    Ok(text)
}

fn short(e: &str) -> String {
    e.chars().take(120).collect()
}

/// Fetches every link on one background thread and wakes the UI after each one.
pub fn spawn(urls: Vec<String>, tx: Sender<Done>, wake: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        for url in urls {
            let result = fetch(&url);
            if tx.send(Done { url, result }).is_err() {
                return;
            }
            wake();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasted_links_are_normalized() {
        assert_eq!(
            normalize(" webcal://p01-caldav.icloud.com/x.ics "),
            "https://p01-caldav.icloud.com/x.ics"
        );
        assert_eq!(
            normalize("someone@gmail.com"),
            "https://calendar.google.com/calendar/ical/someone%40gmail.com/public/basic.ics"
        );
        assert_eq!(
            normalize(
                "https://calendar.google.com/calendar/embed?src=abc%40group.calendar.google.com&ctz=Europe%2FTallinn"
            ),
            "https://calendar.google.com/calendar/ical/abc%40group.calendar.google.com/public/basic.ics"
        );
        let secret =
            "https://calendar.google.com/calendar/ical/me%40gmail.com/private-abc/basic.ics";
        assert_eq!(normalize(secret), secret);
    }
}
