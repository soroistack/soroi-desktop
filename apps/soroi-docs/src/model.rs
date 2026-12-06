//! A document on this computer: its body, page size and sync state.

use crate::doc::Doc;
use crate::layout::PageSize;

pub const DEFAULT_TITLE: &str = "Untitled document";

/// Sync state with the Soroi web app. A document never synced has no base.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SyncState {
    /// The server's `updatedAt` at the last sync.
    pub base: Option<String>,
    /// Changed here since the last sync.
    pub dirty: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub id: String,
    pub title: String,
    pub doc: Doc,
    pub page_size: PageSize,
    /// Milliseconds since the epoch of the last change here.
    pub updated: u64,
    /// Counts changes in this run of the app. Sync uses it to see edits made while it ran.
    pub rev: u64,
    pub sync: SyncState,
    /// The id of the public read-only link on the server, as last seen here.
    pub share_id: Option<String>,
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub fn random_u64() -> u64 {
    use std::io::Read;
    let mut buf = [0u8; 8];
    if std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut buf)).is_ok() {
        return u64::from_le_bytes(buf);
    }
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    h.finish()
}

/// A random UUID v4. The web app keeps the same id, so a synced document has one id everywhere.
pub fn new_id() -> String {
    let (a, b) = (random_u64(), random_u64());
    let hi = (a & 0xffff_ffff_ffff_0fff) | 0x4000;
    let lo = (b & 0x3fff_ffff_ffff_ffff) | 0x8000_0000_0000_0000;
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        hi >> 32,
        (hi >> 16) & 0xffff,
        hi & 0xffff,
        lo >> 48,
        lo & 0xffff_ffff_ffff
    )
}

/// Milliseconds since 1970 of a UTC time like `2026-12-06T19:09:34.195Z`.
pub fn ms_of_iso(s: &str) -> Option<u64> {
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    let (hh, mm, ss) = (n(11..13)?, n(14..16)?, n(17..19)?);
    let ms = s.get(19..).and_then(|r| r.strip_prefix('.')).map_or(0, |r| r.chars().take_while(char::is_ascii_digit).collect::<String>().get(..3).and_then(|v| v.parse().ok()).unwrap_or(0));
    // Days from civil date, Howard Hinnant's algorithm.
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(((days * 24 + hh) * 60 + mm) * 60 + ss).ok().map(|t| t * 1000 + ms)
}

impl Document {
    pub fn new(title: &str) -> Document {
        Document {
            id: new_id(),
            title: title.to_string(),
            doc: Doc::default(),
            page_size: PageSize::A4,
            updated: now_ms(),
            rev: 0,
            sync: SyncState::default(),
            share_id: None,
        }
    }

    /// Marks a change: newer, a new revision, and not synced yet.
    pub fn touch(&mut self) {
        self.updated = now_ms();
        self.rev += 1;
        self.sync.dirty = true;
    }

    /// The title, or the first line of text, for lists and file names.
    pub fn shown_title(&self) -> String {
        let t = self.title.trim();
        if !t.is_empty() {
            return t.to_string();
        }
        DEFAULT_TITLE.to_string()
    }

    pub fn excerpt(&self) -> String {
        let text = self.doc.plain_text();
        let line: String = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").chars().take(120).collect();
        line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_server_times() {
        assert_eq!(ms_of_iso("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(ms_of_iso("2026-12-06T19:09:34.195Z"), Some(1_796_584_174_195));
        assert_eq!(ms_of_iso("2024-02-29T00:00:01Z"), Some(1_709_164_801_000));
        assert_eq!(ms_of_iso("soon"), None);
    }
}
