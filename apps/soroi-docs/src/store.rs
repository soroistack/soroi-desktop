//! Documents on this computer: one JSON file each in ~/.local/share/soroi-docs/documents, with the
//! body in the web editor's format. `deleted` lists synced documents deleted here, so the next sync
//! deletes them on the server too.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::doc::json::{doc_json, doc_of};
use crate::layout::PageSize;
use crate::model::{Document, SyncState};

pub fn default_dir() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("soroi-docs"))
}

pub fn encode(d: &Document) -> Value {
    json!({
        "id": d.id,
        "title": d.title,
        "body": doc_json(&d.doc),
        "pageSize": d.page_size.key(),
        "updated": d.updated,
        "base": d.sync.base,
        "dirty": d.sync.dirty,
        "shareId": d.share_id,
    })
}

pub fn decode(v: &Value) -> Option<Document> {
    let id = v["id"].as_str().filter(|s| !s.is_empty())?.to_string();
    if v["body"]["type"] != "doc" {
        return None;
    }
    Some(Document {
        id,
        title: v["title"].as_str().unwrap_or("").to_string(),
        doc: doc_of(&v["body"]),
        page_size: v["pageSize"].as_str().and_then(PageSize::from_key).unwrap_or_default(),
        updated: v["updated"].as_u64().unwrap_or(0),
        rev: 0,
        sync: SyncState { base: v["base"].as_str().map(str::to_string), dirty: v["dirty"].as_bool().unwrap_or(true) },
        share_id: v["shareId"].as_str().map(str::to_string),
    })
}

/// Where documents live. Demo mode has no folder and keeps everything in memory.
pub struct Store {
    dir: Option<PathBuf>,
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

impl Store {
    pub fn new(dir: Option<PathBuf>) -> Store {
        Store { dir }
    }

    fn docs(&self) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join("documents"))
    }

    /// Every document, the last changed first. Files that do not read are skipped and kept.
    pub fn load_all(&self) -> Vec<Document> {
        let Some(dir) = self.docs() else { return Vec::new() };
        let Ok(entries) = std::fs::read_dir(&dir) else { return Vec::new() };
        let mut out: Vec<Document> = entries
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| {
                let text = std::fs::read_to_string(e.path()).ok()?;
                let d = decode(&serde_json::from_str(&text).ok()?);
                if d.is_none() {
                    eprintln!("soroi-docs: cannot read {}", e.path().display());
                }
                d
            })
            .collect();
        out.sort_by_key(|d| std::cmp::Reverse(d.updated));
        out
    }

    pub fn save(&self, d: &Document) -> Result<(), String> {
        let Some(dir) = self.docs() else { return Ok(()) };
        let path = dir.join(format!("{}.json", d.id));
        write_atomic(&path, encode(d).to_string().as_bytes()).map_err(|e| {
            soroi_desktop_report::capture(&e);
            format!("Cannot save {}: {e}", path.display())
        })
    }

    /// Removes the file. A synced document is remembered, so sync deletes it on the server.
    pub fn remove(&self, d: &Document) {
        let Some(dir) = self.docs() else { return };
        let _ = std::fs::remove_file(dir.join(format!("{}.json", d.id)));
        if d.sync.base.is_some() {
            let mut ids = self.deleted();
            ids.push(d.id.clone());
            self.set_deleted(&ids);
        }
    }

    pub fn deleted(&self) -> Vec<String> {
        let Some(dir) = &self.dir else { return Vec::new() };
        std::fs::read_to_string(dir.join("deleted"))
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect()
    }

    pub fn set_deleted(&self, ids: &[String]) {
        let Some(dir) = &self.dir else { return };
        let mut text = ids.join("\n");
        text.push('\n');
        if let Err(e) = write_atomic(&dir.join("deleted"), text.as_bytes()) {
            eprintln!("soroi-docs: cannot save the deleted list: {e}");
            soroi_desktop_report::capture(&e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::edit::Pos;
    use crate::doc::Style;

    #[test]
    fn saves_loads_and_remembers_synced_deletes() {
        let dir = std::env::temp_dir().join(format!("soroi-docs-test-{}", crate::model::random_u64()));
        let store = Store::new(Some(dir.clone()));
        let mut d = Document::new("Offer");
        d.doc.insert_text(Pos::new(0, 0), "Hello\nworld", &Style { bold: true, ..Style::default() });
        d.page_size = PageSize::Letter;
        d.sync.base = Some("2026-12-06T10:00:00.000Z".into());
        d.share_id = Some("abcdefghijkl".into());
        store.save(&d).unwrap();
        let loaded = store.load_all();
        assert_eq!(loaded, vec![d.clone()]);
        store.remove(&d);
        assert!(store.load_all().is_empty());
        assert_eq!(store.deleted(), vec![d.id.clone()]);
        let _ = std::fs::remove_dir_all(dir);
    }
}
