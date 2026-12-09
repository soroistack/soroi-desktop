//! What the sync engine is doing. The engine in the tray writes it to
//! ~/.local/state/soroi-photos/status.json; the window and `--status` read it.

use std::path::PathBuf;

use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Phase {
    #[default]
    NotConnected,
    NoFolders,
    Paused,
    Scanning,
    Uploading,
    UpToDate,
    Offline,
    SignedOut,
}

impl Phase {
    fn key(self) -> &'static str {
        match self {
            Phase::NotConnected => "not-connected",
            Phase::NoFolders => "no-folders",
            Phase::Paused => "paused",
            Phase::Scanning => "scanning",
            Phase::Uploading => "uploading",
            Phase::UpToDate => "up-to-date",
            Phase::Offline => "offline",
            Phase::SignedOut => "signed-out",
        }
    }

    fn from_key(s: &str) -> Phase {
        [
            Phase::NoFolders,
            Phase::Paused,
            Phase::Scanning,
            Phase::Uploading,
            Phase::UpToDate,
            Phase::Offline,
            Phase::SignedOut,
        ]
        .into_iter()
        .find(|p| p.key() == s)
        .unwrap_or(Phase::NotConnected)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub phase: Phase,
    /// Photos and videos in the folders.
    pub found: usize,
    /// Of those, the ones the library has.
    pub on_server: usize,
    /// Left to read or upload in this pass.
    pub waiting: usize,
    /// Sent in this pass.
    pub uploaded: usize,
    /// The file being read or sent, with its size and the bytes sent so far.
    pub current: Option<String>,
    pub current_size: u64,
    pub current_sent: u64,
    /// Milliseconds since 1970 when the last pass ended with every file on the server.
    pub last_synced: Option<i64>,
    pub problem: Option<String>,
    /// Files the server refused, with the reason. The newest 20.
    pub refused: Vec<(String, String)>,
    /// The newest files sent, newest first. At most 5.
    pub recent: Vec<String>,
    /// The tray process that writes this file, to tell whether background sync runs.
    pub pid: u32,
}

pub fn path() -> Option<PathBuf> {
    Some(dirs::state_dir().or_else(dirs::data_dir)?.join("soroi-photos").join("status.json"))
}

impl Status {
    pub fn to_json(&self) -> String {
        json!({
            "phase": self.phase.key(),
            "found": self.found,
            "onServer": self.on_server,
            "waiting": self.waiting,
            "uploaded": self.uploaded,
            "current": self.current,
            "currentSize": self.current_size,
            "currentSent": self.current_sent,
            "lastSynced": self.last_synced,
            "problem": self.problem,
            "refused": self.refused.iter().map(|(f, w)| json!([f, w])).collect::<Vec<_>>(),
            "recent": self.recent,
            "pid": self.pid,
        })
        .to_string()
    }

    pub fn from_json(text: &str) -> Option<Status> {
        let v: Value = serde_json::from_str(text).ok()?;
        let n = |k: &str| v[k].as_u64().unwrap_or(0);
        let s = |k: &str| v[k].as_str().map(str::to_string);
        Some(Status {
            phase: Phase::from_key(v["phase"].as_str().unwrap_or_default()),
            found: n("found") as usize,
            on_server: n("onServer") as usize,
            waiting: n("waiting") as usize,
            uploaded: n("uploaded") as usize,
            current: s("current"),
            current_size: n("currentSize"),
            current_sent: n("currentSent"),
            last_synced: v["lastSynced"].as_i64(),
            problem: s("problem"),
            refused: v["refused"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|r| Some((r.get(0)?.as_str()?.to_string(), r.get(1)?.as_str()?.to_string())))
                .collect(),
            recent: v["recent"].as_array().into_iter().flatten().filter_map(|r| r.as_str().map(str::to_string)).collect(),
            pid: n("pid") as u32,
        })
    }

    pub fn load() -> Option<Status> {
        Status::from_json(&std::fs::read_to_string(path()?).ok()?)
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        let write = || -> std::io::Result<()> {
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            let tmp = p.with_extension("tmp");
            std::fs::write(&tmp, self.to_json())?;
            std::fs::rename(&tmp, &p)
        };
        if let Err(e) = write() {
            eprintln!("soroi-photos: cannot write {}: {e}", p.display());
        }
    }

    /// True while the tray process that wrote this status still runs.
    pub fn engine_runs(&self) -> bool {
        // SAFETY: signal 0 only checks that the process exists. It sends nothing.
        self.pid > 0 && unsafe { libc::kill(self.pid as i32, 0) } == 0
    }

    /// One line for the tray, the menu bar and `--status`.
    pub fn headline(&self) -> String {
        match self.phase {
            Phase::NotConnected => "Not connected to Soroi".into(),
            Phase::NoFolders => "No folders to back up".into(),
            Phase::Paused => "Paused".into(),
            Phase::Scanning => match &self.current {
                Some(f) => format!("Reading {f}"),
                None => "Looking for new photos".into(),
            },
            Phase::Uploading => format!("Uploading {} of {}", self.uploaded + 1, self.uploaded + self.waiting.max(1)),
            Phase::UpToDate => "Up to date".into(),
            Phase::Offline => "Offline, tries again soon".into(),
            Phase::SignedOut => "Connect again in Settings".into(),
        }
    }
}

/// "just now", "5 min ago", "today 14:02", "3 Dec 14:02".
pub fn ago(ms: i64, now_ms: i64) -> String {
    use chrono::{Local, TimeZone};
    let mins = (now_ms - ms).max(0) / 60_000;
    if mins < 1 {
        return "just now".into();
    }
    if mins < 60 {
        return format!("{mins} min ago");
    }
    let Some(at) = Local.timestamp_millis_opt(ms).single() else { return String::new() };
    let now = Local.timestamp_millis_opt(now_ms).single().unwrap_or(at);
    if at.date_naive() == now.date_naive() {
        format!("today {}", at.format("%H:%M"))
    } else {
        at.format("%-d %b %H:%M").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_round_trip() {
        let s = Status {
            phase: Phase::Uploading,
            found: 1200,
            on_server: 1100,
            waiting: 99,
            uploaded: 1,
            current: Some("IMG_2041.HEIC".into()),
            current_size: 3_000_000,
            current_sent: 1_000_000,
            last_synced: Some(1_765_000_000_000),
            problem: None,
            refused: vec![("/p/huge.mov".into(), "bigger than 8 GB".into())],
            recent: vec!["/p/IMG_2040.HEIC".into()],
            pid: 42,
        };
        assert_eq!(Status::from_json(&s.to_json()), Some(s.clone()));
        assert_eq!(s.headline(), "Uploading 2 of 100");
    }

    #[test]
    fn says_how_long_ago() {
        let now = 1_765_000_000_000;
        assert_eq!(ago(now - 10_000, now), "just now");
        assert_eq!(ago(now - 5 * 60_000, now), "5 min ago");
    }
}
