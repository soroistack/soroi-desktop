//! When a page happens, and whether it is a task. Dayglass reads the same JSON from the page files,
//! shows the page in the calendar and sends the reminder. Keep `apps/dayglass/src/notes.rs` in step.

use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime};
use serde_json::{Value, json};

/// Wall-clock times on this computer, without a time zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct When {
    pub date: NaiveDate,
    /// None means the whole day.
    pub time: Option<NaiveTime>,
    /// The last day of a whole-day page, or the day and time a timed page ends.
    pub end: Option<(NaiveDate, Option<NaiveTime>)>,
    /// Minutes before the start. A whole day counts as a start at 09:00. None sends no notification.
    pub remind: Option<u32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub when: Option<When>,
    /// None for a plain page. A task is open or done.
    pub done: Option<bool>,
}

pub fn now() -> NaiveDateTime {
    Local::now().naive_local()
}

/// Reads "9", "9:30", "09.30" and "0930".
pub fn parse_time(s: &str) -> Option<NaiveTime> {
    let s = s.trim().replace('.', ":");
    let (h, m) = match s.split_once(':') {
        Some((h, m)) => (h.parse().ok()?, m.parse().ok()?),
        None if s.is_ascii() && (3..=4).contains(&s.len()) => {
            let (h, m) = s.split_at(s.len() - 2);
            (h.parse().ok()?, m.parse().ok()?)
        }
        None => (s.parse().ok()?, 0),
    };
    NaiveTime::from_hms_opt(h, m, 0)
}

/// True once the text is a full "H:MM", so it can apply while the person still types.
pub fn complete_time(s: &str) -> bool {
    let s = s.trim();
    s.split_once([':', '.'])
        .is_some_and(|(h, m)| !h.is_empty() && m.len() == 2 && parse_time(s).is_some())
}

pub fn clock(t: NaiveTime) -> String {
    t.format("%H:%M").to_string()
}

/// "Today", "Tomorrow", "Thu 3 Dec", and the year when it is another one.
pub fn day_label(d: NaiveDate, today: NaiveDate) -> String {
    match (d - today).num_days() {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        -1 => "Yesterday".into(),
        _ if d.year() == today.year() => d.format("%a %-d %b").to_string(),
        _ => d.format("%-d %b %Y").to_string(),
    }
}

impl When {
    pub fn on(date: NaiveDate) -> When {
        When {
            date,
            time: None,
            end: None,
            remind: None,
        }
    }

    pub fn start(&self) -> NaiveDateTime {
        self.date.and_time(self.time.unwrap_or(NaiveTime::MIN))
    }

    /// The moment it is over. A whole day ends at midnight. A timed page without an end is over at once.
    pub fn over(&self) -> NaiveDateTime {
        match (self.time, self.end) {
            (Some(_), Some((d, Some(t)))) => d.and_time(t),
            (Some(_), _) => self.start(),
            (None, end) => (end.map_or(self.date, |(d, _)| d) + Duration::days(1)).and_time(NaiveTime::MIN),
        }
    }

    /// Keeps the end after the start, and gives it a time exactly when the start has one.
    pub fn tidy(mut self) -> When {
        let Some((day, time)) = self.end else { return self };
        let day = day.max(self.date);
        self.end = match (self.time, time) {
            (None, _) => Some((day, None)),
            (Some(start), None) => {
                let end = self.date.and_time(start) + Duration::hours(1);
                Some((day.max(end.date()), Some(end.time())))
            }
            // An end time before the start on the same day means it runs past midnight.
            (Some(start), Some(end)) if day == self.date && end <= start => Some((day + Duration::days(1), Some(end))),
            _ => Some((day, time)),
        };
        self
    }

    /// Moves to another day and keeps the length.
    pub fn move_to(mut self, date: NaiveDate) -> When {
        let by = date - self.date;
        self.date = date;
        self.end = self.end.map(|(d, t)| (d + by, t));
        self.tidy()
    }

    pub fn with_end(mut self, end: Option<(NaiveDate, Option<NaiveTime>)>) -> When {
        self.end = end;
        self.tidy()
    }

    /// Only the start, for the sidebar.
    pub fn short(&self, today: NaiveDate) -> String {
        match self.time {
            Some(t) if self.date == today => clock(t),
            Some(t) => format!("{} {}", day_label(self.date, today), clock(t)),
            None => day_label(self.date, today),
        }
    }

    pub fn label(&self, today: NaiveDate) -> String {
        let start = match self.time {
            Some(t) => format!("{} {}", day_label(self.date, today), clock(t)),
            None => day_label(self.date, today),
        };
        match self.end {
            Some((d, Some(t))) if d == self.date => format!("{start} to {}", clock(t)),
            Some((d, Some(t))) => format!("{start} to {} {}", day_label(d, today), clock(t)),
            Some((d, None)) if d != self.date => format!("{start} to {}", day_label(d, today)),
            _ => start,
        }
    }
}

impl Plan {
    /// A task past its time, and not done.
    pub fn overdue(&self, now: NaiveDateTime) -> bool {
        self.done == Some(false) && self.when.is_some_and(|w| w.over() <= now)
    }

    /// Open tasks, and events that are not over yet.
    pub fn planned(&self, now: NaiveDateTime) -> bool {
        match self.done {
            Some(done) => !done,
            None => self.when.is_some_and(|w| w.over() > now),
        }
    }

    /// The JSON for a page file.
    pub fn to_json(self) -> Value {
        let when = self.when.map_or(Value::Null, |w| {
            json!({
                "date": w.date.to_string(),
                "time": w.time.map(clock),
                "endDate": w.end.map(|(d, _)| d.to_string()),
                "endTime": w.end.and_then(|(_, t)| t).map(clock),
                "remind": w.remind,
            })
        });
        json!({ "when": when, "done": self.done })
    }

    pub fn from_json(v: &Value) -> Plan {
        let w = &v["when"];
        let date = |k: &str| w[k].as_str().and_then(|s| s.parse::<NaiveDate>().ok());
        let time = |k: &str| w[k].as_str().and_then(parse_time);
        let when = date("date").map(|d| {
            When {
                date: d,
                time: time("time"),
                end: date("endDate").map(|e| (e, time("endTime"))),
                remind: w["remind"].as_u64().map(|m| m.min(u64::from(u32::MAX)) as u32),
            }
            .tidy()
        });
        Plan {
            when,
            done: v["done"].as_bool(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 12, d).unwrap()
    }

    fn at(h: u32, m: u32) -> NaiveTime {
        NaiveTime::from_hms_opt(h, m, 0).unwrap()
    }

    #[test]
    fn times_parse_the_way_people_type_them() {
        for s in ["9:30", "09.30", "0930", "930", " 9:30 "] {
            assert_eq!(parse_time(s), Some(at(9, 30)), "{s}");
        }
        assert_eq!(parse_time("19"), Some(at(19, 0)));
        for s in ["", "25", "9:75", "abc", "ööö", "12345"] {
            assert_eq!(parse_time(s), None, "{s}");
        }
        assert!(complete_time("9:30") && !complete_time("9:3") && !complete_time("19"));
    }

    #[test]
    fn ends_follow_the_start() {
        let mut w = When::on(day(3));
        w.time = Some(at(19, 0));
        assert_eq!(w.with_end(Some((day(3), None))).end, Some((day(3), Some(at(20, 0)))));
        let late = w.with_end(Some((day(3), Some(at(1, 0)))));
        assert_eq!(late.end, Some((day(4), Some(at(1, 0)))));
        assert_eq!(late.move_to(day(10)).end, Some((day(11), Some(at(1, 0)))));
        assert_eq!(w.with_end(Some((day(1), Some(at(21, 30))))).end, Some((day(3), Some(at(21, 30)))));
        let mut near_midnight = When::on(day(3));
        near_midnight.time = Some(at(23, 30));
        assert_eq!(near_midnight.with_end(Some((day(3), None))).end, Some((day(4), Some(at(0, 30)))));
        // A whole day has no end time.
        assert_eq!(When::on(day(3)).with_end(Some((day(5), Some(at(9, 0))))).end, Some((day(5), None)));
    }

    #[test]
    fn labels_read_like_a_calendar() {
        let mut w = When::on(day(3));
        assert_eq!(w.label(day(3)), "Today");
        w.time = Some(at(19, 0));
        assert_eq!(w.label(day(2)), "Tomorrow 19:00");
        assert_eq!(w.short(day(3)), "19:00");
        let w = w.with_end(Some((day(3), Some(at(21, 30)))));
        assert_eq!(w.label(day(3)), "Today 19:00 to 21:30");
        assert_eq!(w.label(day(20)), "Thu 3 Dec 19:00 to 21:30");
        assert_eq!(When::on(day(3)).with_end(Some((day(5), None))).label(day(3)), "Today to Sat 5 Dec");
    }

    #[test]
    fn plans_round_trip() {
        let mut w = When::on(day(3));
        w.time = Some(at(19, 0));
        w.remind = Some(10);
        for p in [
            Plan::default(),
            Plan {
                when: Some(w.with_end(Some((day(3), Some(at(21, 30)))))),
                done: None,
            },
            Plan {
                when: Some(When::on(day(4)).with_end(Some((day(6), None)))),
                done: Some(true),
            },
            Plan {
                when: None,
                done: Some(false),
            },
        ] {
            assert_eq!(Plan::from_json(&p.to_json()), p);
        }
        assert_eq!(Plan::from_json(&json!({ "title": "old page" })), Plan::default());
        assert_eq!(Plan::from_json(&json!({ "when": { "date": "soon" } })), Plan::default());
    }

    #[test]
    fn overdue_is_for_open_tasks_only() {
        let now = day(3).and_hms_opt(12, 0, 0).unwrap();
        let mut w = When::on(day(3));
        let task = |w| Plan {
            when: Some(w),
            done: Some(false),
        };
        assert!(!task(w).overdue(now), "a whole day is not over at noon");
        w.time = Some(at(11, 0));
        assert!(task(w).overdue(now) && task(w).planned(now));
        let event = Plan { when: Some(w), done: None };
        assert!(!event.overdue(now) && !event.planned(now));
        assert!(
            !Plan {
                when: Some(w),
                done: Some(true)
            }
            .planned(now)
        );
    }
}
