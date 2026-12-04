//! What the tray and the menu bar show, the same on Linux and macOS.

use chrono::Utc;

use crate::backend::Cmd;
use crate::model::{State, Work, clock, hours};

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// A line of text, not clickable.
    Info(String),
    Action { id: &'static str, label: String },
    Separator,
}

pub const RECENT_IDS: [&str; 4] = ["recent-0", "recent-1", "recent-2", "recent-3"];

/// Stop when a timer runs, else start the newest work again.
pub fn toggle_cmd(state: &State) -> Cmd {
    if state.running.is_some() {
        return Cmd::Stop;
    }
    let last = state.recent.first().cloned().unwrap_or(Work { description: String::new(), project_id: None });
    Cmd::Start { description: last.description, project_id: last.project_id }
}

/// The recent work behind the menu's "start" items, in order.
pub fn startable(state: &State) -> Vec<Work> {
    state
        .recent
        .iter()
        .filter(|w| {
            state.running.as_ref().is_none_or(|r| r.description != w.description || r.project_id != w.project_id)
        })
        .take(RECENT_IDS.len())
        .cloned()
        .collect()
}

pub fn items(state: Option<&State>, problem: Option<&str>) -> Vec<Item> {
    let mut out = Vec::new();
    if let Some(p) = problem {
        out.push(Item::Info(p.to_string()));
    }
    if let Some(s) = state {
        let now = Utc::now();
        match &s.running {
            Some(r) => {
                let work = Work { description: r.description.clone(), project_id: r.project_id.clone() };
                out.push(Item::Info(format!("{}  {}", hours(r.length_ms(now)), s.label(&work))));
                out.push(Item::Action { id: "stop", label: "Stop".into() });
            }
            None => {
                out.push(Item::Info("No timer runs".into()));
                out.push(Item::Action { id: "start", label: "Start a timer".into() });
            }
        }
        let list = startable(s);
        if !list.is_empty() {
            out.push(Item::Separator);
            for (id, w) in RECENT_IDS.iter().zip(&list) {
                out.push(Item::Action { id, label: s.label(w) });
            }
        }
        out.push(Item::Separator);
        out.push(Item::Info(format!("Today {}", hours(s.today_ms(now)))));
    }
    out.push(Item::Separator);
    out.push(Item::Action { id: "open", label: "Open Time".into() });
    out.push(Item::Action { id: "quit", label: "Quit".into() });
    out
}

/// The command behind a menu item, or None for "open" and "quit".
pub fn command(state: Option<&State>, id: &str) -> Option<Cmd> {
    match id {
        "stop" => Some(Cmd::Stop),
        "start" => Some(Cmd::Start { description: String::new(), project_id: None }),
        _ => {
            let i = RECENT_IDS.iter().position(|r| *r == id)?;
            let w = startable(state?).into_iter().nth(i)?;
            Some(Cmd::Start { description: w.description, project_id: w.project_id })
        }
    }
}

/// The text next to the icon on macOS and the tooltip on Linux.
pub fn title(state: Option<&State>) -> Option<String> {
    let r = state?.running.as_ref()?;
    Some(clock(r.length_ms(Utc::now())).rsplit_once(':').map_or_else(String::new, |(hm, _)| hm.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Entry;

    fn state(running: bool) -> State {
        State {
            running: running.then(|| Entry {
                id: "e".into(),
                description: "Review".into(),
                project_id: None,
                started_at: Utc::now() - chrono::Duration::minutes(83),
                ended_at: None,
            }),
            recent: vec![
                Work { description: "Review".into(), project_id: None },
                Work { description: "Calls".into(), project_id: None },
            ],
            ..State::default()
        }
    }

    #[test]
    fn menu_stops_or_starts_again() {
        let s = state(true);
        assert_eq!(toggle_cmd(&s), Cmd::Stop);
        assert_eq!(title(Some(&s)).as_deref(), Some("1:23"));
        assert_eq!(command(Some(&s), "recent-0"), Some(Cmd::Start { description: "Calls".into(), project_id: None }));
        let idle = state(false);
        assert_eq!(toggle_cmd(&idle), Cmd::Start { description: "Review".into(), project_id: None });
        assert!(items(Some(&idle), None).contains(&Item::Info("No timer runs".into())));
        assert_eq!(title(Some(&idle)), None);
    }
}
