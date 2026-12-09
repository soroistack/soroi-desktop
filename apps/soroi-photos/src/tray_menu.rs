//! What the tray and the menu bar show, the same on Linux and macOS.

use std::sync::atomic::Ordering;

use crate::status::{Phase, Status, ago};

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// A line of text, not clickable.
    Info(String),
    Action { id: &'static str, label: String },
    Separator,
}

/// The tray glyph: idle, busy (arrow) or needs attention.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Glyph {
    Idle,
    Busy,
    Alert,
}

pub fn glyph(s: &Status) -> Glyph {
    match s.phase {
        Phase::Scanning | Phase::Uploading => Glyph::Busy,
        Phase::SignedOut | Phase::Offline | Phase::NotConnected => Glyph::Alert,
        _ => Glyph::Idle,
    }
}

pub fn last_synced(s: &Status, now_ms: i64) -> String {
    match s.last_synced {
        Some(t) => format!("Last synced {}", ago(t, now_ms)),
        None => "Not synced yet".into(),
    }
}

/// The progress line under the headline, while a file goes up.
pub fn progress(s: &Status) -> Option<String> {
    if s.phase != Phase::Uploading {
        return None;
    }
    let file = s.current.as_deref()?;
    if s.current_size == 0 {
        return Some(file.to_string());
    }
    let pct = (s.current_sent.min(s.current_size) * 100 / s.current_size).min(100);
    Some(format!("{file} · {pct}%"))
}

pub fn items(s: &Status, paused: bool, now_ms: i64) -> Vec<Item> {
    let mut out = vec![Item::Info(s.headline())];
    if let Some(p) = progress(s) {
        out.push(Item::Info(p));
    }
    out.push(Item::Info(last_synced(s, now_ms)));
    if s.found > 0 {
        out.push(Item::Info(format!("{} of {} in Soroi Photos", s.on_server, s.found)));
    }
    out.push(Item::Separator);
    out.push(if paused {
        Item::Action { id: "resume", label: "Resume".into() }
    } else {
        Item::Action { id: "pause", label: "Pause".into() }
    });
    out.push(Item::Action { id: "sync", label: "Sync now".into() });
    out.push(Item::Separator);
    out.push(Item::Action { id: "open", label: "Open Photos".into() });
    out.push(Item::Action { id: "web", label: "Open Soroi Photos on the web".into() });
    out.push(Item::Action { id: "quit", label: "Quit".into() });
    out
}

/// Runs a menu action. Shared with the macOS menu bar.
pub fn act(control: &crate::engine::Control, action: &str) {
    match action {
        "pause" | "resume" => {
            let paused = action == "pause";
            control.paused.store(paused, Ordering::Relaxed);
            crate::engine::set_paused(paused);
        }
        "sync" => control.sync_now.store(true, Ordering::Relaxed),
        "open" => crate::instance::open_window(),
        "web" => crate::signin::open_url(&crate::web_url()),
        "quit" => control.quit.store(true, Ordering::Relaxed),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_shows_progress_and_pause() {
        let s = Status {
            phase: Phase::Uploading,
            found: 10,
            on_server: 4,
            waiting: 6,
            current: Some("IMG_1.JPG".into()),
            current_size: 200,
            current_sent: 50,
            ..Status::default()
        };
        let items = items(&s, false, 0);
        assert_eq!(items[0], Item::Info("Uploading 1 of 6".into()));
        assert_eq!(items[1], Item::Info("IMG_1.JPG · 25%".into()));
        assert!(items.contains(&Item::Action { id: "pause", label: "Pause".into() }));
        assert_eq!(glyph(&s), Glyph::Busy);
        let paused = Status { phase: Phase::Paused, ..Status::default() };
        assert!(super::items(&paused, true, 0).contains(&Item::Action { id: "resume", label: "Resume".into() }));
        assert_eq!(glyph(&paused), Glyph::Idle);
    }
}
