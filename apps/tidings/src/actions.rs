use std::collections::HashSet;
use std::sync::mpsc::Sender;
use std::thread;

use eframe::egui;

use crate::model::{Note, Rule};
use crate::{archive, dunst, rules};

#[derive(Clone, Debug)]
pub enum Action {
    /// Pops the note out of dunst's history, so it shows as a popup again.
    ShowAgain {
        id: i64,
        summary: String,
    },
    /// Removes notes from the archive and from dunst's history.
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
        Action::ShowAgain { id, summary } => {
            outcome(dunst::ctl(&["history-pop", &id.to_string()]).map(|_| ()), "Shown again", summary, Vec::new())
        }
        Action::Delete { notes, what } => {
            let keys: HashSet<String> = notes.iter().map(|n| n.key.clone()).collect();
            // Only live notes have a dunst ID that still points at them.
            let dunst_err = notes
                .iter()
                .filter(|n| n.live)
                .find_map(|n| dunst::ctl(&["history-rm", &n.dunst_id.to_string()]).err());
            let r = archive::remove(&keys).and(dunst_err.map_or(Ok(()), Err));
            outcome(r, "Deleted", what, removed_keys(a))
        }
        Action::ClearAll => {
            let r = archive::clear().and(dunst::ctl(&["history-clear"]).map(|_| ()));
            outcome(r, "Cleared the history", "", Vec::new())
        }
        Action::SetPaused(on) => {
            let r = dunst::ctl(&["set-paused", if *on { "true" } else { "false" }]).map(|_| ());
            let (title, detail) = if *on {
                ("Do not disturb is on", "Popups wait until you turn it off")
            } else {
                ("Do not disturb is off", "")
            };
            outcome(r, title, detail, Vec::new())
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
