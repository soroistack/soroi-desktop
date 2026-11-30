//! `dayglass --remind`: sends a desktop notification for each "Remind me" in the built-in calendars,
//! the events of Dayglass and the pages of Notes. One process runs per session.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration as StdDuration, Instant};

use chrono::{DateTime, Duration, NaiveDateTime, Utc};
use chrono_tz::Tz;

use crate::expand::{Instance, instant};
use crate::notify::{self, Event, Note, Shown};
use crate::settings::{Calendar, Hue};
use crate::store::Store;
use crate::{local, notes, tz};

const LOCK: &str = "dayglass-remind.lock";
/// How soon a change in a calendar counts.
const TICK: StdDuration = StdDuration::from_secs(5);
/// Reminders that were due while the computer was off or asleep still show within this time.
const LATE: Duration = Duration::hours(24);
const SNOOZE: Duration = Duration::minutes(10);

#[derive(Clone, Debug, PartialEq)]
struct Due {
    at: DateTime<Utc>,
    event: Instance,
}

#[derive(Clone, Debug, PartialEq)]
struct Snoozed {
    at: DateTime<Utc>,
    start: NaiveDateTime,
    uid: String,
}

/// What survives a restart: how far reminders are sent, and the snoozed ones.
#[derive(Clone, Debug, PartialEq)]
struct State {
    sent_until: DateTime<Utc>,
    snoozed: Vec<Snoozed>,
}

/// The built-in calendars. A hidden calendar still reminds.
fn calendars() -> Vec<Calendar> {
    [local::URL, notes::URL]
        .map(|url| Calendar {
            name: String::new(),
            url: url.into(),
            hue: Hue::Iris,
            on: true,
        })
        .to_vec()
}

/// Every reminder of the days around now, the first one first. Leads are one day at most.
fn upcoming(store: &Store, now: DateTime<Utc>, zone: Tz) -> Vec<Due> {
    let today = now.with_timezone(&zone).date_naive();
    let (from, to) = (today - Duration::days(3), today + Duration::days(3));
    let mut list: Vec<Due> = store
        .instances(&calendars(), from, to, zone)
        .into_iter()
        .filter_map(|event| {
            let at = instant(event.start + event.alarm?, zone);
            Some(Due { at, event })
        })
        .collect();
    list.sort_by_key(|d| d.at);
    list
}

impl State {
    /// The reminders to send now. Takes them off, so each goes out once.
    fn take(&mut self, list: &[Due], now: DateTime<Utc>) -> Vec<Due> {
        // A clock that moved back must not hold reminders until it catches up.
        let from = self.sent_until.min(now).max(now - LATE);
        let open = |d: &&Due| d.event.done != Some(true);
        let mut out: Vec<Due> = list
            .iter()
            .filter(|d| d.at > from && d.at <= now)
            .filter(open)
            .cloned()
            .collect();
        let (ready, waiting): (Vec<Snoozed>, Vec<Snoozed>) =
            self.snoozed.drain(..).partition(|s| s.at <= now);
        self.snoozed = waiting;
        // A snoozed event that moved, or lost its reminder, is not on the list any more.
        out.extend(ready.iter().filter_map(|s| {
            list.iter()
                .filter(open)
                .find(|d| d.event.uid == s.uid && d.event.start == s.start)
                .cloned()
        }));
        self.sent_until = now;
        out
    }

    fn next(&self, list: &[Due]) -> Option<DateTime<Utc>> {
        let due = list
            .iter()
            .map(|d| d.at)
            .filter(|at| *at > self.sent_until)
            .min();
        let snoozed = self.snoozed.iter().map(|s| s.at).min();
        [due, snoozed].into_iter().flatten().min()
    }

    fn parse(text: &str, now: DateTime<Utc>) -> State {
        let time = |s: &str| DateTime::from_timestamp(s.parse().ok()?, 0);
        let mut s = State {
            sent_until: now,
            snoozed: Vec::new(),
        };
        for line in text.lines() {
            let mut f = line.splitn(4, ' ');
            match (f.next(), f.next().and_then(time), f.next(), f.next()) {
                (Some("sent"), Some(at), ..) => s.sent_until = at.min(now),
                (Some("snooze"), Some(at), Some(start), Some(uid)) => {
                    if let Ok(start) = start.parse() {
                        let uid = uid.to_string();
                        s.snoozed.push(Snoozed { at, start, uid });
                    }
                }
                _ => {}
            }
        }
        s
    }

    fn serialize(&self) -> String {
        let mut out = format!("sent {}\n", self.sent_until.timestamp());
        for s in &self.snoozed {
            let start = s.start.format("%Y-%m-%dT%H:%M:%S");
            out.push_str(&format!("snooze {} {start} {}\n", s.at.timestamp(), s.uid));
        }
        out
    }

    fn path() -> Option<PathBuf> {
        let dir = dirs::state_dir().or_else(dirs::data_dir)?;
        Some(dir.join("dayglass").join("reminders"))
    }

    fn load(now: DateTime<Utc>) -> State {
        let text = State::path().and_then(|p| std::fs::read_to_string(p).ok());
        State::parse(&text.unwrap_or_default(), now)
    }

    fn save(&self) {
        let Some(p) = State::path() else { return };
        let write = || -> std::io::Result<()> {
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let tmp = p.with_extension("tmp");
            std::fs::write(&tmp, self.serialize())?;
            std::fs::rename(&tmp, &p)
        };
        if let Err(e) = write() {
            eprintln!("dayglass: cannot save {}: {e}", p.display());
        }
    }
}

/// Starts the reminder process when a built-in calendar has a reminder and none runs.
pub fn ensure(store: &Store, cals: &[Calendar]) {
    let any = cals
        .iter()
        .filter(|c| notes::is_builtin(&c.url))
        .filter_map(|c| store.get(&c.url))
        .any(|e| e.feed.events.iter().any(|e| e.alarm.is_some()));
    if !any || !crate::single::lock_free(LOCK) {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let mut cmd = Command::new(exe);
    cmd.arg("--remind")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    notes::start(cmd);
}

pub fn run() {
    if !crate::single::claim_lock(LOCK) {
        return;
    }
    let zone = tz::local();
    let mut state = State::load(Utc::now());
    let mut store = Store::from_cache(&calendars());
    let mut disk = notes::stamps();
    let mut list = upcoming(&store, Utc::now(), zone);
    let (mut listed, mut saved) = (Instant::now(), None::<Instant>);
    let mut unsent: Vec<Due> = Vec::new();
    let mut shown: HashMap<Shown, Due> = HashMap::new();
    let (tx, rx) = channel();
    notify::listen(tx);
    loop {
        let now = Utc::now();
        let stamps = notes::stamps();
        let changed = stamps != disk;
        if changed {
            disk = stamps;
            store = Store::from_cache(&calendars());
        }
        // The minute covers a new day and a clock that moved.
        if changed || listed.elapsed() > StdDuration::from_secs(60) {
            list = upcoming(&store, now, zone);
            listed = Instant::now();
        }
        let due = state.take(&list, now);
        let fired = !due.is_empty();
        unsent.extend(due);
        // No notification program may run yet right after login. The reminder then waits for it.
        unsent.retain(|d| match notify::send(&note(d, now, zone)) {
            Ok(id) => {
                shown.insert(id, d.clone());
                false
            }
            Err(e) => {
                eprintln!("dayglass: cannot show {}: {e}", d.event.title);
                now - d.at < LATE
            }
        });
        if fired || saved.is_none_or(|s| s.elapsed() > StdDuration::from_secs(60)) {
            state.save();
            saved = Some(Instant::now());
        }
        let wait = state
            .next(&list)
            .and_then(|at| (at - Utc::now()).to_std().ok())
            .map_or(TICK, |d| (d + StdDuration::from_millis(20)).min(TICK));
        match rx.recv_timeout(wait) {
            Ok(Event::Action { on, key, token }) => {
                let Some(d) = shown.get(&on) else { continue };
                act(d, &key, token.as_deref(), &mut state);
                state.save();
            }
            Err(RecvTimeoutError::Timeout) => {}
            // The signal thread never ends. Without it reminders still go out.
            Err(RecvTimeoutError::Disconnected) => std::thread::sleep(wait),
        }
    }
}

fn act(d: &Due, key: &str, token: Option<&str>, state: &mut State) {
    match (key, notes::page_id(&d.event.uid)) {
        ("snooze", _) => state.snoozed.push(Snoozed {
            at: Utc::now() + SNOOZE,
            start: d.event.start,
            uid: d.event.uid.clone(),
        }),
        ("done", Some(id)) => notes::set_done(id, true),
        ("default", Some(id)) => notes::open_with(id, token),
        ("default", None) => {
            let Ok(exe) = std::env::current_exe() else {
                return;
            };
            let mut cmd = Command::new(exe);
            let day = d.event.start.date().to_string();
            cmd.args(["--window", "--date", &day]);
            if let Some(t) = token {
                cmd.env("XDG_ACTIVATION_TOKEN", t);
            }
            notes::start(cmd);
        }
        _ => {}
    }
}

fn note(d: &Due, now: DateTime<Utc>, zone: Tz) -> Note {
    let e = &d.event;
    let page = notes::page_id(&e.uid).is_some();
    let mut actions = vec![("default", "Open"), ("snooze", "Snooze 10 min")];
    if page && e.done.is_some() {
        actions.push(("done", "Mark done"));
    }
    let mut body = when_text(e, now.with_timezone(&zone).naive_local());
    if !e.location.is_empty() {
        let place = e.location.lines().next().unwrap_or_default();
        body.push_str(&format!("\n{place}"));
    }
    Note {
        app: if page { "Notes" } else { "Dayglass" },
        icon: if page { "soroi-notes" } else { "dayglass" },
        title: e.title.clone(),
        body: markup(&body),
        actions,
    }
}

/// "Now, until 21:30", "In 10 min, at 19:00", "Today", "Was at 19:00".
fn when_text(e: &Instance, now: NaiveDateTime) -> String {
    let day = |d: chrono::NaiveDate| match (d - now.date()).num_days() {
        0 => "today".to_string(),
        1 => "tomorrow".to_string(),
        -1 => "yesterday".to_string(),
        _ => d.format("%a %-d %b").to_string(),
    };
    let capital = |s: String| {
        let mut c = s.chars();
        c.next().map_or(String::new(), |f| {
            f.to_uppercase().collect::<String>() + c.as_str()
        })
    };
    if e.all_day {
        return capital(day(e.start.date()));
    }
    let clock = e.start.format("%H:%M").to_string();
    // Seconds round away, so a reminder for 19:00 that shows at 18:59:59 says "Now".
    let mins = ((e.start - now).num_seconds() as f64 / 60.0).round() as i64;
    let until = match e.end {
        end if end <= e.start => String::new(),
        end if end.date() == e.start.date() => format!(", until {}", end.format("%H:%M")),
        end => format!(", until {}", end.format("%a %-d %b %H:%M")),
    };
    match mins {
        -2..=0 => format!("Now{until}"),
        ..-2 if e.start.date() == now.date() => format!("Was at {clock}{until}"),
        ..-2 => format!("Was {} at {clock}", day(e.start.date())),
        1..60 => format!("In {mins} min, at {clock}"),
        _ => format!("{} at {clock}", capital(day(e.start.date()))),
    }
}

/// Notification bodies are markup, so plain text is escaped.
fn markup(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, TimeZone};

    fn wall(h: u32, m: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 3)
            .unwrap()
            .and_hms_opt(h, m, 0)
            .unwrap()
    }

    fn utc(h: u32, m: u32) -> DateTime<Utc> {
        Utc.from_utc_datetime(&wall(h, m))
    }

    fn due(uid: &str, h: u32, m: u32) -> Due {
        Due {
            at: utc(h, m),
            event: Instance {
                cal: 0,
                uid: uid.into(),
                title: uid.into(),
                location: String::new(),
                description: String::new(),
                start: wall(h, m),
                end: wall(h, m) + Duration::minutes(90),
                all_day: false,
                alarm: Some(Duration::zero()),
                done: None,
            },
        }
    }

    fn state(at: DateTime<Utc>) -> State {
        State {
            sent_until: at,
            snoozed: Vec::new(),
        }
    }

    #[test]
    fn each_reminder_goes_out_once() {
        let list = [due("a", 9, 0), due("b", 10, 0)];
        let mut s = state(utc(8, 0));
        assert_eq!(s.next(&list), Some(utc(9, 0)));
        assert!(s.take(&list, utc(8, 59)).is_empty());
        assert_eq!(s.take(&list, utc(9, 0)), [list[0].clone()]);
        assert!(s.take(&list, utc(9, 1)).is_empty());
        assert_eq!(s.next(&list), Some(utc(10, 0)));
        // One added with a time that is past already stays silent.
        assert!(s.take(&[due("past", 8, 30)], utc(9, 2)).is_empty());
    }

    #[test]
    fn missed_reminders_show_after_a_sleep_but_not_after_a_day() {
        let list = [due("a", 9, 0)];
        assert_eq!(state(utc(8, 0)).take(&list, utc(15, 0)).len(), 1);
        let late = utc(9, 0) + Duration::hours(25);
        assert!(state(utc(8, 0)).take(&list, late).is_empty());
        // The clock moved back an hour: later reminders still go out.
        let mut s = state(utc(9, 30));
        assert!(s.take(&list, utc(8, 30)).is_empty());
        assert_eq!(s.take(&list, utc(9, 0)).len(), 1);
    }

    #[test]
    fn done_tasks_stay_silent_and_snoozes_come_back() {
        let mut task = due("note:p1", 9, 0);
        task.event.done = Some(true);
        let mut s = state(utc(8, 0));
        assert!(s.take(std::slice::from_ref(&task), utc(9, 0)).is_empty());

        task.event.done = Some(false);
        s.snoozed.push(Snoozed {
            at: utc(9, 10),
            start: wall(9, 0),
            uid: "note:p1".into(),
        });
        let saved = State::parse(&s.serialize(), utc(9, 5));
        assert_eq!(saved, s);
        assert!(s.take(std::slice::from_ref(&task), utc(9, 9)).is_empty());
        assert_eq!(s.take(std::slice::from_ref(&task), utc(9, 10)).len(), 1);
        assert!(s.snoozed.is_empty());
        // Done meanwhile: the snooze ends without a notification.
        s.snoozed = saved.snoozed;
        task.event.done = Some(true);
        assert!(s.take(&[task], utc(9, 12)).is_empty() && s.snoozed.is_empty());
    }

    #[test]
    fn a_first_start_sends_nothing_old() {
        let s = State::parse("", utc(12, 0));
        assert_eq!(s, state(utc(12, 0)));
        assert_eq!(State::parse("sent x\nsnooze 1 y z\n", utc(12, 0)), s);
    }

    #[test]
    fn texts_say_when() {
        let mut e = due("a", 19, 0).event;
        assert_eq!(when_text(&e, wall(19, 0)), "Now, until 20:30");
        assert_eq!(when_text(&e, wall(18, 50)), "In 10 min, at 19:00");
        assert_eq!(when_text(&e, wall(12, 0)), "Today at 19:00");
        assert_eq!(when_text(&e, wall(19, 20)), "Was at 19:00, until 20:30");
        let before = wall(19, 0) - Duration::days(1);
        assert_eq!(when_text(&e, before), "Tomorrow at 19:00");
        e.end = e.start;
        assert_eq!(when_text(&e, wall(19, 0)), "Now");
        assert_eq!(
            when_text(&e, wall(9, 0) + Duration::days(1)),
            "Was yesterday at 19:00"
        );
        e.all_day = true;
        assert_eq!(when_text(&e, wall(9, 0)), "Today");
        assert_eq!(markup("A & <b>"), "A &amp; &lt;b&gt;");
    }
}
