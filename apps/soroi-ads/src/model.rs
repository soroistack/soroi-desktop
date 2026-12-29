//! What the web app sends: the queue, the runs and when work is due.

use chrono::{DateTime, Local, NaiveTime, Utc};
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub id: String,
    /// "reply" or "post".
    pub kind: String,
    pub network: String,
    pub url: Option<String>,
    pub title: String,
    pub why: String,
    pub draft: String,
    /// The text the person approved.
    pub text: Option<String>,
    pub status: String,
    /// Posting started long ago and never ended.
    pub stopped: bool,
    pub error: Option<String>,
    pub sent_url: Option<String>,
    /// The network bans AI-written text, so the person writes there.
    pub by_hand: bool,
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
    pub started_at: DateTime<Utc>,
    /// "running", "done", "failed" or "stopped".
    pub state: String,
    pub summary: String,
    pub items: u64,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// The web app's address.
    pub url: String,
    pub brief: String,
    /// Network and name of each of the person's accounts.
    pub accounts: Vec<(String, String)>,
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
        kind: text(&v["kind"]),
        network: text(&v["network"]),
        url: some("url"),
        title: text(&v["title"]),
        why: text(&v["why"]),
        draft: text(&v["draft"]),
        text: some("sentText"),
        status: text(&v["status"]),
        stopped: v["stopped"] == true,
        error: some("error"),
        sent_url: some("sentUrl"),
        by_hand: v["answerYourself"] == true,
        decided_at: time(&v["decidedAt"]),
    }
}

fn run(v: &Value) -> Option<Run> {
    let steps = v["steps"].as_array().into_iter().flatten();
    Some(Run {
        id: text(&v["id"]),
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
            brief: text(&v["brief"]),
            accounts: v["accounts"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|a| (text(&a["network"]), text(&a["handle"])))
                .collect(),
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

    /// A person asked for a run, or the daily time has passed, and no run started since.
    pub fn look_is_due(&self, now: DateTime<Local>) -> bool {
        let last = self.runs.first().map(|r| r.started_at);
        let after_last = |t: DateTime<Utc>| last.is_none_or(|l| l < t);
        let daily = self
            .daily_at
            .as_deref()
            .and_then(|t| NaiveTime::parse_from_str(t, "%H:%M").ok())
            .and_then(|t| now.date_naive().and_time(t).and_local_timezone(Local).earliest())
            .is_some_and(|t| t <= now && after_last(t.with_timezone(&Utc)));
        self.running().is_none() && (daily || self.requested_at.is_some_and(after_last))
    }

    /// What the person must do on the web before a run makes sense.
    pub fn missing(&self) -> Option<&'static str> {
        if self.accounts.is_empty() {
            Some("Add your accounts on the web first")
        } else if self.brief.is_empty() {
            Some("Write the social brief on the web first")
        } else {
            None
        }
    }

    /// The next approved text to post. A network with a post that went wrong waits until the
    /// person has looked at it: the network may ask to sign in or warn about the account.
    pub fn next_post(&self) -> Option<&Item> {
        self.outgoing.iter().find(|i| i.status == "approved" && !self.held(i))
    }

    pub fn held(&self, item: &Item) -> bool {
        self.outgoing.iter().any(|o| o.network == item.network && o.unclear())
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
    use serde_json::json;

    fn started(at: DateTime<Local>) -> Run {
        let at = at.with_timezone(&Utc);
        Run { id: "r".into(), started_at: at, state: "done".into(), summary: String::new(), items: 0, steps: vec![] }
    }

    #[test]
    fn looks_once_a_day_and_when_asked() {
        let at = |h: u32, m: u32| {
            let day = Local::now().date_naive().and_hms_opt(h, m, 0).unwrap();
            day.and_local_timezone(Local).earliest().unwrap()
        };
        let mut s = State { daily_at: Some("09:00".into()), ..State::default() };
        assert!(!s.look_is_due(at(8, 59)));
        assert!(s.look_is_due(at(9, 0)));
        s.runs = vec![started(at(9, 0) - Duration::days(1))];
        assert!(s.look_is_due(at(15, 0)));
        s.runs = vec![started(at(9, 1))];
        assert!(!s.look_is_due(at(15, 0)));
        s.requested_at = Some(at(14, 0).with_timezone(&Utc));
        assert!(s.look_is_due(at(15, 0)));
        s.runs[0].state = "running".into();
        assert!(!s.look_is_due(at(15, 0)));
    }

    #[test]
    fn a_failed_post_holds_its_network() {
        let item = |id: &str, network: &str, status: &str| json!({ "id": id, "network": network, "status": status });
        let s = State::parse(&json!({
            "outgoing": [item("a", "x", "failed"), item("b", "x", "approved"), item("c", "reddit", "approved")],
        }));
        assert_eq!(s.next_post().map(|i| i.id.as_str()), Some("c"));
    }
}
