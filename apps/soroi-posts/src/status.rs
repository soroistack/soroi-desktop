//! What the tray process works on, in files of the runtime folder. The window shows it and can stop it.

use std::path::PathBuf;

use serde_json::{Value, json};

/// A page with the text filled in. It waits for the person's Enter.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ready {
    pub item: String,
    /// The brand's own Rove, and the account the text has to go out from.
    pub space: String,
    pub network: String,
    pub handle: String,
    pub tab: i64,
    /// The page's address when the text was filled in.
    pub url: String,
    /// The element that sends it.
    pub button: String,
}

impl Ready {
    fn to_json(&self) -> Value {
        json!({
            "item": self.item, "space": self.space, "network": self.network, "handle": self.handle,
            "tab": self.tab, "url": self.url, "button": self.button,
        })
    }

    fn parse(v: &Value) -> Option<Ready> {
        let s = |k: &str| v[k].as_str().map(str::to_string);
        Some(Ready {
            item: s("item")?,
            space: s("space")?,
            network: s("network")?,
            handle: s("handle")?,
            tab: v["tab"].as_i64()?,
            url: s("url")?,
            button: s("button")?,
        })
    }

    /// Claude's tools hand it to the tray process.
    pub fn hand_over(&self) -> Result<(), String> {
        let path = dir().ok_or("No runtime folder.")?.join(READY);
        std::fs::write(path, self.to_json().to_string()).map_err(|e| e.to_string())
    }

    pub fn take() -> Option<Ready> {
        let path = dir()?.join(READY);
        let text = std::fs::read_to_string(&path).ok()?;
        let _ = std::fs::remove_file(path);
        Ready::parse(&serde_json::from_str(&text).ok()?)
    }
}

const READY: &str = "soroi-posts-ready.json";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// Why it cannot work now, or empty.
    pub problem: String,
    /// The run it looks for threads in, and the Claude of that run.
    pub run: Option<String>,
    pub look: Option<i32>,
    /// The item it fills in, the Claude that does it and the tab in Rove.
    pub item: Option<String>,
    pub fill: Option<i32>,
    pub tab: Option<i64>,
    pub ready: Option<Ready>,
}

pub fn dir() -> Option<PathBuf> {
    dirs::runtime_dir().or_else(dirs::cache_dir)
}

fn path() -> Option<PathBuf> {
    Some(dir()?.join("soroi-posts-status.json"))
}

impl Status {
    pub fn load() -> Status {
        let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        let v: Value = serde_json::from_str(&text).unwrap_or_default();
        let some = |k: &str| v[k].as_str().map(str::to_string);
        let pid = |k: &str| v[k].as_i64().map(|p| p as i32);
        Status {
            problem: some("problem").unwrap_or_default(),
            run: some("run"),
            look: pid("look"),
            item: some("item"),
            fill: pid("fill"),
            tab: v["tab"].as_i64(),
            ready: Ready::parse(&v["ready"]),
        }
    }

    pub fn save(&self) {
        let v = json!({
            "problem": self.problem, "run": self.run, "look": self.look, "item": self.item, "fill": self.fill,
            "tab": self.tab, "ready": self.ready.as_ref().map(Ready::to_json),
        });
        if let Some(p) = path()
            && let Err(e) = std::fs::write(&p, v.to_string())
        {
            eprintln!("soroi-posts: cannot write {}: {e}", p.display());
        }
    }

    /// Ends the search. The tray process then reports the run as stopped.
    pub fn stop_look(&self) {
        stop(self.look);
    }
}

/// Ends a Claude and its tools.
pub fn stop(claude: Option<i32>) {
    if let Some(pid) = claude.filter(|p| *p > 1) {
        // SAFETY: plain kill(2) on the group that the tray process started for Claude.
        unsafe { libc::kill(-pid, libc::SIGTERM) };
    }
}

fn asked_path() -> Option<PathBuf> {
    Some(dir()?.join("soroi-posts-asked"))
}

/// The person pressed Enter on this item on this computer. Another computer of theirs must not open it too,
/// and a restart must not open pages by itself.
pub fn ask(item: &str) {
    use std::io::Write;
    let file = asked_path().and_then(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).ok());
    if let Some(mut file) = file {
        let _ = writeln!(file, "{item}");
    }
}

pub fn asked() -> Vec<String> {
    let text = asked_path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    text.lines().map(str::to_string).collect()
}

fn wake_path() -> Option<PathBuf> {
    Some(dir()?.join("soroi-posts-wake"))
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
    let file = std::fs::File::create(dir()?.join("soroi-posts-tray.lock")).ok()?;
    file.try_lock().ok()?;
    Some(Lock(file))
}
