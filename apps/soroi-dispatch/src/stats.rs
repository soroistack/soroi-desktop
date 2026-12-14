//! The numbers on the Stats screen: tasks from the board and its history, tokens from Claude Code's logs.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::history::Record;
use crate::tokens::{Counts, Row, day_of};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Range {
    Today,
    Week,
    Month,
    All,
}

impl Range {
    pub const ALL: [Range; 4] = [Range::Today, Range::Week, Range::Month, Range::All];

    pub fn label(self) -> &'static str {
        match self {
            Range::Today => "Today",
            Range::Week => "7 days",
            Range::Month => "30 days",
            Range::All => "All time",
        }
    }
}

/// Where tokens went: Dispatch tasks, Claude Code in a terminal, or anything else (scripts,
/// background jobs, Dispatch cards from before it kept a history).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Source {
    Dispatch,
    Terminal,
    Other,
}

impl Source {
    pub const ALL: [Source; 3] = [Source::Dispatch, Source::Terminal, Source::Other];

    pub fn label(self) -> &'static str {
        match self {
            Source::Dispatch => "Dispatch",
            Source::Terminal => "Terminal",
            Source::Other => "Other",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Day {
    pub day: i64,
    pub done: usize,
    pub started: usize,
    /// Weighted tokens per source, in `Source::ALL` order.
    pub usage: [f64; 3],
    /// Chats (Claude Code sessions) with token use that day, per source.
    pub chats: [usize; 3],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub done: usize,
    pub started: usize,
    /// The middle time from start to Done, in seconds. None: no task with both times.
    pub median_done: Option<i64>,
    pub tokens: Counts,
    /// What the tokens would cost on the Claude API, in US dollars.
    pub api_price: f64,
    /// What the subscriptions cost for the days of the range, in US dollars.
    pub paid: f64,
    pub by_source: [Counts; 3],
    /// Chats (Claude Code sessions) with token use in the range, per source.
    pub chats: [usize; 3],
    /// The bars of the charts, oldest first. Today shows the last 7 days.
    pub days: Vec<Day>,
    /// Dispatch tasks by weighted tokens in the range, most first.
    pub tasks: Vec<(String, f64)>,
    /// Models by weighted tokens, most first.
    pub models: Vec<(String, f64)>,
    /// Logins by tasks done, most first.
    pub logins: Vec<(String, usize)>,
}

/// The days the range covers, first and last, as local day numbers.
pub fn span(range: Range, today: i64, first: i64) -> (i64, i64) {
    match range {
        Range::Today => (today, today),
        Range::Week => (today - 6, today),
        Range::Month => (today - 29, today),
        Range::All => (first.min(today), today),
    }
}

/// `monthly`: what all logins' plans cost together per month, in US dollars.
pub fn summary(range: Range, now: i64, records: &[Record], rows: &[Row], default_login: &str, monthly: f64) -> Summary {
    let today = day_of(now);
    let first = records
        .iter()
        .filter(|r| r.created > 0)
        .map(|r| day_of(r.created))
        .chain(rows.iter().map(|r| r.day))
        .min()
        .unwrap_or(today);
    let (from, to) = span(range, today, first);
    let inside = |d: i64| d >= from && d <= to;
    let dispatch: HashSet<&str> = records.iter().map(|r| r.session.as_str()).filter(|s| !s.is_empty()).collect();
    let source = |r: &Row| {
        if dispatch.contains(r.session.as_str()) {
            Source::Dispatch
        } else if r.entrypoint == "cli" {
            Source::Terminal
        } else {
            Source::Other
        }
    };
    // The chart shows at least a week, so Today has days to compare with, and at most 60 days.
    let chart_from = from.min(to - 6).max(to - 59);
    let mut days: BTreeMap<i64, Day> = (chart_from..=to).map(|d| (d, Day { day: d, ..Day::default() })).collect();
    let mut s = Summary { paid: monthly * (to - from + 1) as f64 / (365.25 / 12.0), ..Summary::default() };
    let mut waits = Vec::new();
    let mut logins: HashMap<String, usize> = HashMap::new();
    for r in records {
        let started = (r.created > 0).then(|| day_of(r.created));
        if let Some(d) = started {
            if inside(d) {
                s.started += 1;
            }
            if let Some(x) = days.get_mut(&d) {
                x.started += 1;
            }
        }
        if r.done <= 0 {
            continue;
        }
        let d = day_of(r.done);
        if let Some(x) = days.get_mut(&d) {
            x.done += 1;
        }
        if !inside(d) {
            continue;
        }
        s.done += 1;
        if r.created > 0 && r.created < r.done {
            waits.push(r.done - r.created);
        }
        let login = if r.login.is_empty() { default_login } else { &r.login };
        *logins.entry(login.to_string()).or_default() += 1;
    }
    waits.sort_unstable();
    s.median_done = waits.get(waits.len() / 2).copied();
    let mut models: HashMap<String, f64> = HashMap::new();
    let titles: HashMap<&str, &str> =
        records.iter().filter(|r| !r.session.is_empty()).map(|r| (r.session.as_str(), r.title.as_str())).collect();
    let mut tasks: HashMap<&str, f64> = HashMap::new();
    let mut day_chats: HashSet<(i64, &str)> = HashSet::new();
    let mut chats: HashSet<&str> = HashSet::new();
    for r in rows {
        let src = source(r) as usize;
        let new_today = !r.session.is_empty() && day_chats.insert((r.day, r.session.as_str()));
        if let Some(x) = days.get_mut(&r.day) {
            x.usage[src] += r.counts.weighted();
            if new_today {
                x.chats[src] += 1;
            }
        }
        if !inside(r.day) {
            continue;
        }
        if !r.session.is_empty() && chats.insert(r.session.as_str()) {
            s.chats[src] += 1;
        }
        s.tokens.add(&r.counts);
        s.api_price += r.counts.dollars(&r.model);
        s.by_source[src].add(&r.counts);
        *models.entry(crate::format::model_name(&r.model)).or_default() += r.counts.weighted();
        if let Some(title) = titles.get(r.session.as_str()) {
            *tasks.entry(title).or_default() += r.counts.weighted();
        }
    }
    s.days = days.into_values().collect();
    s.tasks = by_value(tasks.into_iter().map(|(k, v)| (k.to_string(), v)).collect());
    s.logins = sorted(logins);
    s.models = by_value(models.into_iter().collect());
    s
}

fn by_value(v: Vec<(String, f64)>) -> Vec<(String, f64)> {
    let mut v: Vec<(String, f64)> = v.into_iter().filter(|(_, w)| *w > 0.0).collect();
    v.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v
}

fn sorted(m: HashMap<String, usize>) -> Vec<(String, usize)> {
    let mut v: Vec<(String, usize)> = m.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v
}

/// A big count, short: `950`, `12.4 k`, `3.1 M`, `1.2 B`.
pub fn short(n: f64) -> String {
    let n = n.max(0.0);
    let (v, unit) = match n {
        x if x >= 1e9 => (x / 1e9, " B"),
        x if x >= 1e6 => (x / 1e6, " M"),
        x if x >= 1e3 => (x / 1e3, " k"),
        x => return format!("{x:.0}"),
    };
    if v >= 100.0 { format!("{v:.0}{unit}") } else { format!("{v:.1}{unit}") }
}

/// A time span, short: `45 m`, `3 h 20 m`, `2 d 4 h`.
pub fn span_text(secs: i64) -> String {
    let m = secs.max(0) / 60;
    match m {
        0..60 => format!("{m} m"),
        60..1440 if m % 60 == 0 => format!("{} h", m / 60),
        60..1440 => format!("{} h {} m", m / 60, m % 60),
        _ if m / 60 % 24 == 0 => format!("{} d", m / 1440),
        _ => format!("{} d {} h", m / 1440, m / 60 % 24),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn rec(id: u64, created: i64, done: i64, session: &str) -> Record {
        Record {
            id,
            title: format!("t{id}"),
            cwd: PathBuf::from("/x/app"),
            login: String::new(),
            session: session.into(),
            created,
            done,
            from_log: false,
        }
    }

    fn row(day: i64, session: &str, entry: &str, output: u64) -> Row {
        Row {
            day,
            session: session.into(),
            entrypoint: entry.into(),
            model: "claude-opus-5-5".into(),
            counts: Counts { requests: 1, output, ..Counts::default() },
        }
    }

    #[test]
    fn counts_tasks_and_tokens_in_range() {
        // Local noon, so the hours before it stay on the same day.
        let base = 1_796_600_000;
        let now = day_of(base) * 86_400 - crate::usage::local(base).tm_gmtoff + 43_200;
        let today = day_of(now);
        let records = vec![
            rec(1, now - 3600, now - 60, "s1"),
            rec(2, now - 7200, 0, "s2"),
            rec(3, now - 10 * 86_400, now - 9 * 86_400, ""),
        ];
        // The second s1 row (another model) is still the same chat.
        let rows = vec![
            row(today, "s1", "sdk-cli", 10),
            row(today, "s1", "sdk-cli", 0),
            row(today, "t", "cli", 20),
            row(today - 9, "j", "sdk-cli", 30),
        ];
        let s = summary(Range::Today, now, &records, &rows, "claudep", 100.0);
        assert_eq!((s.done, s.started), (1, 2));
        assert_eq!(s.median_done, Some(3540));
        assert_eq!(s.tokens.output, 30);
        assert_eq!((s.by_source[0].output, s.by_source[1].output, s.by_source[2].output), (10, 20, 0));
        assert_eq!(s.days.len(), 7);
        assert_eq!(s.days.last().map(|d| (d.done, d.started)), Some((1, 2)));
        assert_eq!(s.logins, vec![("claudep".to_string(), 1)]);
        assert_eq!(s.models[0].0, "Opus 5.5");
        assert_eq!(s.tasks, vec![("t1".to_string(), 50.0)]);
        assert_eq!(s.chats, [1, 1, 0]);
        // 30 Opus 5.5 output tokens at $20 per million; one day of a $100 a month plan.
        assert!((s.api_price - 30.0 * 20.0 / 1e6).abs() < 1e-12);
        assert!((s.paid - 100.0 * 12.0 / 365.25).abs() < 1e-9);
        assert_eq!(s.days.last().map(|d| d.chats), Some([1, 1, 0]));
        let all = summary(Range::All, now, &records, &rows, "claudep", 100.0);
        assert_eq!((all.done, all.started, all.tokens.output), (2, 3, 60));
        assert_eq!(all.days.len(), 11);
        assert_eq!(all.by_source[2].output, 30);
        assert_eq!(all.chats, [1, 1, 1]);
    }

    #[test]
    fn short_numbers() {
        assert_eq!(short(950.0), "950");
        assert_eq!(short(12_400.0), "12.4 k");
        assert_eq!(short(3_100_000.0), "3.1 M");
        assert_eq!(short(250_000_000.0), "250 M");
        assert_eq!(span_text(45 * 60), "45 m");
        assert_eq!(span_text(200 * 60), "3 h 20 m");
        assert_eq!(span_text(2 * 86_400 + 4 * 3600), "2 d 4 h");
    }
}
