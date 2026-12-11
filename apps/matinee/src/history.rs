//! Where each file stopped, and the recent list. Kept in `~/.local/state/matinee/history`, one
//! line per file: position, length and last play time in seconds, the title of a link, then the
//! path or URL.

use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const KEEP: usize = 300;

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub source: String,
    /// The page title of a link, from mpv. Files show their file name instead.
    pub title: String,
    pub pos: f64,
    pub dur: f64,
    /// Unix seconds of the last play.
    pub at: u64,
}

impl Entry {
    /// Played to the end, or nearly: the next open starts at the beginning.
    pub fn finished(&self) -> bool {
        self.dur > 0.0 && (self.pos >= self.dur - 20.0 || self.pos / self.dur > 0.95)
    }

    /// Where the next open starts. Short starts do not count, the person only looked in.
    pub fn resume(&self) -> Option<f64> {
        (self.pos >= 10.0 && !self.finished()).then_some(self.pos)
    }

    /// The title for lists: the page title of a link, else the file name.
    pub fn name(&self) -> String {
        if crate::fmt::is_url(&self.source) && !self.title.is_empty() {
            self.title.clone()
        } else {
            crate::fmt::name(&self.source)
        }
    }

    pub fn progress(&self) -> f32 {
        if self.dur <= 0.0 {
            0.0
        } else if self.finished() {
            1.0
        } else {
            (self.pos / self.dur).clamp(0.0, 1.0) as f32
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct History {
    /// Newest first.
    pub entries: Vec<Entry>,
}

fn path() -> Option<PathBuf> {
    Some(dirs::state_dir().or_else(dirs::data_local_dir)?.join("matinee").join("history"))
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl History {
    pub fn load() -> History {
        path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| History::parse(&t)).unwrap_or_default()
    }

    /// Reads another history file, for screenshots of the recent list.
    pub fn from_file(p: &std::path::Path) -> History {
        std::fs::read_to_string(p).map(|t| History::parse(&t)).unwrap_or_default()
    }

    fn parse(text: &str) -> History {
        let mut entries: Vec<Entry> = text
            .lines()
            .filter_map(|l| {
                let mut it = l.splitn(5, '\t');
                let pos = it.next()?.parse().ok()?;
                let dur = it.next()?.parse().ok()?;
                let at = it.next()?.parse().ok()?;
                let title = it.next()?.to_string();
                let source = it.next()?.to_string();
                (!source.is_empty()).then_some(Entry { source, title, pos, dur, at })
            })
            .collect();
        entries.sort_by_key(|e| std::cmp::Reverse(e.at));
        History { entries }
    }

    fn serialize(&self) -> String {
        self.entries
            .iter()
            .map(|e| {
                format!("{:.1}\t{:.1}\t{}\t{}\t{}\n", e.pos, e.dur, e.at, e.title.replace(['\t', '\n'], " "), e.source)
            })
            .collect()
    }

    pub fn get(&self, source: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.source == source)
    }

    /// Records the position of `source` and moves it to the top. An empty title keeps the old one.
    pub fn set(&mut self, source: &str, title: &str, pos: f64, dur: f64) {
        let old = self.get(source).map(|e| e.title.clone()).unwrap_or_default();
        let title = if title.is_empty() { old } else { title.to_string() };
        self.entries.retain(|e| e.source != source);
        self.entries.insert(0, Entry { source: source.to_string(), title, pos, dur, at: now() });
        self.entries.truncate(KEEP);
    }

    pub fn remove(&mut self, source: &str) {
        self.entries.retain(|e| e.source != source);
    }

    /// The newest entries whose files still exist.
    pub fn recent(&self, n: usize) -> Vec<&Entry> {
        self.entries
            .iter()
            .filter(|e| crate::fmt::is_url(&e.source) || std::path::Path::new(&e.source).exists())
            .take(n)
            .collect()
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        let write = || -> std::io::Result<()> {
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let tmp = p.with_extension("tmp");
            std::fs::write(&tmp, self.serialize())?;
            std::fs::rename(tmp, &p)
        };
        if let Err(e) = write() {
            eprintln!("matinee: cannot save the history to {}: {e}", p.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(pos: f64, dur: f64) -> Entry {
        Entry { source: "a".into(), title: String::new(), pos, dur, at: 0 }
    }

    #[test]
    fn resume_rules() {
        assert_eq!(e(5.0, 3000.0).resume(), None);
        assert_eq!(e(600.0, 3000.0).resume(), Some(600.0));
        assert_eq!(e(2990.0, 3000.0).resume(), None);
        assert!(e(2990.0, 3000.0).finished());
        assert_eq!(e(2990.0, 3000.0).progress(), 1.0);
        assert_eq!(e(60.0, 0.0).resume(), Some(60.0));
    }

    #[test]
    fn round_trip_and_order() {
        let mut h = History::default();
        h.set("/a b/one.mkv", "", 12.5, 100.0);
        h.set("https://x.y/v?a=1\tb", "A\ttalk", 3.0, 0.0);
        h.set("/a b/one.mkv", "", 50.0, 100.0);
        assert_eq!(h.entries.len(), 2);
        assert_eq!(h.entries[0].source, "/a b/one.mkv");
        let back = History::parse(&h.serialize());
        assert_eq!(back.get("/a b/one.mkv").unwrap().pos, 50.0);
        assert_eq!(back.get("https://x.y/v?a=1\tb").unwrap().dur, 0.0);
        assert_eq!(back.get("https://x.y/v?a=1\tb").unwrap().title, "A talk");
        h.set("https://x.y/v?a=1\tb", "", 9.0, 0.0);
        assert_eq!(h.get("https://x.y/v?a=1\tb").unwrap().title, "A\ttalk");
        assert_eq!(History::parse("junk\n1\t2\n").entries.len(), 0);
    }
}
