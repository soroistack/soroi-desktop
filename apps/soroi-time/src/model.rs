//! The timer's data, the same for the local store and Soroi Time.

use chrono::{DateTime, Local, Utc};
use eframe::egui::Color32;

#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub client: Option<String>,
    /// A colour id of the web app: teal, blue, violet, pink, red, orange, yellow, green or slate.
    pub color: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub description: String,
    pub project_id: Option<String>,
    pub started_at: DateTime<Utc>,
    /// None while the timer runs.
    pub ended_at: Option<DateTime<Utc>>,
}

impl Entry {
    pub fn length_ms(&self, now: DateTime<Utc>) -> i64 {
        (self.ended_at.unwrap_or(now) - self.started_at).num_milliseconds().max(0)
    }
}

/// Something worked on lately, to start again with one click.
#[derive(Clone, Debug, PartialEq)]
pub struct Work {
    pub description: String,
    pub project_id: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub running: Option<Entry>,
    pub recent: Vec<Work>,
    pub projects: Vec<Project>,
    /// Entries that start today, newest first. The running one too.
    pub today: Vec<Entry>,
    /// The week's finished entries. The running timer adds to it on screen.
    pub week_closed_ms: i64,
}

impl State {
    pub fn project(&self, id: Option<&str>) -> Option<&Project> {
        let id = id?;
        self.projects.iter().find(|p| p.id == id)
    }

    pub fn today_ms(&self, now: DateTime<Utc>) -> i64 {
        self.today.iter().map(|e| e.length_ms(now)).sum()
    }

    pub fn week_ms(&self, now: DateTime<Utc>) -> i64 {
        self.week_closed_ms + self.running.as_ref().map_or(0, |e| e.length_ms(now))
    }

    /// "Code review · Website" for the tray and the menu bar.
    pub fn label(&self, work: &Work) -> String {
        let what = if work.description.is_empty() { "No description" } else { &work.description };
        match self.project(work.project_id.as_deref()) {
            Some(p) => format!("{what} · {}", p.name),
            None => what.to_string(),
        }
    }
}

/// 1:02:03
pub fn clock(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
}

/// 1:02, hours and minutes as the web app shows them.
pub fn hours(ms: i64) -> String {
    let m = ms.max(0) / 60_000;
    format!("{}:{:02}", m / 60, m % 60)
}

pub fn local_time(at: DateTime<Utc>) -> String {
    at.with_timezone(&Local).format("%H:%M").to_string()
}

pub fn project_color(id: &str) -> Color32 {
    match id {
        "teal" => Color32::from_rgb(33, 171, 184),
        "blue" => Color32::from_rgb(64, 135, 222),
        "violet" => Color32::from_rgb(137, 104, 212),
        "pink" => Color32::from_rgb(216, 92, 158),
        "red" => Color32::from_rgb(222, 78, 75),
        "orange" => Color32::from_rgb(225, 133, 40),
        "yellow" => Color32::from_rgb(218, 179, 58),
        "green" => Color32::from_rgb(84, 168, 89),
        _ => Color32::from_rgb(116, 129, 146),
    }
}

pub const COLOR_IDS: [&str; 9] = ["teal", "blue", "violet", "pink", "red", "orange", "yellow", "green", "slate"];

pub fn random_u64() -> u64 {
    use std::io::Read;
    let mut buf = [0u8; 8];
    if std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut buf)).is_ok() {
        return u64::from_le_bytes(buf);
    }
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    h.finish()
}

pub fn new_id() -> String {
    format!("{:016x}{:016x}", random_u64(), random_u64())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_lengths() {
        assert_eq!(clock(3_723_000), "1:02:03");
        assert_eq!(clock(-5), "0:00:00");
        assert_eq!(hours(5_400_000), "1:30");
    }
}
