//! Turns feed events into the occurrences that fall in a date range, in local wall time.

use std::collections::HashSet;

use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;

use crate::ics::{Event, Feed, Stamp};
use crate::tz;

#[derive(Clone, Debug, PartialEq)]
pub struct Instance {
    /// Index of the calendar in the settings.
    pub cal: usize,
    /// The event's UID. The built-in calendar edits events by it.
    pub uid: String,
    pub title: String,
    pub location: String,
    pub description: String,
    /// Local wall time. All-day events start and end at midnight, and the end is exclusive.
    pub start: NaiveDateTime,
    pub end: NaiveDateTime,
    pub all_day: bool,
    /// When the reminder rings, counted from the start.
    pub alarm: Option<Duration>,
    /// Set on tasks: true when done.
    pub done: Option<bool>,
}

impl Instance {
    /// True when the instance covers part of `day`. An event of zero length counts on its start day.
    pub fn on(&self, day: NaiveDate) -> bool {
        let from = day.and_time(NaiveTime::MIN);
        let to = from + Duration::days(1);
        let end = self.end.max(self.start + Duration::seconds(1));
        self.start < to && end > from
    }
}

/// Key that identifies one occurrence of a recurring event, for EXDATE and RECURRENCE-ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Key {
    Day(NaiveDate),
    At(i64),
}

/// Occurrences of every event in `feed` that touch the days `from..to` (exclusive), sorted by start.
pub fn expand(feed: &Feed, cal: usize, from: NaiveDate, to: NaiveDate, local: Tz) -> Vec<Instance> {
    let lo = from.and_time(NaiveTime::MIN);
    let hi = to.and_time(NaiveTime::MIN);
    let mut out = Vec::new();
    // Occurrences that have their own event (RECURRENCE-ID) are skipped when the master expands.
    let moved: HashSet<(&str, Key)> = feed
        .events
        .iter()
        .filter_map(|e| Some((e.uid.as_str(), key(e.recurrence_id.as_ref()?, local))))
        .collect();
    for e in &feed.events {
        let Some(start) = &e.start else { continue };
        if e.cancelled {
            continue;
        }
        let recurring = e.recurrence_id.is_none() && (e.rrule.is_some() || !e.rdates.is_empty());
        let list = if recurring {
            occurrences(e, start, lo, hi, local)
        } else {
            None
        };
        let starts = list.unwrap_or_else(|| vec![begin(start, local)]);
        let skip: HashSet<Key> = e.exdates.iter().map(|s| key(s, local)).collect();
        for s in starts {
            let k = match s {
                Begin::Day(d) => Key::Day(d),
                Begin::At(t) => Key::At(t.timestamp()),
            };
            if recurring && (skip.contains(&k) || moved.contains(&(e.uid.as_str(), k))) {
                continue;
            }
            let inst = instance(e, cal, s, local);
            let end = inst.end.max(inst.start + Duration::seconds(1));
            if inst.start < hi && end > lo {
                out.push(inst);
            }
        }
    }
    out.sort_by(|a, b| (!a.all_day, a.start, &a.title).cmp(&(!b.all_day, b.start, &b.title)));
    out
}

#[derive(Clone, Copy, Debug)]
enum Begin {
    Day(NaiveDate),
    At(DateTime<Utc>),
}

pub fn instant(dt: NaiveDateTime, zone: Tz) -> DateTime<Utc> {
    // A time in a DST gap does not exist. It moves forward by the gap, like Google does.
    let local = zone.from_local_datetime(&dt).earliest().or_else(|| {
        zone.from_local_datetime(&(dt + Duration::hours(1)))
            .earliest()
    });
    local
        .map(|t| t.with_timezone(&Utc))
        .unwrap_or_else(|| Utc.from_utc_datetime(&dt))
}

fn begin(s: &Stamp, local: Tz) -> Begin {
    match s {
        Stamp::Date(d) => Begin::Day(*d),
        Stamp::Utc(dt) => Begin::At(Utc.from_utc_datetime(dt)),
        Stamp::Zoned(dt, id) => Begin::At(instant(*dt, tz::resolve(id.as_deref(), local))),
    }
}

fn key(s: &Stamp, local: Tz) -> Key {
    match begin(s, local) {
        Begin::Day(d) => Key::Day(d),
        Begin::At(t) => Key::At(t.timestamp()),
    }
}

fn length(e: &Event, start: &Stamp, local: Tz) -> Duration {
    if let Some(d) = e.duration {
        return d.max(Duration::zero());
    }
    let len = match (begin(start, local), e.end.as_ref().map(|s| begin(s, local))) {
        (Begin::Day(a), Some(Begin::Day(b))) => b - a,
        (Begin::At(a), Some(Begin::At(b))) => b - a,
        (Begin::Day(_), _) => Duration::days(1),
        _ => Duration::zero(),
    };
    len.max(Duration::zero())
}

fn instance(e: &Event, cal: usize, s: Begin, local: Tz) -> Instance {
    let start = e.start.as_ref().expect("checked by expand");
    let len = length(e, start, local);
    let (start, all_day) = match s {
        Begin::Day(d) => (d.and_time(NaiveTime::MIN), true),
        Begin::At(t) => (t.with_timezone(&local).naive_local(), false),
    };
    // An all-day event is at least one day long, even when DTEND equals DTSTART.
    let len = if all_day {
        len.max(Duration::days(1))
    } else {
        len
    };
    Instance {
        cal,
        uid: e.uid.clone(),
        title: if e.summary.is_empty() {
            "(No title)".into()
        } else {
            e.summary.clone()
        },
        location: e.location.clone(),
        description: e.description.clone(),
        start,
        end: start + len,
        all_day,
        alarm: e.alarm,
        done: e.done,
    }
}

/// Expands RRULE and RDATE. `None` means the rule did not parse, and the event shows once.
fn occurrences(
    e: &Event,
    start: &Stamp,
    lo: NaiveDateTime,
    hi: NaiveDateTime,
    local: Tz,
) -> Option<Vec<Begin>> {
    // All-day events expand in UTC, so a DST change cannot move them off midnight.
    let (zone, naive, all_day) = match start {
        Stamp::Date(d) => (Tz::UTC, d.and_time(NaiveTime::MIN), true),
        Stamp::Utc(dt) => (Tz::UTC, *dt, false),
        Stamp::Zoned(dt, id) => (tz::resolve(id.as_deref(), local), *dt, false),
    };
    let rz = rrule::Tz::Tz(zone);
    let dtstart = rz.from_utc_datetime(&instant(naive, zone).naive_utc());
    let (rule, until) = match &e.rrule {
        Some(r) => {
            let (rule, until) = split_until(r, zone, all_day);
            (Some(rule), until)
        }
        None => (None, None),
    };
    let mut set = match rule {
        Some(r) => r
            .parse::<rrule::RRule<rrule::Unvalidated>>()
            .ok()?
            .build(dtstart)
            .ok()?,
        None => rrule::RRuleSet::new(dtstart),
    };
    for s in &e.rdates {
        let t = match begin(s, local) {
            Begin::Day(d) => Utc.from_utc_datetime(&d.and_time(NaiveTime::MIN)),
            Begin::At(t) => t,
        };
        set = set.rdate(rz.from_utc_datetime(&t.naive_utc()));
    }
    // Starts before the range by the event length, so an event that began earlier and still runs is kept.
    let len = length(e, start, local);
    let (lo_utc, hi_utc) = if all_day {
        (Utc.from_utc_datetime(&lo), Utc.from_utc_datetime(&hi))
    } else {
        (instant(lo, local), instant(hi, local))
    };
    let after = lo_utc - len - Duration::seconds(1);
    let mut before = hi_utc;
    if let Some(u) = until {
        before = before.min(u + Duration::seconds(1));
    }
    if before <= after {
        return Some(Vec::new());
    }
    let set = set
        .after(rz.from_utc_datetime(&after.naive_utc()))
        .before(rz.from_utc_datetime(&before.naive_utc()));
    let dates = set.all(u16::MAX).dates;
    Some(
        dates
            .into_iter()
            .map(|d| {
                let utc = d.with_timezone(&Utc);
                if all_day {
                    Begin::Day(utc.date_naive())
                } else {
                    Begin::At(utc)
                }
            })
            .collect(),
    )
}

/// Removes UNTIL from the rule and returns it as an instant. The rrule crate rejects many
/// UNTIL forms that real feeds use, such as a date-only UNTIL with a zoned DTSTART.
fn split_until(rule: &str, zone: Tz, all_day: bool) -> (String, Option<DateTime<Utc>>) {
    let mut until = None;
    let parts: Vec<&str> = rule
        .split(';')
        .filter(|part| {
            let Some((k, v)) = part.split_once('=') else {
                return true;
            };
            if !k.trim().eq_ignore_ascii_case("UNTIL") {
                return true;
            }
            let v = v.trim();
            until = if let Some(z) = v.strip_suffix('Z') {
                NaiveDateTime::parse_from_str(z, "%Y%m%dT%H%M%S")
                    .ok()
                    .map(|dt| Utc.from_utc_datetime(&dt))
            } else if let Ok(d) = NaiveDate::parse_from_str(v, "%Y%m%d") {
                // A date-only UNTIL includes the whole day.
                let end = d.and_hms_opt(23, 59, 59).expect("valid time");
                Some(if all_day {
                    Utc.from_utc_datetime(&end)
                } else {
                    instant(end, zone)
                })
            } else {
                NaiveDateTime::parse_from_str(v, "%Y%m%dT%H%M%S")
                    .ok()
                    .map(|dt| instant(dt, zone))
            };
            false
        })
        .collect();
    (parts.join(";"), until)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ics::parse;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn feed(events: &str) -> Feed {
        parse(&format!("BEGIN:VCALENDAR\n{events}\nEND:VCALENDAR\n"))
    }

    const TLL: Tz = Tz::Europe__Tallinn;

    #[test]
    fn weekly_rule_keeps_local_time_across_dst() {
        let f = feed(
            "BEGIN:VEVENT\nUID:s\nSUMMARY:Standup\nDTSTART;TZID=Europe/Tallinn:20261019T093000\nDTEND;TZID=Europe/Tallinn:20261019T094500\nRRULE:FREQ=WEEKLY;BYDAY=MO\nEND:VEVENT",
        );
        let got = expand(&f, 0, d(2026, 10, 19), d(2026, 11, 3), TLL);
        let starts: Vec<String> = got
            .iter()
            .map(|i| i.start.format("%m-%d %H:%M").to_string())
            .collect();
        // DST ends on 25 October. The meeting stays at 09:30.
        assert_eq!(starts, ["10-19 09:30", "10-26 09:30", "11-02 09:30"]);
        assert_eq!(got[0].end - got[0].start, Duration::minutes(15));
    }

    #[test]
    fn utc_event_shows_in_local_time() {
        let f = feed(
            "BEGIN:VEVENT\nUID:u\nSUMMARY:Call\nDTSTART:20261130T120000Z\nDTEND:20261130T130000Z\nEND:VEVENT",
        );
        let got = expand(&f, 2, d(2026, 11, 30), d(2026, 12, 1), TLL);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].start.format("%H:%M").to_string(), "14:00");
        assert_eq!(got[0].cal, 2);
    }

    #[test]
    fn exdate_until_and_override() {
        let f = feed(
            "BEGIN:VEVENT\nUID:r\nSUMMARY:Sync\nDTSTART;TZID=Europe/Tallinn:20261102T100000\nDURATION:PT1H\nRRULE:FREQ=DAILY;UNTIL=20261106T080000Z\nEXDATE;TZID=Europe/Tallinn:20261103T100000\nEND:VEVENT\nBEGIN:VEVENT\nUID:r\nSUMMARY:Sync (moved)\nRECURRENCE-ID;TZID=Europe/Tallinn:20261104T100000\nDTSTART;TZID=Europe/Tallinn:20261104T150000\nDTEND;TZID=Europe/Tallinn:20261104T160000\nEND:VEVENT",
        );
        let got = expand(&f, 0, d(2026, 11, 1), d(2026, 11, 30), TLL);
        let list: Vec<String> = got
            .iter()
            .map(|i| format!("{} {}", i.start.format("%d %H:%M"), i.title))
            .collect();
        assert_eq!(
            list,
            [
                "02 10:00 Sync",
                "04 15:00 Sync (moved)",
                "05 10:00 Sync",
                "06 10:00 Sync"
            ]
        );
    }

    #[test]
    fn all_day_events_and_date_until() {
        let f = feed(
            "BEGIN:VEVENT\nUID:h\nSUMMARY:Trip\nDTSTART;VALUE=DATE:20261224\nDTEND;VALUE=DATE:20261227\nEND:VEVENT\nBEGIN:VEVENT\nUID:b\nSUMMARY:Birthday\nDTSTART;VALUE=DATE:20200301\nRRULE:FREQ=YEARLY;UNTIL=20280301\nEND:VEVENT",
        );
        let dec = expand(&f, 0, d(2026, 12, 1), d(2027, 1, 1), TLL);
        assert_eq!(dec.len(), 1);
        assert!(dec[0].all_day && dec[0].on(d(2026, 12, 26)) && !dec[0].on(d(2026, 12, 27)));
        let years = expand(&f, 0, d(2026, 1, 1), d(2030, 1, 1), TLL);
        let bdays: Vec<NaiveDate> = years
            .iter()
            .filter(|i| i.title == "Birthday")
            .map(|i| i.start.date())
            .collect();
        assert_eq!(bdays, [d(2026, 3, 1), d(2027, 3, 1), d(2028, 3, 1)]);
    }

    #[test]
    fn event_from_before_the_range_that_still_runs_is_kept() {
        let f = feed(
            "BEGIN:VEVENT\nUID:n\nSUMMARY:Night shift\nDTSTART;TZID=Europe/Tallinn:20261101T220000\nDTEND;TZID=Europe/Tallinn:20261102T060000\nRRULE:FREQ=WEEKLY\nEND:VEVENT",
        );
        let got = expand(&f, 0, d(2026, 11, 9), d(2026, 11, 10), TLL);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].start.date(), d(2026, 11, 8));
        assert!(got[0].on(d(2026, 11, 9)));
    }

    #[test]
    fn cancelled_and_bad_rules() {
        let f = feed(
            "BEGIN:VEVENT\nUID:c\nSUMMARY:Gone\nSTATUS:CANCELLED\nDTSTART:20261130T100000Z\nEND:VEVENT\nBEGIN:VEVENT\nUID:x\nSUMMARY:Odd\nDTSTART:20261130T100000Z\nRRULE:FREQ=NEVER\nEND:VEVENT",
        );
        let got = expand(&f, 0, d(2026, 11, 30), d(2026, 12, 1), TLL);
        assert_eq!(
            got.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(),
            ["Odd"]
        );
    }
}
