//! Soroi Time's timer API: `GET /api/timer`, `POST /api/timer/start` and `/api/timer/stop`. Every request
//! carries the desktop token (`tm_…`, bound to one workspace) as `Authorization: Bearer`.

use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::{Value, json};

use crate::model::{Entry, Project, Rule, State, Work};

#[derive(Clone, Debug, PartialEq)]
pub enum ApiError {
    /// The token is wrong, expired or revoked. The app asks the person to connect again.
    Unauthorized,
    Network(String),
    Server(String),
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ApiError::Unauthorized => write!(f, "Connect to Soroi Time again in Settings."),
            ApiError::Network(e) => write!(f, "No connection to Soroi Time: {e}"),
            ApiError::Server(e) => write!(f, "{e}"),
        }
    }
}

#[derive(Clone)]
pub struct Api {
    base: String,
    token: String,
    agent: ureq::Agent,
}

impl Api {
    pub fn new(base: &str, token: &str) -> Api {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(15)))
            .http_status_as_error(false)
            .build()
            .into();
        Api { base: base.trim_end_matches('/').to_string(), token: token.to_string(), agent }
    }

    pub fn state(&self) -> Result<State, ApiError> {
        let res = self
            .agent
            .get(format!("{}/api/timer", self.base))
            .header("Authorization", format!("Bearer {}", self.token))
            .call();
        read(res)
    }

    pub fn start(&self, description: &str, project_id: Option<&str>) -> Result<State, ApiError> {
        self.post("/start", json!({ "description": description.trim(), "projectId": project_id }))
    }

    pub fn stop(&self) -> Result<State, ApiError> {
        self.post("/stop", json!({}))
    }

    /// Fixes this week's entries with the person's "Fix times" rule from the web.
    pub fn fix(&self) -> Result<State, ApiError> {
        self.post("/fix", json!({}))
    }

    fn post(&self, path: &str, body: Value) -> Result<State, ApiError> {
        let res = self
            .agent
            .post(format!("{}/api/timer{path}", self.base))
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Content-Type", "application/json")
            .send(body.to_string());
        read(res)
    }
}

fn read(res: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<State, ApiError> {
    let mut res = res.map_err(|e| ApiError::Network(e.to_string()))?;
    let status = res.status().as_u16();
    let body = res.body_mut().read_to_string().map_err(|e| ApiError::Network(e.to_string()))?;
    if status == 401 {
        return Err(ApiError::Unauthorized);
    }
    let v: Value = serde_json::from_str(&body).map_err(|_| ApiError::Server(format!("Soroi Time answered {status}.")))?;
    if status != 200 {
        return Err(ApiError::Server(v["error"].as_str().unwrap_or("Soroi Time refused it.").to_string()));
    }
    parse_state(&v, Utc::now()).ok_or_else(|| ApiError::Server("Soroi Time sent something this app cannot read.".into()))
}

fn time(v: &Value) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(v.as_str()?).ok().map(|t| t.with_timezone(&Utc))
}

fn entry(v: &Value) -> Option<Entry> {
    Some(Entry {
        id: v["id"].as_str()?.to_string(),
        description: v["description"].as_str().unwrap_or_default().to_string(),
        project_id: v["projectId"].as_str().map(str::to_string),
        started_at: time(&v["startedAt"])?,
        ended_at: time(&v["endedAt"]),
    })
}

pub fn parse_state(v: &Value, now: DateTime<Utc>) -> Option<State> {
    let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
    let running = if v["running"].is_null() { None } else { Some(entry(&v["running"])?) };
    // weekMs counts the running timer up to the server's now. The app adds it up to its own now.
    let week_ms = v["weekMs"].as_f64().unwrap_or(0.0) as i64;
    let running_ms = running.as_ref().map_or(0, |e| e.length_ms(now));
    Some(State {
        recent: list("recent")
            .iter()
            .map(|w| Work {
                description: w["description"].as_str().unwrap_or_default().to_string(),
                project_id: w["projectId"].as_str().map(str::to_string),
            })
            .collect(),
        projects: list("projects")
            .iter()
            .filter_map(|p| {
                Some(Project {
                    id: p["id"].as_str()?.to_string(),
                    name: p["name"].as_str()?.to_string(),
                    client: p["client"].as_str().map(str::to_string),
                    color: p["color"].as_str().unwrap_or("slate").to_string(),
                    bill_percent: 100,
                })
            })
            .collect(),
        today: list("today").iter().filter_map(entry).collect(),
        week_closed_ms: (week_ms - running_ms).max(0),
        week_billed_ms: None,
        // Older servers send no fixRule. Then "Fix times" has nothing to do.
        rule: Rule {
            min_minutes: v["fixRule"]["minMinutes"].as_u64().unwrap_or(0) as u32,
            round_minutes: v["fixRule"]["roundMinutes"].as_u64().unwrap_or(0) as u32,
        },
        running,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_timer_answer() {
        let v = json!({
            "running": { "id": "e1", "description": "Code review", "projectId": "p1", "startedAt": "2026-12-04T08:00:00.000Z", "endedAt": null },
            "recent": [{ "description": "Code review", "projectId": "p1" }],
            "projects": [{ "id": "p1", "name": "Website", "client": "Acme", "color": "teal" }],
            "today": [{ "id": "e1", "description": "Code review", "projectId": "p1", "startedAt": "2026-12-04T08:00:00.000Z", "endedAt": null }],
            "todayMs": 3_600_000,
            "weekMs": 7_200_000,
            "fixRule": { "minMinutes": 30, "roundMinutes": 15 },
        });
        let now = time(&json!("2026-12-04T09:00:00Z")).unwrap();
        let s = parse_state(&v, now).unwrap();
        assert_eq!(s.project(Some("p1")).map(|p| p.name.as_str()), Some("Website"));
        assert_eq!(s.week_closed_ms, 3_600_000);
        assert_eq!(s.week_ms(now), 7_200_000);
        assert_eq!(s.label(&s.recent[0]), "Code review · Website");
        assert_eq!(s.rule, Rule { min_minutes: 30, round_minutes: 15 });
        assert_eq!(s.week_billed_ms, None);
    }
}
