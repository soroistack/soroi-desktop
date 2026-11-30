use std::sync::mpsc::Sender;
use std::thread;

use eframe::egui;

use crate::model::{Note, Rule};
use crate::{archive, client, rules};

#[derive(Clone, Debug)]
pub enum Action {
    /// Shows the note as a popup again.
    ShowAgain {
        key: String,
        summary: String,
    },
    /// Removes notes from the history.
    Delete {
        notes: Vec<Note>,
        what: String,
    },
    ClearAll,
    SetPaused(bool),
    SetRule {
        app: String,
        rule: Rule,
    },
}

pub struct Outcome {
    pub ok: bool,
    pub title: String,
    pub detail: String,
    /// The notes this action removed. The list hides them before the next read.
    pub removed: Vec<String>,
}

pub fn spawn(ctx: egui::Context, tx: Sender<Outcome>, a: Action, demo: bool) {
    thread::spawn(move || {
        let o = if demo { demo_outcome(&a) } else { run(&a) };
        let _ = tx.send(o);
        ctx.request_repaint();
    });
}

fn outcome(r: Result<(), String>, title: &str, detail: &str, removed: Vec<String>) -> Outcome {
    match r {
        Ok(()) => Outcome { ok: true, title: title.into(), detail: detail.into(), removed },
        Err(e) => Outcome { ok: false, title: "Failed".into(), detail: e, removed: Vec::new() },
    }
}

fn removed_keys(a: &Action) -> Vec<String> {
    match a {
        Action::Delete { notes, .. } => notes.iter().map(|n| n.key.clone()).collect(),
        _ => Vec::new(),
    }
}

fn run(a: &Action) -> Outcome {
    match a {
        Action::ShowAgain { key, summary } => outcome(client::show_again(key), "Shown again", summary, Vec::new()),
        Action::Delete { notes, what } => {
            let keys: Vec<String> = notes.iter().map(|n| n.key.clone()).collect();
            let r = client::delete(&keys).unwrap_or_else(|| archive::remove(&keys.iter().cloned().collect()));
            outcome(r, "Deleted", what, keys)
        }
        Action::ClearAll => {
            outcome(client::clear().unwrap_or_else(archive::clear), "Cleared the history", "", Vec::new())
        }
        Action::SetPaused(on) => {
            let (title, detail) = if *on {
                ("Do not disturb is on", "Only critical notifications pop up")
            } else {
                ("Do not disturb is off", "")
            };
            outcome(client::set_paused(*on), title, detail, Vec::new())
        }
        Action::SetRule { app, rule } => {
            let title = match rule {
                Rule::Show => "Popups on",
                Rule::Silent => "Silent",
                Rule::Block => "Blocked",
            };
            outcome(rules::set(app, *rule), title, app, Vec::new())
        }
    }
}

fn demo_outcome(a: &Action) -> Outcome {
    Outcome { ok: true, title: "Demo".into(), detail: "Nothing changed".into(), removed: removed_keys(a) }
}
