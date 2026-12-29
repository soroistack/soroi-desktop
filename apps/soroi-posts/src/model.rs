//! What the web app sends: the queue, the runs and when work is due.

use chrono::{DateTime, Local, NaiveTime, Utc};
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub id: String,
    pub brand: String,
    /// The name of the brand's own Rove.
    pub space: String,
    pub network: String,
    /// The brand's account on this network. The text goes out from no other one.
    pub handle: String,
    pub url: String,
    pub title: String,
    pub why: String,
    pub draft: String,
    /// The text the person approved.
    pub text: Option<String>,
    pub status: String,
    /// The click on send started long ago and never ended.
    pub stopped: bool,
    pub error: Option<String>,
    pub sent_url: Option<String>,
    pub decided_at: Option<DateTime<Utc>>,
}

impl Item {
    /// It failed or stopped, and maybe it went out. Only the person can tell.
    pub fn unclear(&self) -> bool {
        self.status == "failed" || self.stopped
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub at: DateTime<Utc>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub id: String,
    pub brand: String,
    pub started_at: DateTime<Utc>,
    /// "running", "done", "failed" or "stopped".
    pub state: String,
    pub summary: String,
    pub items: u64,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Brand {
    pub id: String,
    pub name: String,
    /// The name of its own Rove, with its own logins.
    pub space: String,
    pub brief: String,
    /// Network and name of each of its accounts.
    pub accounts: Vec<(String, String)>,
    pub looked_at: Option<DateTime<Utc>>,
}

impl Brand {
    pub fn account(&self, network: &str) -> Option<&str> {
        self.accounts.iter().find(|(n, _)| n == network).map(|(_, name)| name.as_str())
    }

    fn is_ready(&self) -> bool {
        !self.accounts.is_empty() && !self.brief.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// The web app's address.
    pub url: String,
    pub brands: Vec<Brand>,
    pub daily_at: Option<String>,
    pub requested_at: Option<DateTime<Utc>>,
    pub waiting: Vec<Item>,
    pub outgoing: Vec<Item>,
    pub decided: Vec<Item>,
    pub runs: Vec<Run>,
}

pub fn network_name(key: &str) -> &str {
    match key {
        "x" => "X",
        "reddit" => "Reddit",
        "hackernews" => "Hacker News",
        "linkedin" => "LinkedIn",
        "bluesky" => "Bluesky",
        "instagram" => "Instagram",
        "facebook" => "Facebook",
        other => other,
    }
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn time(v: &Value) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(v.as_str()?).ok().map(|t| t.with_timezone(&Utc))
}

fn item(v: &Value) -> Item {
    let some = |k: &str| v[k].as_str().map(str::to_string);
    Item {
        id: text(&v["id"]),
        network: text(&v["network"]),
        brand: text(&v["brand"]),
        space: text(&v["space"]),
        handle: text(&v["handle"]),
        url: text(&v["url"]),
        title: text(&v["title"]),
        why: text(&v["why"]),
        draft: text(&v["draft"]),
        text: some("sentText"),
        status: text(&v["status"]),
        stopped: v["stopped"] == true,
        error: some("error"),
        sent_url: some("sentUrl"),
        decided_at: time(&v["decidedAt"]),
    }
}

fn brand(v: &Value) -> Brand {
    let accounts = v["accounts"].as_array().into_iter().flatten();
    Brand {
        id: text(&v["id"]),
        name: text(&v["name"]),
        space: text(&v["space"]),
        brief: text(&v["brief"]),
        accounts: accounts.map(|a| (text(&a["network"]), text(&a["handle"]))).collect(),
        looked_at: time(&v["lookedAt"]),
    }
}

fn run(v: &Value) -> Option<Run> {
    let steps = v["steps"].as_array().into_iter().flatten();
    Some(Run {
        id: text(&v["id"]),
        brand: text(&v["brand"]),
        started_at: time(&v["startedAt"])?,
        state: text(&v["state"]),
        summary: text(&v["summary"]),
        items: v["items"].as_u64().unwrap_or(0),
        steps: steps.filter_map(|s| Some(Step { at: time(&s["at"])?, text: text(&s["text"]) })).collect(),
    })
}

impl State {
    pub fn parse(v: &Value) -> State {
        let items = |k: &str| v[k].as_array().into_iter().flatten().map(item).collect();
        State {
            url: text(&v["url"]),
            brands: v["brands"].as_array().into_iter().flatten().map(brand).collect(),
            daily_at: v["worker"]["dailyAt"].as_str().map(str::to_string),
            requested_at: time(&v["worker"]["requestedAt"]),
            waiting: items("waiting"),
            outgoing: items("outgoing"),
            decided: items("decided"),
            runs: v["runs"].as_array().into_iter().flatten().filter_map(run).collect(),
        }
    }

    pub fn running(&self) -> Option<&Run> {
        self.runs.first().filter(|r| r.state == "running")
    }

    /// The next brand to look for threads for. Each brand gets one run after "Look now" and after the daily time.
    pub fn due(&self, now: DateTime<Local>) -> Option<&Brand> {
        let daily = self
            .daily_at
            .as_deref()
            .and_then(|t| NaiveTime::parse_from_str(t, "%H:%M").ok())
            .and_then(|t| now.date_naive().and_time(t).and_local_timezone(Local).earliest())
            .filter(|t| *t <= now)
            .map(|t| t.with_timezone(&Utc));
        let asked = daily.max(self.requested_at)?;
        let mut brands = self.brands.iter().filter(|b| b.is_ready() && b.looked_at.is_none_or(|l| l < asked));
        brands.next().filter(|_| self.running().is_none())
    }

    /// What the person must do on the web before a run makes sense.
    pub fn missing(&self) -> Option<&'static str> {
        if self.brands.is_empty() {
            Some("Add a brand on the web first")
        } else if !self.brands.iter().any(Brand::is_ready) {
            Some("Give a brand its accounts and a brief on the web first")
        } else {
            None
        }
    }

    /// The queue from top to bottom: what is on its way out, then what waits.
    pub fn queue(&self) -> impl Iterator<Item = &Item> {
        self.outgoing.iter().chain(&self.waiting)
    }
}

pub fn random_u64() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new().build_hasher().finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;

    #[test]
    fn looks_once_a_day_for_each_brand_and_when_asked() {
        let at = |h: u32, m: u32| {
            let day = Local::now().date_naive().and_hms_opt(h, m, 0).unwrap();
            day.and_local_timezone(Local).earliest().unwrap()
        };
        let brand = |id: &str, looked: DateTime<Local>| Brand {
            id: id.into(),
            brief: "Tyres".into(),
            accounts: vec![("x".into(), "acme".into())],
            looked_at: Some(looked.with_timezone(&Utc)),
            ..Brand::default()
        };
        let yesterday = at(9, 0) - Duration::days(1);
        let mut s = State { daily_at: Some("09:00".into()), ..State::default() };
        s.brands = vec![brand("a", yesterday), brand("b", yesterday)];
        let due = |s: &State, now| s.due(now).map(|b| b.id.clone());
        assert_eq!(due(&s, at(8, 59)), None);
        assert_eq!(due(&s, at(9, 0)).unwrap(), "a");
        s.brands[0].looked_at = Some(at(9, 1).with_timezone(&Utc));
        assert_eq!(due(&s, at(15, 0)).unwrap(), "b");
        s.brands[1].looked_at = Some(at(9, 20).with_timezone(&Utc));
        assert_eq!(due(&s, at(15, 0)), None);
        s.requested_at = Some(at(14, 0).with_timezone(&Utc));
        assert_eq!(due(&s, at(15, 0)).unwrap(), "a");
        s.brands[0].brief.clear();
        assert_eq!(due(&s, at(15, 0)).unwrap(), "b");
        s.runs = vec![Run {
            id: "r".into(),
            brand: "A".into(),
            started_at: at(14, 1).with_timezone(&Utc),
            state: "running".into(),
            summary: String::new(),
            items: 0,
            steps: vec![],
        }];
        assert_eq!(due(&s, at(15, 0)), None);
    }
}
