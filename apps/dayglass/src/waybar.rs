//! `dayglass --waybar`: one JSON line for a waybar custom module.
//! The bar shows the event that runs now or comes next today. The tooltip lists today and tomorrow.

use chrono::{Duration, Local, NaiveDateTime};

use crate::expand::Instance;
use crate::settings::Settings;
use crate::store::Store;
use crate::{sync, tz};

pub fn run() -> String {
    let (text, class, tooltip) = summary();
    format!(
        "{{\"text\":{},\"tooltip\":{},\"class\":\"{class}\",\"alt\":\"{class}\"}}",
        json(&text),
        json(&tooltip)
    )
}

/// The bar text, its class and the tooltip. Fetches the stale feeds first, so it can block on the network.
/// The waybar module and the macOS menu bar item both run it about once a minute.
pub fn summary() -> (String, &'static str, String) {
    let settings = Settings::load();
    let mut store = Store::from_cache(&settings.calendars);
    for url in store.stale(&settings.calendars) {
        let result = sync::fetch(&url);
        store.apply(sync::Done { url, result });
    }
    crate::remind::ensure(&store, &settings.calendars);
    let local = tz::local();
    let now = Local::now().with_timezone(&local).naive_local();
    let today = now.date();
    let list = store.instances(&settings.calendars, today, today + Duration::days(2), local);
    let (text, class) = bar_text(&list, now);
    (text, class, tooltip(&list, now))
}

fn bar_text(list: &[Instance], now: NaiveDateTime) -> (String, &'static str) {
    let timed = list.iter().filter(|i| !i.all_day && i.done != Some(true));
    if let Some(i) = timed.clone().find(|i| i.start <= now && now < i.end) {
        return (
            format!("{}  until {}", short(&i.title), i.end.format("%H:%M")),
            "now",
        );
    }
    let horizon = now + Duration::hours(12);
    match timed
        .filter(|i| i.start > now && i.start < horizon)
        .min_by_key(|i| i.start)
    {
        Some(i) if i.start - now <= Duration::minutes(60) => {
            let mins = (i.start - now).num_minutes().max(1);
            (format!("{}  in {mins} min", short(&i.title)), "soon")
        }
        Some(i) => (
            format!("{}  {}", i.start.format("%H:%M"), short(&i.title)),
            "later",
        ),
        None => (String::new(), "free"),
    }
}

fn tooltip(list: &[Instance], now: NaiveDateTime) -> String {
    let today = now.date();
    let mut out = String::new();
    for (label, day) in [("Today", today), ("Tomorrow", today + Duration::days(1))] {
        let items: Vec<&Instance> = list.iter().filter(|i| i.on(day)).collect();
        if !out.is_empty() {
            out.push_str("\n\n");
        }
        out.push_str(&format!("<b>{label}</b>"));
        if items.is_empty() {
            out.push_str("\nNothing planned");
        }
        for i in items {
            let when = if i.all_day {
                "Any time".to_string()
            } else if i.start.date() != day {
                "All day".to_string()
            } else {
                i.start.format("%H:%M").to_string()
            };
            let past = i.done == Some(true) || (!i.all_day && i.end <= now);
            let line = format!("<tt>{when:<7}</tt>  {}", pango(&i.title));
            out.push('\n');
            out.push_str(&if past {
                format!("<span alpha='55%'>{line}</span>")
            } else {
                line
            });
        }
    }
    out
}

fn short(s: &str) -> String {
    let max = 32;
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!(
            "{}…",
            s.chars().take(max - 1).collect::<String>().trim_end()
        )
    }
}

fn pango(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn json(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    fn at(h: u32, m: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 11, 30)
            .unwrap()
            .and_hms_opt(h, m, 0)
            .unwrap()
    }

    fn ev(title: &str, start: NaiveDateTime, mins: i64) -> Instance {
        Instance {
            cal: 0,
            uid: String::new(),
            title: title.into(),
            location: String::new(),
            description: String::new(),
            start,
            end: start + Duration::minutes(mins),
            all_day: false,
            alarm: None,
            done: None,
        }
    }

    #[test]
    fn bar_shows_now_then_soon_then_later() {
        let list = vec![
            ev("Standup", at(9, 30), 15),
            ev("Review & plan", at(11, 0), 60),
        ];
        assert_eq!(
            bar_text(&list, at(9, 35)),
            ("Standup  until 09:45".into(), "now")
        );
        assert_eq!(
            bar_text(&list, at(10, 20)),
            ("Review & plan  in 40 min".into(), "soon")
        );
        assert_eq!(
            bar_text(&list, at(8, 0)),
            ("09:30  Standup".into(), "later")
        );
        assert_eq!(bar_text(&list, at(13, 0)).1, "free");
        let mut task = ev("Call Mari", at(12, 0), 0);
        task.done = Some(false);
        assert_eq!(
            bar_text(&[task.clone()], at(11, 30)).0,
            "Call Mari  in 30 min"
        );
        task.done = Some(true);
        assert_eq!(bar_text(&[task], at(11, 30)).1, "free");
        assert!(tooltip(&list, at(10, 0)).contains("Review &amp; plan"));
    }

    #[test]
    fn json_escapes() {
        assert_eq!(json("a\"b\\c\nd"), "\"a\\\"b\\\\c\\nd\"");
    }
}
