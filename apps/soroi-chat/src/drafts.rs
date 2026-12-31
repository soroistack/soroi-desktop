//! What the person wrote and did not send yet. It stays in the config folder, readable only by the user,
//! so closing the app loses nothing.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::api::Outgoing;
use crate::client::Client;
use crate::compose::{Composer, Upload, UploadState};
use crate::files::write_private;
use crate::model::{self, Attachment};

/// Saves this often at most while the person writes.
const EVERY: Duration = Duration::from_secs(1);

pub struct Drafts {
    path: PathBuf,
    saved: String,
    looked: Option<Instant>,
}

pub fn path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("soroi-chat").join("drafts"))
}

fn file(a: &Attachment) -> Value {
    json!({ "id": a.id, "name": a.name, "type": a.kind, "size": a.size, "width": a.width, "height": a.height })
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

impl Client {
    /// Whose drafts they are. Another person who signs in never gets them.
    fn owner(&self) -> Value {
        match &self.account {
            Some(a) => json!([a.server, a.user, a.workspace]),
            None => json!([]),
        }
    }

    fn drafts_json(&self) -> String {
        let composers: serde_json::Map<String, Value> = self
            .composers
            .iter()
            .filter_map(|(key, c)| {
                let files = c.files.iter().filter_map(|f| match &f.state {
                    UploadState::Done(a) => Some(file(a)),
                    UploadState::Uploading => None,
                });
                let files: Vec<Value> = files.collect();
                let empty = c.text.is_empty() && c.editing.is_none() && files.is_empty();
                let draft = json!({ "text": c.text, "editing": c.editing, "kept": c.kept, "files": files });
                (!empty).then(|| (key.clone(), draft))
            })
            .collect();
        let unsent: Vec<Value> = self
            .pending
            .iter()
            .map(|p| {
                let files: Vec<Value> = p.files.iter().map(file).collect();
                json!({ "id": p.out.id, "room": p.out.room, "parent": p.out.parent, "body": p.out.body, "at": p.at, "files": files })
            })
            .collect();
        if composers.is_empty() && unsent.is_empty() {
            return String::new();
        }
        json!({ "owner": self.owner(), "composers": composers, "unsent": unsent }).to_string()
    }

    /// Takes back what was not sent when the app closed, and sends the messages. The server stores a
    /// message once by its id, so one that did arrive is not sent twice.
    pub fn restore(&mut self, path: PathBuf) {
        let saved = std::fs::read_to_string(&path).unwrap_or_default();
        let v: Value = serde_json::from_str(&saved).unwrap_or_default();
        self.drafts = Some(Drafts { path, saved, looked: None });
        if v["owner"] != self.owner() {
            return;
        }
        for (key, d) in v["composers"].as_object().into_iter().flatten() {
            let files = model::list(&d["files"], Attachment::of);
            let files = files.into_iter().map(|a| Upload {
                ticket: self.ticket(),
                name: a.name.clone(),
                size: a.size,
                state: UploadState::Done(a),
            });
            let composer = Composer {
                files: files.collect(),
                text: text(d, "text"),
                editing: d["editing"].as_str().map(str::to_string),
                kept: text(d, "kept"),
                ..Default::default()
            };
            self.composers.insert(key.clone(), composer);
        }
        for m in v["unsent"].as_array().into_iter().flatten() {
            let files = model::list(&m["files"], Attachment::of);
            let out = Outgoing {
                id: text(m, "id"),
                room: text(m, "room"),
                parent: m["parent"].as_str().map(str::to_string),
                body: text(m, "body"),
                files: files.iter().map(|f| f.id.clone()).collect(),
            };
            self.post(out, m["at"].as_i64().unwrap_or_default(), files);
        }
    }

    /// Saves the drafts when they changed. Gives the time to call it again when it was too early.
    pub fn save_drafts(&mut self, now: bool) -> Option<Duration> {
        let looked = self.drafts.as_ref()?.looked;
        if let Some(wait) = looked.and_then(|at| EVERY.checked_sub(at.elapsed())).filter(|_| !now) {
            return Some(wait);
        }
        let new = self.drafts_json();
        let d = self.drafts.as_mut()?;
        d.looked = Some(Instant::now());
        if new != d.saved {
            let part = d.path.with_extension("part");
            let done = if new.is_empty() {
                std::fs::remove_file(&d.path)
            } else {
                write_private(&part, new.as_bytes()).and_then(|()| std::fs::rename(&part, &d.path))
            };
            if let Err(e) = done {
                eprintln!("soroi-chat: cannot save the drafts: {e}");
                soroi_desktop_report::capture(&e);
            }
            d.saved = new;
        }
        None
    }

    /// Removes the drafts from this computer.
    pub fn forget_drafts(&mut self) {
        if let Some(d) = self.drafts.take() {
            let _ = std::fs::remove_file(d.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::Ordering::SeqCst;

    use super::*;
    use crate::account::Account;
    use crate::client::tests::{over, until, write};
    use crate::demo::Broken;

    #[test]
    fn closing_the_app_loses_nothing() {
        let dir = std::env::temp_dir().join(format!("soroi-chat-test-{}", model::new_id()));
        let path = dir.join("drafts");
        let broken = Arc::new(Broken::default());
        let (mut c, _out) = over(&broken);
        c.restore(path.clone());
        broken.offline.store(true, SeqCst);
        write(&mut c, "demo-general", "On my way");
        let id = c.pending[0].out.id.clone();
        c.composers.entry("demo-design".into()).or_default().text = "Half a thou".into();
        let edited = c.composers.entry("demo-liis".into()).or_default();
        edited.text = "Unsent".into();
        edited.start_editing("m1".into(), "Old text".into());
        edited.text = "New text".into();
        assert_eq!(c.save_drafts(false), None);
        c.composers.get_mut("demo-design").unwrap().text = "Half a thought".into();
        assert!(c.save_drafts(false).is_some(), "it does not write on every key");
        c.save_drafts(true);
        drop(c);

        let broken = Arc::new(Broken::default());
        let (mut other, _out) = over(&broken);
        other.account = Some(Account {
            user: "somebody else".into(),
            ..Default::default()
        });
        other.restore(path.clone());
        assert!(other.pending.is_empty() && !other.composers.contains_key("demo-design"));

        let (mut c, _out) = over(&broken);
        c.restore(path.clone());
        assert_eq!(c.composers["demo-design"].text, "Half a thought");
        until(&mut c, "the message goes out with its id", |c| {
            c.pending.is_empty() && c.message(&id).is_some_and(|m| m.body == "On my way")
        });
        let edited = c.composers.get_mut("demo-liis").unwrap();
        assert_eq!((edited.editing.as_deref(), edited.text.as_str()), (Some("m1"), "New text"));
        edited.stop_editing();
        assert_eq!(edited.text, "Unsent");

        c.forget_drafts();
        assert!(!path.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
