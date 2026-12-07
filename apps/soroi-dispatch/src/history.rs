//! A record of every task, kept after cleanup deletes its card, so Stats can count it.
//! `history.jsonl` gets one line when you mark a task done and one when its card goes.
//! The last line per task id wins, and a card still on the board wins over all lines.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::model::{Column, Task};

#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub id: u64,
    pub title: String,
    pub cwd: PathBuf,
    pub login: String,
    pub session: String,
    /// 0: not known.
    pub created: i64,
    /// When the task went to Done. 0: it is not done.
    pub done: i64,
    /// Only the cleanup log knows this card: `done` is when cleanup deleted it.
    pub from_log: bool,
}

impl Record {
    pub fn of(t: &Task) -> Record {
        Record {
            id: t.id,
            title: t.title.clone(),
            cwd: t.cwd.clone(),
            login: t.account.clone(),
            session: t.session.clone().unwrap_or_default(),
            created: t.created,
            done: if t.column == Column::Done { t.entered } else { 0 },
            from_log: false,
        }
    }
}

fn dir() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("soroi-dispatch"))
}

pub fn write(t: &Task) {
    let Some(dir) = dir() else { return };
    let r = Record::of(t);
    let line = json!({
        "id": r.id, "title": r.title, "cwd": r.cwd, "login": r.login, "session": r.session,
        "created": r.created, "done": r.done,
    });
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("history.jsonl")) {
        let _ = writeln!(f, "{line}");
    }
}

/// Every task: the cards on the board, then the deleted ones from the history file and,
/// for cards deleted before it existed, from the cleanup log.
pub fn all(live: &[Task]) -> Vec<Record> {
    let dir = dir().unwrap_or_default();
    let text = std::fs::read_to_string(dir.join("history.jsonl")).unwrap_or_default();
    let log = std::fs::read_to_string(dir.join("cleanup.log")).unwrap_or_default();
    merge(live, &text, &log)
}

fn merge(live: &[Task], history: &str, log: &str) -> Vec<Record> {
    let mut by_id: BTreeMap<u64, Record> = BTreeMap::new();
    for (id, at, title, cwd) in from_log(log) {
        // Cleanup runs only on Done cards, so a deleted card was done by then.
        by_id.entry(id).or_insert(Record {
            id,
            title,
            cwd,
            login: String::new(),
            session: String::new(),
            created: 0,
            done: at,
            from_log: true,
        });
    }
    for l in history.lines() {
        let Ok(v) = serde_json::from_str::<Value>(l) else { continue };
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let n = |k: &str| v.get(k).and_then(Value::as_i64).unwrap_or_default();
        let Some(id) = v.get("id").and_then(Value::as_u64) else { continue };
        let r = Record {
            id,
            title: s("title"),
            cwd: PathBuf::from(s("cwd")),
            login: s("login"),
            session: s("session"),
            created: n("created"),
            done: n("done"),
            from_log: false,
        };
        by_id.insert(id, r);
    }
    for t in live {
        by_id.insert(t.id, Record::of(t));
    }
    // Ids count up as tasks are made, so a card with no start time started after the one before it.
    let mut last = 0;
    for r in by_id.values_mut() {
        if r.created == 0 {
            r.created = if last > 0 { last } else { r.done };
        }
        last = r.created;
    }
    by_id.into_values().collect()
}

/// Finds the Claude Code session of cards that lost it (from the cleanup log) by their title,
/// which is the first line of the first message. A session also gives the real start time, and
/// for a card from the log, its last activity as the time it was done.
pub fn enrich(records: &mut [Record], sessions: &[crate::tokens::Session]) {
    use std::collections::{HashMap, HashSet};
    let by_id: HashMap<&str, &crate::tokens::Session> = sessions.iter().map(|s| (s.id.as_str(), s)).collect();
    let mut used: HashSet<String> = records.iter().map(|r| r.session.clone()).filter(|s| !s.is_empty()).collect();
    let titles: Vec<(String, &crate::tokens::Session)> = sessions
        .iter()
        .filter(|s| s.entrypoint == "sdk-cli")
        .map(|s| (crate::model::title_from(&crate::model::without_tags(&s.prompt)), s))
        .collect();
    for r in records.iter_mut() {
        if r.session.is_empty() {
            let key = r.title.trim_end_matches('\u{2026}').trim();
            // Short titles like "fix it" match too many sessions.
            if key.chars().count() < 12 {
                continue;
            }
            let hit = titles
                .iter()
                .filter(|(t, s)| t.starts_with(key) && !used.contains(&s.id))
                .min_by_key(|(_, s)| if r.created > 0 { (s.first_at - r.created).abs() } else { -s.first_at })
                .map(|(_, s)| *s);
            let Some(s) = hit else { continue };
            used.insert(s.id.clone());
            r.session = s.id.clone();
            r.created = s.first_at;
            if r.from_log {
                r.done = s.last_at.min(r.done);
            }
        }
        if let Some(s) = by_id.get(r.session.as_str())
            && s.first_at > 0
            && (r.created == 0 || s.first_at < r.created)
        {
            r.created = s.first_at;
        }
    }
}

/// `2026-12-07 15:00 #72 title (~/Code)` lines, earliest per id: id, time, title, folder.
fn from_log(log: &str) -> Vec<(u64, i64, String, PathBuf)> {
    let mut out: BTreeMap<u64, (i64, String, PathBuf)> = BTreeMap::new();
    for l in log.lines().filter(|l| !l.starts_with(' ')) {
        let mut it = l.splitn(4, ' ');
        let (Some(date), Some(time), Some(id), Some(rest)) = (it.next(), it.next(), it.next(), it.next()) else {
            continue;
        };
        let Some(id) = id.strip_prefix('#').and_then(|i| i.parse::<u64>().ok()) else { continue };
        let Some(at) = local_time(date, time) else { continue };
        let (title, cwd) = match rest.rsplit_once(" (") {
            Some((t, c)) => (t.to_string(), crate::format::expand(c.trim_end_matches(')'))),
            None => (rest.to_string(), PathBuf::new()),
        };
        let e = out.entry(id).or_insert((at, title.clone(), cwd.clone()));
        if at < e.0 {
            *e = (at, title, cwd);
        }
    }
    out.into_iter().map(|(id, (at, t, c))| (id, at, t, c)).collect()
}

/// `2026-12-07` and `15:00` in local time, as Unix seconds.
fn local_time(date: &str, time: &str) -> Option<i64> {
    let mut d = date.split('-').map(|x| x.parse::<i32>().ok());
    let (y, m, day) = (d.next()??, d.next()??, d.next()??);
    let (h, mi) = time.split_once(':')?;
    let (h, mi) = (h.parse::<i32>().ok()?, mi.parse::<i32>().ok()?);
    // SAFETY: mktime only reads and normalises the struct we own.
    unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        (tm.tm_year, tm.tm_mon, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_isdst) = (y - 1900, m - 1, day, h, mi, -1);
        let t = libc::mktime(&mut tm) as i64;
        (t > 0).then_some(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_board_history_and_log() {
        let mut live = Task::new(5, "live", PathBuf::from("/a"), "p");
        live.created = 5000;
        let log = "2026-12-07 15:00 #2 old one… (~/Code)\n  removed: x\n2026-12-07 14:00 #2 old one… (~/Code)\n\
                   2026-12-07 16:00 #3 kept (/b)\n2026-12-07 16:00 #5 live (/a)\n";
        let history =
            r#"{"id":3,"title":"three","cwd":"/b","login":"claudep","session":"s3","created":3000,"done":3500}"#;
        let all = merge(&[live], history, log);
        assert_eq!(all.iter().map(|r| r.id).collect::<Vec<_>>(), vec![2, 3, 5]);
        let two = &all[0];
        assert_eq!(two.title, "old one…");
        assert_eq!(two.done, local_time("2026-12-07", "14:00").unwrap());
        assert_eq!(two.created, two.done);
        assert_eq!((all[1].session.as_str(), all[1].created, all[1].done), ("s3", 3000, 3500));
        assert_eq!((all[2].title.as_str(), all[2].done), ("live", 0));
    }

    #[test]
    fn finds_lost_sessions_by_title() {
        let ses = |id: &str, prompt: &str, first_at, last_at| crate::tokens::Session {
            id: id.into(),
            entrypoint: "sdk-cli".into(),
            prompt: prompt.into(),
            first_at,
            last_at,
        };
        let sessions = vec![
            ses("a", "[Image #1] fix the login form spacing on mobile\nmore", 100, 900),
            ses("b", "fix the login form spacing on mobile", 5000, 9000),
            ses("c", "short", 10, 20),
        ];
        let rec = |id, title: &str, created, done| Record {
            id,
            title: title.into(),
            cwd: PathBuf::new(),
            login: String::new(),
            session: String::new(),
            created,
            done,
            from_log: true,
        };
        let mut rs = vec![rec(1, "fix the login form spacing\u{2026}", 200, 7000), rec(2, "short", 0, 50)];
        enrich(&mut rs, &sessions);
        assert_eq!((rs[0].session.as_str(), rs[0].created, rs[0].done), ("a", 100, 900));
        assert_eq!(rs[1].session, "");
    }
}
