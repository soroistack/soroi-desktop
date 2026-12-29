//! The AI apps that the person connected. Each has its own key, so one can be cut off and the others stay.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde_json::{Value, json};

use crate::settings;

const NAME_SIZE: usize = 40;

#[derive(Clone)]
pub struct App {
    pub key: String,
    pub name: String,
    /// False until the app used its key for the first time.
    pub connected: bool,
}

struct Apps {
    path: PathBuf,
    all: Vec<App>,
}

static APPS: Mutex<Apps> = Mutex::new(Apps { path: PathBuf::new(), all: Vec::new() });

/// Each Rove that runs uses the same file, so an app that is cut off in one of them is cut off in all of them.
fn apps() -> MutexGuard<'static, Apps> {
    let mut apps = APPS.lock().unwrap_or_else(|e| e.into_inner());
    apps.all = read(&apps.path);
    apps
}

impl Apps {
    fn save(&self) {
        let all: Vec<Value> =
            self.all.iter().map(|a| json!({ "key": a.key, "name": a.name, "connected": a.connected })).collect();
        // Another Rove can read it at the same moment, so it is never half written.
        let draft = self.path.with_extension(std::process::id().to_string());
        let saved = settings::save_secret(&draft, &json!(all).to_string());
        if let Err(e) = saved.and_then(|()| std::fs::rename(&draft, &self.path)) {
            eprintln!("rove: cannot save {}: {e}", self.path.display());
        }
    }
}

pub fn load(path: &Path) {
    apps().path = path.to_path_buf();
}

fn read(path: &Path) -> Vec<App> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let all: Vec<Value> = serde_json::from_str(&text).unwrap_or_default();
    let app = |app: &Value| {
        let key = app["key"].as_str().filter(|key| !key.is_empty())?.to_string();
        Some(App { key, name: clean(app["name"].as_str()?), connected: app["connected"] == true })
    };
    all.iter().filter_map(app).collect()
}

pub fn list() -> Vec<App> {
    apps().all.clone()
}

/// The app is in the list at once, and it is connected when it uses the key.
pub fn add(name: &str, key: String) {
    let mut apps = apps();
    apps.all.push(App { key, name: name.into(), connected: false });
    apps.save();
}

pub fn remove(key: &str) {
    let mut apps = apps();
    apps.all.retain(|app| app.key != key);
    apps.save();
}

pub fn knows(key: &str) -> bool {
    apps().all.iter().any(|app| app.key == key)
}

/// An app used this key and gave its name. False: the person did not connect it, or cut it off.
pub fn met(key: &str, name: &str) -> bool {
    let mut apps = apps();
    let Some(app) = apps.all.iter_mut().find(|app| app.key == key) else { return false };
    let name = clean(name);
    if !app.connected || app.name != name {
        (app.name, app.connected) = (name, true);
        apps.save();
    }
    true
}

fn clean(name: &str) -> String {
    let name: String = name.trim().chars().filter(|c| !c.is_control()).take(NAME_SIZE).collect();
    if name.is_empty() { "AI app".into() } else { name }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_connected_apps_get_in() {
        let path = std::env::temp_dir().join(format!("rove-test-{}", std::process::id()));
        load(&path);
        assert!(!met("", "Codex") && !met("one", "Codex"));
        add("Claude Code", "one".into());
        add("Other app", "two".into());
        assert!(met("two", "Codex"));
        load(&path);
        let shown: Vec<_> = list().into_iter().map(|app| (app.name, app.connected)).collect();
        assert_eq!(shown, [("Claude Code".into(), false), ("Codex".into(), true)]);
        remove("two");
        load(&path);
        assert!(!met("two", "Codex") && met("one", "Claude Code"));
        let _ = std::fs::remove_file(path);
    }
}
