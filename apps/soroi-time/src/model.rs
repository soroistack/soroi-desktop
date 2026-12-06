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
    /// Billed hours per worked hour, in percent: 150 bills 1 h as 1.5 h. Local projects only; Soroi keeps it on the web.
    pub bill_percent: u32,
}

/// A minimum length per entry and a step to round up to, in minutes. 0 turns a part off.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rule {
    pub min_minutes: u32,
    pub round_minutes: u32,
}

pub const ROUND_STEPS: [u32; 7] = [0, 5, 6, 10, 15, 30, 60];
pub const MAX_MIN_MINUTES: u32 = 480;
/// Shorter entries are clicks by mistake. The rule leaves them alone, as the web app does.
const SHORT_ENTRY_MS: i64 = 60_000;

impl Rule {
    pub fn is_set(&self) -> bool {
        self.min_minutes > 0 || self.round_minutes > 0
    }

    /// The length after the rule. The same sum as `ruledMs` in the web app.
    pub fn apply(&self, ms: i64) -> i64 {
        if ms < SHORT_ENTRY_MS {
            return ms;
        }
        let mut out = ms.max(self.min_minutes as i64 * 60_000);
        if self.round_minutes > 0 {
            let step = self.round_minutes as i64 * 60_000;
            out = (out + step - 1) / step * step;
        }
        out
    }

    /// "At least 30 min per entry, rounded up to 15 min."
    pub fn text(&self) -> String {
        let mut parts = Vec::new();
        if self.min_minutes > 0 {
            parts.push(format!("at least {} min per entry", self.min_minutes));
        }
        if self.round_minutes > 0 {
            parts.push(format!("rounded up to {} min", self.round_minutes));
        }
        if parts.is_empty() {
            return "No rule.".to_string();
        }
        let text = parts.join(", ");
        format!("{}{}.", text[..1].to_uppercase(), &text[1..])
    }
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
    /// The week's finished entries after the rule and the multipliers. Local only: Soroi bills on the web.
    pub week_billed_ms: Option<i64>,
    /// The rule "Fix times" uses. Local: the billing rule of this computer. Soroi: the person's rule from the web.
    pub rule: Rule,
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

    /// The week's billed time, the running timer included. None with Soroi: it bills on the web.
    pub fn billed_ms(&self, now: DateTime<Utc>) -> Option<i64> {
        let running = self.running.as_ref().map_or(0, |e| {
            let percent = self.project(e.project_id.as_deref()).map_or(100, |p| p.bill_percent) as i64;
            (self.rule.apply(e.length_ms(now)) * percent + 50) / 100
        });
        self.week_billed_ms.map(|closed| closed + running)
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

    #[test]
    fn rule_raises_and_rounds_like_the_web_app() {
        let min = 60_000;
        let rule = Rule { min_minutes: 30, round_minutes: 15 };
        assert_eq!(rule.apply(10 * min), 30 * min);
        assert_eq!(rule.apply(31 * min), 45 * min);
        assert_eq!(rule.apply(45 * min), 45 * min);
        assert_eq!(rule.apply(20_000), 20_000);
        assert_eq!(rule.text(), "At least 30 min per entry, rounded up to 15 min.");
        assert_eq!(Rule::default().text(), "No rule.");
    }
}
