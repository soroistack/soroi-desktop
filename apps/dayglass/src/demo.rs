//! Made-up calendars around today, for screenshots and for a first look without a real calendar.

use chrono::{Datelike, Duration, Local, NaiveDate, Weekday};

use crate::settings::{Calendar, Hue};

pub fn is_demo(url: &str) -> bool {
    url.starts_with("demo:")
}

pub fn calendars() -> Vec<Calendar> {
    [
        ("Work", "demo:work", Hue::Iris),
        ("Personal", "demo:personal", Hue::Foam),
        ("Holidays", "demo:holidays", Hue::Gold),
    ]
    .into_iter()
    .map(|(name, url, hue)| Calendar {
        name: name.into(),
        url: url.into(),
        hue,
        on: true,
    })
    .collect()
}

fn ymd(d: NaiveDate) -> String {
    d.format("%Y%m%d").to_string()
}

fn timed(uid: &str, title: &str, day: NaiveDate, start: &str, end: &str, extra: &str) -> String {
    format!(
        "BEGIN:VEVENT\nUID:{uid}\nSUMMARY:{title}\nDTSTART;TZID=Europe/Tallinn:{}T{start}00\nDTEND;TZID=Europe/Tallinn:{}T{end}00\n{extra}END:VEVENT\n",
        ymd(day),
        ymd(day)
    )
}

fn all_day(uid: &str, title: &str, from: NaiveDate, days: i64, extra: &str) -> String {
    format!(
        "BEGIN:VEVENT\nUID:{uid}\nSUMMARY:{title}\nDTSTART;VALUE=DATE:{}\nDTEND;VALUE=DATE:{}\n{extra}END:VEVENT\n",
        ymd(from),
        ymd(from + Duration::days(days))
    )
}

pub fn feed(url: &str) -> String {
    let today = Local::now().date_naive();
    let monday = today - Duration::days(today.weekday().num_days_from_monday() as i64);
    let day = |n: i64| today + Duration::days(n);
    let mut body = String::new();
    match url {
        "demo:work" => {
            body += "X-WR-CALNAME:Work\n";
            body += &timed(
                "standup",
                "Standup",
                monday - Duration::days(21),
                "0930",
                "0945",
                "LOCATION:Google Meet\nRRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH,FR\n",
            );
            body += &timed(
                "review",
                "Design review",
                day(0),
                "1100",
                "1200",
                "LOCATION:Room Saturn\n",
            );
            body += &timed(
                "lunch",
                "Lunch with Mari",
                day(0),
                "1230",
                "1330",
                "LOCATION:Kohvik Rost\n",
            );
            body += &timed("focus", "Focus time", day(0), "1400", "1630", "");
            body += &timed(
                "1on1",
                "1:1 with Jaan",
                day(1),
                "1500",
                "1530",
                "RRULE:FREQ=WEEKLY;COUNT=8\n",
            );
            body += &timed("release", "Release v2.4", day(2), "1600", "1700", "");
            body += &timed(
                "retro",
                "Sprint retro",
                day(4),
                "1300",
                "1400",
                "RRULE:FREQ=WEEKLY;INTERVAL=2\n",
            );
            body += &timed(
                "plan",
                "Quarter planning",
                day(9),
                "1000",
                "1500",
                "LOCATION:Telliskivi 60a\n",
            );
            body += &all_day("offsite", "Team offsite", day(15), 2, "LOCATION:Otepää\n");
        }
        "demo:personal" => {
            body += "X-WR-CALNAME:Personal\n";
            body += &timed(
                "gym",
                "Gym",
                monday + Duration::days(1) - Duration::days(28),
                "1830",
                "1930",
                "RRULE:FREQ=WEEKLY;BYDAY=TU,TH\n",
            );
            body += &timed(
                "dentist",
                "Dentist",
                day(3),
                "0815",
                "0900",
                "LOCATION:Kristiine Hambakliinik\n",
            );
            body += &timed("dinner", "Dinner at Lore's", day(0), "1900", "2130", "");
            body += &timed(
                "concert",
                "Concert: Vaiko Eplik",
                day(6),
                "2000",
                "2230",
                "LOCATION:Vaba Lava\n",
            );
            body += &all_day("trip", "Riga trip", day(11), 3, "");
            body += &timed(
                "market",
                "Farmers market",
                next(today, Weekday::Sat),
                "1000",
                "1100",
                "RRULE:FREQ=WEEKLY;BYDAY=SA\n",
            );
        }
        _ => {
            body += "X-WR-CALNAME:Holidays\n";
            for (m, d, name) in [
                (12, 24, "Christmas Eve"),
                (12, 25, "Christmas Day"),
                (12, 26, "Boxing Day"),
                (1, 1, "New Year's Day"),
                (2, 24, "Independence Day"),
            ] {
                let year = if (m, d) >= (today.month(), today.day()) || m == 12 {
                    today.year()
                } else {
                    today.year() + 1
                };
                if let Some(date) = NaiveDate::from_ymd_opt(year, m, d) {
                    body += &all_day(&format!("h{m}{d}"), name, date, 1, "");
                }
            }
        }
    }
    format!("BEGIN:VCALENDAR\nVERSION:2.0\n{body}END:VCALENDAR\n")
}

fn next(from: NaiveDate, wd: Weekday) -> NaiveDate {
    let ahead =
        (7 + wd.num_days_from_monday() as i64 - from.weekday().num_days_from_monday() as i64) % 7;
    from + Duration::days(ahead)
}
