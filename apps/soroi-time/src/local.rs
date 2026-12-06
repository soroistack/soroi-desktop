//! Hours kept on this computer: ~/.local/share/soroi-time/time.json. The window and the tray are two
//! processes, so every change reads the file first and writes it whole through a temp file.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Datelike, Duration, Local, NaiveTime, TimeZone, Utc};
use serde_json::{Value, json};

use crate::model::{COLOR_IDS, Entry, Project, Rule, State, Work, new_id};

const RECENT_DAYS: i64 = 60;
const RECENT_MAX: usize = 8;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Data {
    pub projects: Vec<Project>,
    pub entries: Vec<Entry>,
    /// The billing rule on this computer. "Fix times" uses it too.
    pub rule: Rule,
}

pub fn default_path() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("soroi-time").join("time.json"))
}

fn time(v: &Value) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(v.as_str()?).ok().map(|t| t.with_timezone(&Utc))
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}

fn minutes(v: &Value) -> u32 {
    v.as_u64().map_or(0, |m| m.min(crate::model::MAX_MIN_MINUTES as u64) as u32)
}

/// Midnight of a local day, as UTC.
fn midnight(d: chrono::NaiveDate, now: DateTime<Utc>) -> DateTime<Utc> {
    Local.from_local_datetime(&d.and_time(NaiveTime::MIN)).earliest().map_or(now, |t| t.with_timezone(&Utc))
}

/// Monday 00:00 of this week, in local time.
fn week_start(now: DateTime<Utc>) -> DateTime<Utc> {
    let local = now.with_timezone(&Local);
    midnight(local.date_naive() - Duration::days(local.weekday().num_days_from_monday() as i64), now)
}

impl Data {
    pub fn load(path: &Path) -> Result<Data, String> {
        let raw = match std::fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Data::default()),
            Err(e) => return Err(format!("Cannot read {}: {e}", path.display())),
        };
        let v: Value = serde_json::from_str(&raw).map_err(|e| format!("{} is broken: {e}", path.display()))?;
        let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
        Ok(Data {
            projects: list("projects")
                .iter()
                .filter_map(|p| {
                    Some(Project {
                        id: text(&p["id"])?,
                        name: text(&p["name"])?,
                        client: None,
                        color: text(&p["color"]).unwrap_or_else(|| "slate".into()),
                        bill_percent: p["billPercent"].as_u64().map_or(100, |b| b.clamp(10, 1000) as u32),
                    })
                })
                .collect(),
            entries: list("entries")
                .iter()
                .filter_map(|e| {
                    Some(Entry {
                        id: text(&e["id"])?,
                        description: text(&e["description"]).unwrap_or_default(),
                        project_id: text(&e["projectId"]),
                        started_at: time(&e["startedAt"])?,
                        ended_at: time(&e["endedAt"]),
                    })
                })
                .collect(),
            rule: Rule {
                min_minutes: minutes(&v["billing"]["minMinutes"]),
                round_minutes: minutes(&v["billing"]["roundMinutes"]),
            },
        })
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let v = json!({
            "projects": self.projects.iter().map(|p| json!({ "id": p.id, "name": p.name, "color": p.color, "billPercent": p.bill_percent })).collect::<Vec<_>>(),
            "billing": { "minMinutes": self.rule.min_minutes, "roundMinutes": self.rule.round_minutes },
            "entries": self.entries.iter().map(|e| json!({
                "id": e.id,
                "description": e.description,
                "projectId": e.project_id,
                "startedAt": e.started_at.to_rfc3339(),
                "endedAt": e.ended_at.map(|t| t.to_rfc3339()),
            })).collect::<Vec<_>>(),
        });
        let dir = path.parent().ok_or("No data folder.")?;
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let tmp = path.with_extension("json.tmp");
        let body = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
        std::fs::write(&tmp, body).and_then(|_| std::fs::rename(&tmp, path)).map_err(|e| format!("Cannot save {}: {e}", path.display()))
    }

    pub fn stop(&mut self, now: DateTime<Utc>) -> bool {
        let Some(e) = self.entries.iter_mut().find(|e| e.ended_at.is_none()) else { return false };
        e.ended_at = Some(now.max(e.started_at));
        true
    }

    /// Stops a running timer first, as the web app does: one timer per person.
    pub fn start(&mut self, description: &str, project_id: Option<String>, now: DateTime<Utc>) {
        self.stop(now);
        let project_id = project_id.filter(|id| self.projects.iter().any(|p| &p.id == id));
        self.entries.push(Entry {
            id: new_id(),
            description: description.trim().to_string(),
            project_id,
            started_at: now,
            ended_at: None,
        });
    }

    /// Returns the id of the project with this name, made if needed. The colour goes round the list.
    pub fn add_project(&mut self, name: &str) -> Option<String> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        if let Some(p) = self.projects.iter().find(|p| p.name.eq_ignore_ascii_case(name)) {
            return Some(p.id.clone());
        }
        let id = new_id();
        let color = COLOR_IDS[self.projects.len() % COLOR_IDS.len()].to_string();
        self.projects.push(Project { id: id.clone(), name: name.to_string(), client: None, color, bill_percent: 100 });
        Some(id)
    }

    pub fn set_multiplier(&mut self, project_id: &str, percent: u32) {
        if let Some(p) = self.projects.iter_mut().find(|p| p.id == project_id) {
            p.bill_percent = percent.clamp(10, 1000);
        }
    }

    /// "Fix times": this week's finished entries get as long as the rule asks. Starts stay, ends move later.
    /// Returns the time added.
    pub fn fix_week(&mut self, now: DateTime<Utc>) -> i64 {
        let monday = week_start(now);
        let rule = self.rule;
        let mut added = 0;
        for e in self.entries.iter_mut().filter(|e| e.started_at >= monday) {
            let Some(end) = e.ended_at else { continue };
            let ms = (end - e.started_at).num_milliseconds();
            let fixed = rule.apply(ms);
            if fixed > ms {
                e.ended_at = Some(e.started_at + Duration::milliseconds(fixed));
                added += fixed - ms;
            }
        }
        added
    }

    pub fn state(&self, now: DateTime<Utc>) -> State {
        let today = midnight(now.with_timezone(&Local).date_naive(), now);
        let monday = week_start(now);
        let mut newest: Vec<&Entry> = self.entries.iter().collect();
        newest.sort_by_key(|e| std::cmp::Reverse(e.started_at));
        let mut recent: Vec<Work> = Vec::new();
        for e in &newest {
            if e.started_at < now - Duration::days(RECENT_DAYS) || recent.len() == RECENT_MAX {
                break;
            }
            let work = Work { description: e.description.clone(), project_id: e.project_id.clone() };
            if (!work.description.is_empty() || work.project_id.is_some()) && !recent.contains(&work) {
                recent.push(work);
            }
        }
        let week_closed: Vec<&Entry> =
            self.entries.iter().filter(|e| e.started_at >= monday && e.ended_at.is_some()).collect();
        let percent = |id: Option<&str>| {
            id.and_then(|id| self.projects.iter().find(|p| p.id == id)).map_or(100, |p| p.bill_percent) as i64
        };
        State {
            running: self.entries.iter().find(|e| e.ended_at.is_none()).cloned(),
            recent,
            projects: self.projects.clone(),
            today: newest.iter().filter(|e| e.started_at >= today).map(|e| (*e).clone()).collect(),
            week_closed_ms: week_closed.iter().map(|e| e.length_ms(now)).sum(),
            week_billed_ms: Some(
                week_closed
                    .iter()
                    .map(|e| (self.rule.apply(e.length_ms(now)) * percent(e.project_id.as_deref()) + 50) / 100)
                    .sum(),
            ),
            rule: self.rule,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(h: u32, m: u32) -> DateTime<Utc> {
        let d = Local::now().date_naive();
        Local.from_local_datetime(&d.and_hms_opt(h, m, 0).unwrap()).earliest().unwrap().with_timezone(&Utc)
    }

    #[test]
    fn one_timer_runs_and_today_adds_up() {
        let mut data = Data::default();
        let site = data.add_project("Website").unwrap();
        assert_eq!(data.add_project("website"), Some(site.clone()));
        data.start("Header", Some(site.clone()), at(9, 0));
        data.start("Footer", None, at(10, 0));
        assert_eq!(data.entries.iter().filter(|e| e.ended_at.is_none()).count(), 1);
        let state = data.state(at(10, 30));
        assert_eq!(state.running.as_ref().map(|e| e.description.as_str()), Some("Footer"));
        assert_eq!(state.today_ms(at(10, 30)), 90 * 60_000);
        assert_eq!(state.week_ms(at(10, 30)), 90 * 60_000);
        assert_eq!(state.recent[0].description, "Footer");
        assert!(data.stop(at(11, 0)));
        assert!(!data.stop(at(11, 0)));
    }

    #[test]
    fn bills_and_fixes_the_week() {
        let mut data = Data::default();
        let site = data.add_project("Website").unwrap();
        data.set_multiplier(&site, 150);
        data.rule = Rule { min_minutes: 30, round_minutes: 0 };
        data.start("Header", Some(site), at(9, 0));
        data.start("Call", None, at(9, 10));
        data.stop(at(10, 10));
        let state = data.state(at(11, 0));
        assert_eq!(state.week_closed_ms, 70 * 60_000);
        // 30 min * 1.5 + 60 min
        assert_eq!(state.week_billed_ms, Some(105 * 60_000));
        assert_eq!(data.fix_week(at(11, 0)), 20 * 60_000);
        assert_eq!(data.entries[0].ended_at, Some(at(9, 30)));
        assert_eq!(data.fix_week(at(11, 0)), 0);
    }

    #[test]
    fn saves_and_loads() {
        let dir = std::env::temp_dir().join(format!("soroi-time-test-{}", new_id()));
        let path = dir.join("time.json");
        let mut data = Data::default();
        let id = data.add_project("Support");
        data.set_multiplier(id.as_deref().unwrap(), 125);
        data.rule = Rule { min_minutes: 15, round_minutes: 5 };
        data.start("Calls", id, at(8, 0));
        data.save(&path).unwrap();
        assert_eq!(Data::load(&path).unwrap(), data);
        let _ = std::fs::remove_dir_all(dir);
    }
}
