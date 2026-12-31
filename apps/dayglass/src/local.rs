//! The built-in calendar. Its events live in `~/.local/share/dayglass/local.ics`, a plain
//! iCalendar file, so Dayglass works with no account and no feed. Feeds stay read-only.

use std::path::PathBuf;
use std::time::SystemTime;

use chrono::{Duration, NaiveDate, NaiveDateTime, Utc};

use crate::ics::{self, Event, Stamp};

/// A whole day reminds at 09:00.
pub const DAY_START: i64 = 9 * 60;

/// The settings link of the built-in calendar. It is not a web address, so sync skips it.
pub const URL: &str = "local:";
pub const NAME: &str = "Personal";

pub fn is_local(url: &str) -> bool {
    url == URL
}

/// Changes whenever the file does.
pub fn changed() -> Option<SystemTime> {
    std::fs::metadata(path()?).ok()?.modified().ok()
}

/// Minutes before the start to the alarm offset that iCalendar stores, and back.
pub fn alarm(minutes: u32, all_day: bool) -> Duration {
    Duration::minutes(if all_day { DAY_START } else { 0 } - i64::from(minutes))
}

fn minutes_before(alarm: Duration, all_day: bool) -> u32 {
    let from = if all_day { DAY_START } else { 0 };
    (from - alarm.num_minutes()).clamp(0, i64::from(u32::MAX)) as u32
}

fn path() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("dayglass").join("local.ics"))
}

pub fn read() -> Option<(String, SystemTime)> {
    let p = path()?;
    match std::fs::read_to_string(&p) {
        Ok(text) => {
            let at = std::fs::metadata(&p)
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::now());
            Some((text, at))
        }
        // No file yet: an empty calendar, so the app shows it as ready.
        Err(_) => Some((to_ics(NAME, &[]), SystemTime::now())),
    }
}

pub fn events() -> Vec<Event> {
    read()
        .map(|(t, _)| ics::parse(&t).events)
        .unwrap_or_default()
}

fn save(events: &[Event]) -> Result<(), String> {
    let p = path().ok_or("No data folder.")?;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, to_ics(NAME, events)).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

/// Adds the event, or replaces the one with the same UID.
pub fn put(event: Event) -> Result<(), String> {
    let mut all = events();
    match all.iter_mut().find(|e| e.uid == event.uid) {
        Some(e) => *e = event,
        None => all.push(event),
    }
    save(&all)
}

pub fn delete(uid: &str) -> Result<(), String> {
    let mut all = events();
    all.retain(|e| e.uid != uid);
    save(&all)
}

pub fn new_uid() -> String {
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("{nanos:x}-{:x}@dayglass", std::process::id())
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace("\r\n", "\\n")
        .replace('\n', "\\n")
}

/// Folds a content line at 75 bytes, as RFC 5545 asks, without splitting a character.
fn fold(line: &str, out: &mut String) {
    let mut width = 0;
    for ch in line.chars() {
        if width + ch.len_utf8() > 75 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(ch);
        width += ch.len_utf8();
    }
    out.push_str("\r\n");
}

fn stamp(name: &str, s: &Stamp) -> String {
    let dt = |d: &NaiveDateTime| d.format("%Y%m%dT%H%M%S").to_string();
    match s {
        Stamp::Date(d) => format!("{name};VALUE=DATE:{}", d.format("%Y%m%d")),
        Stamp::Utc(d) => format!("{name}:{}Z", dt(d)),
        Stamp::Zoned(d, Some(z)) => format!("{name};TZID={z}:{}", dt(d)),
        Stamp::Zoned(d, None) => format!("{name}:{}", dt(d)),
    }
}

fn trigger(d: &Duration) -> String {
    let sign = if *d < Duration::zero() { "-" } else { "" };
    format!("TRIGGER:{sign}PT{}M", d.num_minutes().abs())
}

pub fn to_ics(name: &str, events: &[Event]) -> String {
    let mut out = String::new();
    for l in [
        "BEGIN:VCALENDAR",
        "VERSION:2.0",
        "PRODID:-//Soroi//Dayglass//EN",
        &format!("X-WR-CALNAME:{}", escape(name)),
    ] {
        fold(l, &mut out);
    }
    let now = Utc::now().naive_utc().format("%Y%m%dT%H%M%SZ").to_string();
    for e in events {
        let mut lines = vec![
            "BEGIN:VEVENT".to_string(),
            format!("UID:{}", e.uid),
            format!("DTSTAMP:{now}"),
            format!("SUMMARY:{}", escape(&e.summary)),
        ];
        if let Some(s) = &e.start {
            lines.push(stamp("DTSTART", s));
        }
        if let Some(s) = &e.end {
            lines.push(stamp("DTEND", s));
        }
        if !e.location.is_empty() {
            lines.push(format!("LOCATION:{}", escape(&e.location)));
        }
        if !e.description.is_empty() {
            lines.push(format!("DESCRIPTION:{}", escape(&e.description)));
        }
        if let Some(r) = &e.rrule {
            lines.push(format!("RRULE:{r}"));
        }
        if let Some(done) = e.done {
            lines.push(format!(
                "X-SOROI-TASK:{}",
                if done { "DONE" } else { "OPEN" }
            ));
        }
        if let Some(a) = &e.alarm {
            lines.extend(["BEGIN:VALARM".into(), "ACTION:DISPLAY".into()]);
            lines.push(format!("DESCRIPTION:{}", escape(&e.summary)));
            lines.extend([trigger(a), "END:VALARM".into()]);
        }
        lines.push("END:VEVENT".into());
        for l in &lines {
            fold(l, &mut out);
        }
    }
    fold("END:VCALENDAR", &mut out);
    out
}

/// The event form: one day, all day or with a start and end time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Form {
    /// None for a new event.
    pub uid: Option<String>,
    pub new_id: Option<String>,
    pub title: String,
    pub date: String,
    pub all_day: bool,
    pub start: String,
    pub end: String,
    pub location: String,
    pub notes: String,
    /// Minutes before the start. None sends no notification.
    pub remind: Option<u32>,
    pub error: Option<String>,
    pub confirm_delete: bool,
    /// The calendar's settings link. Empty or `local:` is the built-in calendar.
    pub cal: String,
    /// Set for a Soroi event: the stored fields the form does not show.
    pub keep: Option<crate::soroi::Keep>,
}

fn time(s: &str) -> Option<chrono::NaiveTime> {
    let s = s.trim();
    chrono::NaiveTime::parse_from_str(s, "%H:%M")
        .or_else(|_| chrono::NaiveTime::parse_from_str(s, "%H.%M"))
        .or_else(|_| chrono::NaiveTime::parse_from_str(&format!("{s}:00"), "%H:%M"))
        .ok()
}

impl Form {
    /// A new event on `day`. Today it starts at the next full hour, other days at 09:00.
    pub fn new(day: NaiveDate, now: NaiveDateTime) -> Form {
        use chrono::Timelike;
        let hour = if day == now.date() {
            (now.hour() + 1).min(23)
        } else {
            9
        };
        Form {
            new_id: Some(crate::soroi::new_id()),
            date: day.format("%Y-%m-%d").to_string(),
            start: format!("{hour:02}:00"),
            end: format!("{:02}:00", (hour + 1).min(23)),
            ..Form::default()
        }
    }

    pub fn from_event(e: &Event) -> Form {
        let mut f = Form {
            uid: Some(e.uid.clone()),
            title: e.summary.clone(),
            location: e.location.clone(),
            notes: e.description.clone(),
            ..Form::default()
        };
        let wall = |s: &Stamp| match s {
            Stamp::Date(d) => d.and_time(chrono::NaiveTime::MIN),
            Stamp::Utc(d) | Stamp::Zoned(d, _) => *d,
        };
        if let Some(s) = &e.start {
            f.all_day = matches!(s, Stamp::Date(_));
            f.date = wall(s).format("%Y-%m-%d").to_string();
            f.start = wall(s).format("%H:%M").to_string();
            f.remind = e.alarm.map(|a| minutes_before(a, f.all_day));
        }
        f.end = e
            .end
            .as_ref()
            .map(|s| wall(s).format("%H:%M").to_string())
            .unwrap_or_default();
        f
    }

    /// The event for this form, in the given zone, or a message for the person.
    pub fn event(&self, zone: &str) -> Result<Event, String> {
        let title = self.title.trim();
        if title.is_empty() {
            return Err("Give the event a title".into());
        }
        let date = NaiveDate::parse_from_str(self.date.trim(), "%Y-%m-%d")
            .map_err(|_| "Write the date as YYYY-MM-DD".to_string())?;
        let (start, end) = if self.all_day {
            (
                Stamp::Date(date),
                Stamp::Date(date + chrono::Duration::days(1)),
            )
        } else {
            let start = time(&self.start).ok_or("Write the start time as HH:MM")?;
            let end = time(&self.end).ok_or("Write the end time as HH:MM")?;
            let (s, mut e) = (date.and_time(start), date.and_time(end));
            // An end before the start means the event runs past midnight.
            if e <= s {
                e += chrono::Duration::days(1);
            }
            (
                Stamp::Zoned(s, Some(zone.to_string())),
                Stamp::Zoned(e, Some(zone.to_string())),
            )
        };
        Ok(Event {
            uid: self.uid.clone().unwrap_or_else(new_uid),
            summary: title.to_string(),
            location: self.location.trim().to_string(),
            description: self.notes.trim().to_string(),
            start: Some(start),
            end: Some(end),
            alarm: self.remind.map(|m| alarm(m, self.all_day)),
            ..Event::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed_of(text: &str) -> ics::Feed {
        ics::parse(text)
    }

    #[test]
    fn events_round_trip_through_the_file_format() {
        let day = NaiveDate::from_ymd_opt(2026, 12, 3).unwrap();
        let now = day.and_hms_opt(14, 20, 0).unwrap();
        let mut f = Form::new(day, now);
        assert_eq!((f.start.as_str(), f.end.as_str()), ("15:00", "16:00"));
        f.title = "Dentist; then lunch, maybe".into();
        f.location = "Tartu mnt 1\nfloor 2".into();
        f.notes = "Bring the card. ".repeat(10);
        let e = f.event("Europe/Tallinn").unwrap();
        assert_eq!(e.alarm, None);
        f.remind = Some(10);
        let e = f.event("Europe/Tallinn").unwrap();
        let text = to_ics(NAME, std::slice::from_ref(&e));
        assert!(text.lines().all(|l| l.len() <= 76), "{text}");
        let back = &feed_of(&text).events[0];
        assert_eq!(back.summary, e.summary);
        assert_eq!(back.location, e.location);
        assert_eq!(back.description, e.description);
        assert_eq!(back.start, e.start);
        assert_eq!(Form::from_event(back).start, "15:00");
        assert_eq!(Form::from_event(back).remind, Some(10));
        assert_eq!(back.description, e.description, "the alarm text stays out");
        assert_eq!(feed_of(&text).name.as_deref(), Some("Personal"));
    }

    #[test]
    fn form_checks_its_fields() {
        let mut f = Form::new(
            NaiveDate::from_ymd_opt(2026, 12, 3).unwrap(),
            NaiveDateTime::default(),
        );
        assert!(f.event("UTC").is_err());
        f.title = "Late show".into();
        f.start = "23:00".into();
        f.end = "1:30".into();
        let e = f.event("UTC").unwrap();
        let Some(Stamp::Zoned(end, _)) = e.end else {
            panic!()
        };
        assert_eq!(end.date(), NaiveDate::from_ymd_opt(2026, 12, 4).unwrap());
        f.all_day = true;
        assert!(matches!(
            f.event("UTC").unwrap().start,
            Some(Stamp::Date(_))
        ));
        // A whole day reminds at 09:00, or at 09:00 the day before.
        f.remind = Some(0);
        assert_eq!(f.event("UTC").unwrap().alarm, Some(Duration::hours(9)));
        f.remind = Some(1440);
        let e = f.event("UTC").unwrap();
        assert_eq!(e.alarm, Some(Duration::hours(-15)));
        let back = &feed_of(&to_ics(NAME, &[e])).events[0];
        assert_eq!(Form::from_event(back).remind, Some(1440));
        f.date = "3.12.2026".into();
        assert!(f.event("UTC").is_err());
    }
}
