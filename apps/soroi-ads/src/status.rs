//! What the tray process works on, in a file of the runtime folder. The window shows it and can stop it.

use std::path::PathBuf;

use serde_json::{Value, json};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// Why it cannot work now, or empty.
    pub problem: String,
    /// The run it looks for threads in.
    pub run: Option<String>,
    /// The item it posts.
    pub item: Option<String>,
    /// Claude's process, which leads its own group.
    pub claude: Option<i32>,
}

pub fn dir() -> Option<PathBuf> {
    dirs::runtime_dir().or_else(dirs::cache_dir)
}

fn path() -> Option<PathBuf> {
    Some(dir()?.join("soroi-ads-status.json"))
}

impl Status {
    pub fn load() -> Status {
        let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        let v: Value = serde_json::from_str(&text).unwrap_or_default();
        let some = |k: &str| v[k].as_str().map(str::to_string);
        Status {
            problem: some("problem").unwrap_or_default(),
            run: some("run"),
            item: some("item"),
            claude: v["claude"].as_i64().map(|p| p as i32),
        }
    }

    pub fn save(&self) {
        let v = json!({ "problem": self.problem, "run": self.run, "item": self.item, "claude": self.claude });
        if let Some(p) = path()
            && let Err(e) = std::fs::write(&p, v.to_string())
        {
            eprintln!("soroi-ads: cannot write {}: {e}", p.display());
        }
    }

    pub fn busy(&self) -> bool {
        self.claude.is_some()
    }

    /// Ends Claude and its tools. The tray process then reports the run as stopped.
    pub fn stop(&self) {
        if let Some(pid) = self.claude.filter(|p| *p > 1) {
            // SAFETY: plain kill(2) on the group that the tray process started for Claude.
            unsafe { libc::kill(-pid, libc::SIGTERM) };
        }
    }
}

fn wake_path() -> Option<PathBuf> {
    Some(dir()?.join("soroi-ads-wake"))
}

/// Tells the tray process to ask for work now, from any process of the app.
pub fn wake() {
    if let Some(p) = wake_path() {
        let _ = std::fs::write(p, "");
    }
}

pub fn woken() -> bool {
    wake_path().is_some_and(|p| std::fs::remove_file(p).is_ok())
}

/// Held by the one process that works. Dropping it lets another one start.
pub struct Lock(#[allow(dead_code)] std::fs::File);

pub fn lock() -> Option<Lock> {
    let file = std::fs::File::create(dir()?.join("soroi-ads-tray.lock")).ok()?;
    file.try_lock().ok()?;
    Some(Lock(file))
}
