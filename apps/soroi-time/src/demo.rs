//! Made-up hours for `--demo` and screenshots. Nothing is saved. The clock moves to 14:20 today, so
//! a screenshot shows a working afternoon at any hour.

use chrono::{Duration, Local, NaiveTime, TimeZone, Utc};

use crate::local::Data;
use crate::model::{Entry, Project, Rule};

pub fn data() -> (Data, Duration) {
    let today = Local::now().date_naive();
    let at = |days: i64, h: u32, m: u32| {
        let d = today - Duration::days(days);
        Local
            .from_local_datetime(&d.and_time(NaiveTime::from_hms_opt(h, m, 0).unwrap_or(NaiveTime::MIN)))
            .earliest()
            .map_or_else(Utc::now, |t| t.with_timezone(&Utc))
    };
    let shift = at(0, 14, 20) - Utc::now();
    let project = |id: &str, name: &str, color: &str| Project {
        id: id.into(),
        name: name.into(),
        client: None,
        color: color.into(),
        bill_percent: if id == "site" { 150 } else { 100 },
    };
    let entry = |id: &str, what: &str, p: &str, from: (i64, u32, u32), to: Option<(i64, u32, u32)>| Entry {
        id: id.into(),
        description: what.into(),
        project_id: Some(p.into()),
        started_at: at(from.0, from.1, from.2),
        ended_at: to.map(|t| at(t.0, t.1, t.2)),
    };
    let data = Data {
        projects: vec![
            project("site", "Booking page", "teal"),
            project("app", "Warehouse app", "blue"),
            project("help", "Support", "orange"),
            project("sync", "Team meetings", "slate"),
        ],
        entries: vec![
            entry("a", "Payment step", "site", (1, 9, 0), Some((1, 12, 30))),
            entry("b", "Login issue", "help", (1, 13, 15), Some((1, 14, 45))),
            entry("c", "Barcode scanner", "app", (1, 15, 0), Some((1, 17, 30))),
            entry("d", "Calendar widget", "site", (0, 8, 45), Some((0, 11, 15))),
            entry("e", "Weekly sync", "sync", (0, 11, 30), Some((0, 12, 15))),
            entry("g", "Reply about prices", "help", (0, 12, 40), Some((0, 12, 52))),
            entry("f", "Offline mode", "app", (0, 13, 5), None),
        ],
        rule: Rule { min_minutes: 30, round_minutes: 0 },
    };
    (data, shift)
}
