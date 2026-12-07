use std::collections::HashMap;
use std::time::SystemTime;

use chrono::NaiveDate;
use chrono_tz::Tz;

use crate::expand::{Instance, expand};
use crate::ics::{self, Feed};
use crate::settings::Calendar;
use crate::sync::{self, Done};

#[derive(Default)]
pub struct Entry {
    pub feed: Feed,
    /// When the feed last came from the server, or the cache file's time.
    pub synced: Option<SystemTime>,
    pub error: Option<String>,
    pub loading: bool,
}

/// Feeds by link. `version` changes whenever a feed changes, so views know to expand again.
#[derive(Default)]
pub struct Store {
    entries: HashMap<String, Entry>,
    pub version: u64,
}

impl Store {
    pub fn from_cache(cals: &[Calendar]) -> Store {
        let mut s = Store::default();
        for c in cals {
            s.load_cache(&c.url);
        }
        s
    }

    pub fn load_cache(&mut self, url: &str) {
        let e = self.entries.entry(url.to_string()).or_default();
        if let Some((text, at)) = sync::read_cache(url) {
            e.feed = ics::parse(&text);
            e.synced = Some(at);
        }
        self.version += 1;
    }

    pub fn get(&self, url: &str) -> Option<&Entry> {
        self.entries.get(url)
    }

    pub fn mark_loading(&mut self, url: &str) {
        self.entries.entry(url.to_string()).or_default().loading = true;
        self.version += 1;
    }

    pub fn apply(&mut self, done: Done) {
        let e = self.entries.entry(done.url).or_default();
        e.loading = false;
        match done.result {
            Ok(text) => {
                e.feed = ics::parse(&text);
                e.synced = Some(SystemTime::now());
                e.error = None;
            }
            Err(err) => e.error = Some(err),
        }
        self.version += 1;
    }

    pub fn remove(&mut self, url: &str) {
        self.entries.remove(url);
        self.version += 1;
    }

    /// Links whose feed is missing or older than `sync::stale_after`.
    pub fn stale(&self, cals: &[Calendar]) -> Vec<String> {
        let now = SystemTime::now();
        cals.iter()
            .filter(|c| !crate::notes::is_builtin(&c.url))
            .filter(|c| {
                let synced = self.get(&c.url).and_then(|e| e.synced);
                !synced.is_some_and(|t| {
                    now.duration_since(t)
                        .is_ok_and(|age| age < sync::stale_after(&c.url))
                })
            })
            .map(|c| c.url.clone())
            .collect()
    }

    /// Occurrences from the turned-on calendars on the days `from..to`, sorted.
    pub fn instances(
        &self,
        cals: &[Calendar],
        from: NaiveDate,
        to: NaiveDate,
        local: Tz,
    ) -> Vec<Instance> {
        let mut all: Vec<Instance> = cals
            .iter()
            .enumerate()
            .filter(|(_, c)| c.on)
            .filter_map(|(i, c)| Some(expand(&self.get(&c.url)?.feed, i, from, to, local)))
            .flatten()
            .collect();
        all.sort_by(|a, b| (!a.all_day, a.start, &a.title).cmp(&(!b.all_day, b.start, &b.title)));
        all
    }
}
