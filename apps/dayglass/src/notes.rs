//! Pages with a date from the Notes app, as a built-in calendar. Dayglass only reads the page files.
//! Notes makes every change. The fields come from `apps/soroi-notes/src/plan.rs`. While connected to
//! Soroi, the dated pages of Soroi Notes join them from the last Soroi download. Those change on the server.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::SystemTime;

use chrono::{Duration, NaiveDate, NaiveTime};
use serde_json::Value;

use crate::ics::{Event, Stamp};
use crate::local;

/// The settings link of the Notes calendar.
pub const URL: &str = "notes:";
pub const NAME: &str = "Notes";
const UID: &str = "note:";
const SOROI_UID: &str = "soroi-task:";
/// The start of the page text, for the hover card.
const EXCERPT: usize = 200;

pub fn is_notes(url: &str) -> bool {
    url == URL
}

/// The calendars that live on this computer and have nothing to sync.
pub fn is_builtin(url: &str) -> bool {
    is_notes(url) || local::is_local(url)
}

/// The Notes page behind an event.
pub fn page_id(uid: &str) -> Option<&str> {
    uid.strip_prefix(UID)
}

pub fn soroi_uid(page_id: &str) -> String {
    format!("{SOROI_UID}{page_id}")
}

/// The Soroi Notes page behind an event.
pub fn soroi_page_id(uid: &str) -> Option<&str> {
    uid.strip_prefix(SOROI_UID)
}

fn dir() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("soroi-notes").join("pages"))
}

pub fn in_use() -> bool {
    dir().is_some_and(|d| d.is_dir())
}

/// Notes writes each page with a rename, so the folder's time changes with every save.
fn stamp() -> Option<SystemTime> {
    std::fs::metadata(dir()?).ok()?.modified().ok()
}

/// Changes whenever a built-in calendar does.
pub type Stamps = (Option<SystemTime>, Option<SystemTime>, Option<SystemTime>);

pub fn stamps() -> Stamps {
    (local::changed(), stamp(), crate::soroi::cache_stamp())
}

/// Every page with a date, here and on Soroi, as an iCalendar feed.
pub fn read() -> Option<(String, SystemTime)> {
    let today = crate::app::now().date();
    let mut events: Vec<Event> = crate::soroi::read_cache()
        .tasks
        .iter()
        .filter_map(|t| {
            // A late task shows on today, at any time, until someone ticks it off.
            let when = if t.late {
                serde_json::json!({ "date": today.to_string() })
            } else {
                t.when.clone()
            };
            let page = serde_json::json!({
                "id": t.page_id, "title": t.title, "when": when, "done": t.done,
            });
            let mut e = event(&page, SOROI_UID)?;
            let due = t.when["date"]
                .as_str()
                .and_then(|d| d.parse::<NaiveDate>().ok());
            if let Some(due) = due.filter(|_| t.late) {
                e.description = format!("Due {}", due.format("%-d %B"));
            }
            Some(e)
        })
        .collect();
    let entries = dir().and_then(|d| std::fs::read_dir(d).ok());
    for entry in entries.into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        // Most pages have no date. The text check skips them without a parse.
        let event = std::fs::read_to_string(&path)
            .ok()
            .filter(|t| t.contains("\"date\""))
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .and_then(|v| event(&v, UID));
        events.extend(event);
    }
    let at = stamp()
        .max(crate::soroi::cache_stamp())
        .unwrap_or(SystemTime::now());
    Some((local::to_ics(NAME, &events), at))
}

fn event(page: &Value, uid: &str) -> Option<Event> {
    let w = &page["when"];
    let date = |k: &str| w[k].as_str()?.parse::<NaiveDate>().ok();
    let time = |k: &str| NaiveTime::parse_from_str(w[k].as_str()?, "%H:%M").ok();
    let day = date("date")?;
    let start_time = time("time");
    let last = date("endDate").unwrap_or(day).max(day);
    // Page times are wall times on this computer, so they carry no zone.
    let (start, end) = match start_time {
        None => (
            Stamp::Date(day),
            Some(Stamp::Date(last + Duration::days(1))),
        ),
        Some(t) => (
            Stamp::Zoned(day.and_time(t), None),
            time("endTime")
                .map(|e| last.and_time(e))
                .filter(|e| *e > day.and_time(t))
                .map(|e| Stamp::Zoned(e, None)),
        ),
    };
    let title = page["title"].as_str().unwrap_or("").trim();
    let mut text = String::new();
    plain_text(&page["doc"], &mut text);
    let remind = w["remind"].as_u64().and_then(|m| u32::try_from(m).ok());
    Some(Event {
        uid: format!("{uid}{}", page["id"].as_str()?),
        summary: if title.is_empty() { "Untitled" } else { title }.to_string(),
        description: text.trim().to_string(),
        start: Some(start),
        end,
        alarm: remind.map(|m| local::alarm(m, start_time.is_none())),
        done: page["done"].as_bool(),
        ..Event::default()
    })
}

/// The first words of the page, one line per block.
fn plain_text(node: &Value, out: &mut String) {
    if out.len() >= EXCERPT {
        return;
    }
    if let Some(t) = node["text"].as_str() {
        out.extend(t.chars().take(EXCERPT));
    }
    for child in node["content"].as_array().into_iter().flatten() {
        plain_text(child, out);
        let block = child["content"].is_array() && child["type"] != "text";
        if block && !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
    }
}

/// Runs Notes with these arguments. A Notes that already runs takes the request.
fn run(args: &[&str], token: Option<&str>) {
    let mut cmd = Command::new("soroi-notes");
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::null());
    if let Some(t) = token {
        cmd.env("XDG_ACTIVATION_TOKEN", t);
    }
    start(cmd);
}

/// Starts a program in its own process group, so it stays when this one closes.
pub fn start(mut cmd: Command) {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    match cmd.spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
        }
        Err(e) => eprintln!(
            "dayglass: cannot run {}: {e}",
            cmd.get_program().to_string_lossy()
        ),
    }
}

pub fn open(id: &str) {
    run(&["--open", id], None);
}

pub fn open_with(id: &str, token: Option<&str>) {
    run(&["--open", id], token);
}

pub fn set_done(id: &str, done: bool) {
    run(&[if done { "--done" } else { "--undone" }, id], None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn at(d: u32, h: u32, m: u32) -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, d)
            .unwrap()
            .and_hms_opt(h, m, 0)
            .unwrap()
    }

    /// The JSON is what `soroi-notes` writes, see `Plan::to_json` there.
    fn page(when: Value, done: Value) -> Value {
        json!({
            "id": "p1", "title": "Dinner at Lore", "when": when, "done": done,
            "doc": { "type": "doc", "content": [
                { "type": "paragraph", "content": [{ "type": "text", "text": "Bring wine" }] },
                { "type": "paragraph", "content": [{ "type": "text", "text": "Table for four" }] },
            ] },
        })
    }

    #[test]
    fn an_event_page_keeps_its_times_and_reminder() {
        let when = json!({ "date": "2026-12-03", "time": "19:00", "endDate": "2026-12-03", "endTime": "21:30", "remind": 10 });
        let e = event(&page(when, Value::Null), UID).unwrap();
        assert_eq!(page_id(&e.uid), Some("p1"));
        assert_eq!(e.start, Some(Stamp::Zoned(at(3, 19, 0), None)));
        assert_eq!(e.end, Some(Stamp::Zoned(at(3, 21, 30), None)));
        assert_eq!(e.alarm, Some(Duration::minutes(-10)));
        assert_eq!(e.description, "Bring wine\nTable for four");
        assert_eq!(e.done, None);
        // The feed text gives back the same event.
        let back = crate::ics::parse(&local::to_ics(NAME, std::slice::from_ref(&e)));
        assert_eq!(back.name.as_deref(), Some("Notes"));
        let b = &back.events[0];
        assert_eq!(
            (&b.start, &b.end, b.alarm, b.done),
            (&e.start, &e.end, e.alarm, e.done)
        );
        assert_eq!(b.description, e.description);
    }

    #[test]
    fn tasks_and_whole_days_need_no_end() {
        let when = json!({ "date": "2026-12-03", "time": "09:00", "endDate": null, "endTime": null, "remind": null });
        let e = event(&page(when, json!(false)), UID).unwrap();
        assert_eq!((e.end, e.alarm, e.done), (None, None, Some(false)));
        let when = json!({ "date": "2026-12-03", "time": null, "endDate": "2026-12-05", "endTime": null, "remind": 0 });
        let e = event(&page(when, json!(true)), UID).unwrap();
        assert_eq!(
            e.start,
            Some(Stamp::Date(NaiveDate::from_ymd_opt(2026, 12, 3).unwrap()))
        );
        assert_eq!(
            e.end,
            Some(Stamp::Date(NaiveDate::from_ymd_opt(2026, 12, 6).unwrap()))
        );
        assert_eq!((e.alarm, e.done), (Some(Duration::hours(9)), Some(true)));
        let back = crate::ics::parse(&local::to_ics(NAME, &[e]));
        assert_eq!(back.events[0].done, Some(true));
    }

    #[test]
    fn pages_without_a_date_are_no_events() {
        assert!(event(&page(Value::Null, json!(false)), UID).is_none());
        assert!(event(&page(json!({ "date": "soon" }), Value::Null), UID).is_none());
        assert!(event(&json!({ "id": "p1", "title": "Old page" }), UID).is_none());
    }
}
