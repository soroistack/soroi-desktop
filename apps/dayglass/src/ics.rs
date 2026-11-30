//! A small iCalendar (RFC 5545) reader. It keeps only the event fields the calendar shows.

use chrono::{Duration, NaiveDate, NaiveDateTime};

#[derive(Clone, Debug, PartialEq)]
pub enum Stamp {
    /// VALUE=DATE: a whole day.
    Date(NaiveDate),
    /// A time with a "Z" suffix.
    Utc(NaiveDateTime),
    /// A time in the TZID zone. Without a TZID the time is floating and uses the local zone.
    Zoned(NaiveDateTime, Option<String>),
}

#[derive(Clone, Debug, Default)]
pub struct Event {
    pub uid: String,
    pub summary: String,
    pub location: String,
    pub description: String,
    pub start: Option<Stamp>,
    pub end: Option<Stamp>,
    pub duration: Option<Duration>,
    pub rrule: Option<String>,
    pub rdates: Vec<Stamp>,
    pub exdates: Vec<Stamp>,
    /// Set on an event that replaces one occurrence of a recurring event with the same UID.
    pub recurrence_id: Option<Stamp>,
    pub cancelled: bool,
    /// When the first VALARM rings, counted from the start. Negative is before it.
    pub alarm: Option<Duration>,
    /// Set on tasks from Notes: true when the task is done.
    pub done: Option<bool>,
}

#[derive(Clone, Debug, Default)]
pub struct Feed {
    /// X-WR-CALNAME, the name Google and Apple give the calendar.
    pub name: Option<String>,
    pub events: Vec<Event>,
}

pub fn looks_like_ics(text: &str) -> bool {
    text.trim_start_matches('\u{feff}')
        .trim_start()
        .to_ascii_uppercase()
        .starts_with("BEGIN:VCALENDAR")
}

pub fn parse(text: &str) -> Feed {
    let mut feed = Feed::default();
    let mut event: Option<Event> = None;
    // VALARM and other blocks inside a VEVENT have their own properties. They must not overwrite the event's.
    let mut nested = 0usize;
    for line in unfold(text) {
        let Some(p) = Prop::split(&line) else {
            continue;
        };
        match (p.name.as_str(), p.value) {
            ("BEGIN", v) if v.eq_ignore_ascii_case("VEVENT") && event.is_none() => {
                event = Some(Event::default());
                nested = 0;
            }
            ("BEGIN", _) if event.is_some() => nested += 1,
            ("TRIGGER", v) if nested == 1 => {
                if let Some(e) = event.as_mut().filter(|e| e.alarm.is_none()) {
                    e.alarm = duration(v);
                }
            }
            ("END", v) if v.eq_ignore_ascii_case("VEVENT") && nested == 0 => {
                if let Some(e) = event.take() {
                    feed.events.push(e);
                }
            }
            ("END", _) if event.is_some() => nested = nested.saturating_sub(1),
            ("X-WR-CALNAME", v) if event.is_none() => {
                feed.name = Some(unescape(v)).filter(|n| !n.is_empty())
            }
            _ => {
                if let (Some(e), 0) = (event.as_mut(), nested) {
                    apply(e, &p);
                }
            }
        }
    }
    feed
}

fn apply(e: &mut Event, p: &Prop) {
    match p.name.as_str() {
        "UID" => e.uid = p.value.to_string(),
        "SUMMARY" => e.summary = unescape(p.value),
        "LOCATION" => e.location = unescape(p.value),
        "DESCRIPTION" => e.description = unescape(p.value),
        "DTSTART" => e.start = p.stamp(p.value),
        "DTEND" => e.end = p.stamp(p.value),
        "DURATION" => e.duration = duration(p.value),
        "RRULE" => e.rrule = Some(p.value.to_string()),
        "RDATE" => e
            .rdates
            .extend(p.value.split(',').filter_map(|v| p.stamp(v))),
        "EXDATE" => e
            .exdates
            .extend(p.value.split(',').filter_map(|v| p.stamp(v))),
        "RECURRENCE-ID" => e.recurrence_id = p.stamp(p.value),
        "X-SOROI-TASK" => e.done = Some(p.value.eq_ignore_ascii_case("DONE")),
        "STATUS" => e.cancelled = p.value.eq_ignore_ascii_case("CANCELLED"),
        _ => {}
    }
}

/// Joins folded lines. A line that starts with a space or a tab continues the line before it.
fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.trim_start_matches('\u{feff}').split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        match (line.strip_prefix([' ', '\t']), out.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ if !line.is_empty() => out.push(line.to_string()),
            _ => {}
        }
    }
    out
}

struct Prop<'a> {
    name: String,
    params: Vec<(String, String)>,
    value: &'a str,
}

impl<'a> Prop<'a> {
    /// Splits `NAME;PARAM=a;PARAM="b:c":value`. Colons and semicolons in quotes belong to the parameter.
    fn split(line: &'a str) -> Option<Prop<'a>> {
        let mut quoted = false;
        let mut cuts = Vec::new();
        let mut colon = None;
        for (i, ch) in line.char_indices() {
            match ch {
                '"' => quoted = !quoted,
                ';' if !quoted => cuts.push(i),
                ':' if !quoted => {
                    colon = Some(i);
                    break;
                }
                _ => {}
            }
        }
        let colon = colon?;
        let head = &line[..colon];
        let mut parts = Vec::new();
        let mut start = 0;
        for c in cuts {
            parts.push(&head[start..c]);
            start = c + 1;
        }
        parts.push(&head[start..]);
        let name = parts[0].trim().to_ascii_uppercase();
        let params = parts[1..]
            .iter()
            .filter_map(|p| p.split_once('='))
            .map(|(k, v)| {
                (
                    k.trim().to_ascii_uppercase(),
                    v.trim().trim_matches('"').to_string(),
                )
            })
            .collect();
        Some(Prop {
            name,
            params,
            value: &line[colon + 1..],
        })
    }

    fn param(&self, key: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    fn stamp(&self, value: &str) -> Option<Stamp> {
        let v = value.trim();
        if self
            .param("VALUE")
            .is_some_and(|t| t.eq_ignore_ascii_case("DATE"))
            || v.len() == 8
        {
            return NaiveDate::parse_from_str(v, "%Y%m%d").ok().map(Stamp::Date);
        }
        if let Some(utc) = v.strip_suffix('Z') {
            return datetime(utc).map(Stamp::Utc);
        }
        datetime(v).map(|dt| Stamp::Zoned(dt, self.param("TZID").map(str::to_string)))
    }
}

fn datetime(v: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(v, "%Y%m%dT%H%M%S")
        .or_else(|_| NaiveDateTime::parse_from_str(v, "%Y%m%dT%H%M"))
        .ok()
}

/// Reads an RFC 5545 duration such as `PT1H30M`, `P1D` or `-PT15M`.
pub fn duration(v: &str) -> Option<Duration> {
    let v = v.trim();
    let (neg, v) = match v.as_bytes().first()? {
        b'-' => (true, &v[1..]),
        b'+' => (false, &v[1..]),
        _ => (false, v),
    };
    let v = v.strip_prefix('P')?;
    let mut secs: i64 = 0;
    let mut num = String::new();
    for ch in v.chars() {
        match ch {
            '0'..='9' => num.push(ch),
            'T' => {}
            'W' | 'D' | 'H' | 'M' | 'S' => {
                let n: i64 = num.parse().ok()?;
                num.clear();
                secs += n * match ch {
                    'W' => 7 * 86_400,
                    'D' => 86_400,
                    'H' => 3_600,
                    'M' => 60,
                    _ => 1,
                };
            }
            _ => return None,
        }
    }
    Some(Duration::seconds(if neg { -secs } else { secs }))
}

fn unescape(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "BEGIN:VCALENDAR\r\nX-WR-CALNAME:Work\r\nBEGIN:VEVENT\r\nUID:a1\r\nSUMMARY:Plan\\, review\r\n  and ship\r\nDTSTART;TZID=Europe/Tallinn:20261130T093000\r\nDTEND;TZID=Europe/Tallinn:20261130T100000\r\nLOCATION:Room \"A\": 2\r\nBEGIN:VALARM\r\nSUMMARY:Alarm text\r\nTRIGGER:-PT10M\r\nEND:VALARM\r\nRRULE:FREQ=WEEKLY;BYDAY=MO\r\nEXDATE;TZID=Europe/Tallinn:20261207T093000,20261214T093000\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nUID:b2\r\nSUMMARY:Holiday\r\nDTSTART;VALUE=DATE:20261224\r\nDTEND;VALUE=DATE:20261227\r\nSTATUS:CONFIRMED\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn reads_events_and_skips_alarms() {
        let f = parse(SAMPLE);
        assert_eq!(f.name.as_deref(), Some("Work"));
        assert_eq!(f.events.len(), 2);
        let e = &f.events[0];
        assert_eq!(e.summary, "Plan, review and ship");
        assert_eq!(e.location, "Room \"A\": 2");
        assert_eq!(e.alarm, Some(Duration::minutes(-10)));
        assert_eq!(f.events[1].alarm, None);
        let nine_thirty = NaiveDate::from_ymd_opt(2026, 11, 30)
            .unwrap()
            .and_hms_opt(9, 30, 0)
            .unwrap();
        assert_eq!(
            e.start,
            Some(Stamp::Zoned(nine_thirty, Some("Europe/Tallinn".into())))
        );
        assert_eq!(e.rrule.as_deref(), Some("FREQ=WEEKLY;BYDAY=MO"));
        assert_eq!(e.exdates.len(), 2);
        assert_eq!(
            f.events[1].start,
            Some(Stamp::Date(NaiveDate::from_ymd_opt(2026, 12, 24).unwrap()))
        );
        assert!(looks_like_ics(SAMPLE));
        assert!(!looks_like_ics("<!doctype html>"));
    }

    #[test]
    fn quoted_params_keep_colons() {
        let p = Prop::split("DTSTART;TZID=\"GMT+02:00\":20260101T090000").unwrap();
        assert_eq!(p.param("TZID"), Some("GMT+02:00"));
        assert_eq!(p.value, "20260101T090000");
    }

    #[test]
    fn durations() {
        assert_eq!(duration("PT1H30M"), Some(Duration::minutes(90)));
        assert_eq!(duration("P1D"), Some(Duration::days(1)));
        assert_eq!(duration("P1W"), Some(Duration::days(7)));
        assert_eq!(duration("-PT15M"), Some(Duration::minutes(-15)));
        assert_eq!(duration("P1DT2H"), Some(Duration::hours(26)));
        assert_eq!(duration("1H"), None);
    }
}
