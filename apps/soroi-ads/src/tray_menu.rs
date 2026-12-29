//! What the tray menu shows.

use crate::worker::Shared;

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// A line of text, not clickable.
    Info(String),
    Action { id: &'static str, label: String },
    Separator,
}

pub fn line(shared: &Shared) -> String {
    let status = &shared.status;
    let waiting = shared.state.as_ref().map_or(0, |s| s.waiting.len());
    if status.run.is_some() {
        "Looking for threads".into()
    } else if status.item.is_some() {
        "Posting".into()
    } else if !status.problem.is_empty() {
        status.problem.clone()
    } else if waiting > 0 {
        format!("{waiting} to approve")
    } else {
        "Nothing to approve".into()
    }
}

pub fn items(shared: &Shared) -> Vec<Item> {
    let act = |id, label: &str| Item::Action { id, label: label.into() };
    vec![
        Item::Info(line(shared)),
        if shared.status.busy() { act("stop", "Stop") } else { act("look", "Look for threads now") },
        Item::Separator,
        act("open", "Open Ads"),
        act("quit", "Quit"),
    ]
}
