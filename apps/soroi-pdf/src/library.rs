//! The PDFs kept on this computer: `~/.local/share/soroi-pdf/pdfs/<id>.pdf` and `index.json`.
//! Sync works on this library. Files opened from elsewhere stay where they are; `recent` remembers them.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::util::{new_id, now_ms, pdf_name};

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub pages: u32,
    pub size: u64,
    /// When the bytes or the name changed here, in milliseconds.
    pub updated: u64,
    /// The server's `updatedAt` this copy is based on. None until it was synced once.
    pub base: Option<String>,
    /// Changed here since the last sync.
    pub dirty: bool,
}

pub struct Library {
    pub dir: Option<PathBuf>,
    pub entries: Vec<Entry>,
    /// Ids deleted here that the server may still have.
    pub deleted: Vec<String>,
    pub recent: Vec<PathBuf>,
}

pub fn default_dir() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("soroi-pdf"))
}

fn entry_of(v: &Value) -> Option<Entry> {
    Some(Entry {
        id: v["id"].as_str()?.to_string(),
        name: v["name"].as_str().unwrap_or("Untitled.pdf").to_string(),
        pages: v["pages"].as_u64().unwrap_or(0) as u32,
        size: v["size"].as_u64().unwrap_or(0),
        updated: v["updated"].as_u64().unwrap_or(0),
        base: v["base"].as_str().map(str::to_string),
        dirty: v["dirty"].as_bool().unwrap_or(false),
    })
}

fn json_of(e: &Entry) -> Value {
    json!({ "id": e.id, "name": e.name, "pages": e.pages, "size": e.size, "updated": e.updated, "base": e.base, "dirty": e.dirty })
}

/// Writes through a temporary file, so a crash never leaves half a file.
fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(tmp, path)
}

impl Library {
    /// A library in `dir`, or one only in memory when `dir` is None (tests and screenshots).
    pub fn open(dir: Option<PathBuf>) -> Library {
        let read = |name: &str| dir.as_ref().and_then(|d| std::fs::read_to_string(d.join(name)).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok());
        let mut entries: Vec<Entry> = read("index.json").and_then(|v| v.as_array().map(|a| a.iter().filter_map(entry_of).collect())).unwrap_or_default();
        entries.sort_by_key(|e| std::cmp::Reverse(e.updated));
        let strings = |v: Option<Value>| -> Vec<String> { v.and_then(|v| v.as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect())).unwrap_or_default() };
        let deleted = strings(read("deleted.json"));
        let recent = strings(read("recent.json")).into_iter().map(PathBuf::from).collect();
        Library { dir, entries, deleted, recent }
    }

    pub fn path(&self, id: &str) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join("pdfs").join(format!("{id}.pdf")))
    }

    pub fn get(&self, id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.id == id)
    }

    pub fn read(&self, id: &str) -> Result<Vec<u8>, String> {
        let p = self.path(id).ok_or("No data folder.")?;
        std::fs::read(&p).map_err(|e| format!("Cannot read {}: {e}", p.display()))
    }

    pub fn save_index(&self) -> Result<(), String> {
        let Some(dir) = &self.dir else { return Ok(()) };
        let index = Value::Array(self.entries.iter().map(json_of).collect());
        let write = |name: &str, v: Value| write_atomic(&dir.join(name), v.to_string().as_bytes()).map_err(|e| format!("Cannot save the library: {e}"));
        write("index.json", index)?;
        write("deleted.json", json!(self.deleted))?;
        write("recent.json", json!(self.recent.iter().map(|p| p.display().to_string()).collect::<Vec<_>>()))
    }

    fn write_bytes(&self, id: &str, bytes: &[u8]) -> Result<(), String> {
        let Some(p) = self.path(id) else { return Ok(()) };
        write_atomic(&p, bytes).map_err(|e| format!("Cannot save {}: {e}", p.display()))
    }

    /// Adds a PDF. `synced` is the server's `updatedAt` for a PDF that came from the server.
    pub fn add(&mut self, id: Option<String>, name: &str, bytes: &[u8], pages: u32, synced: Option<String>) -> Result<String, String> {
        let id = id.unwrap_or_else(new_id);
        self.write_bytes(&id, bytes)?;
        self.entries.retain(|e| e.id != id);
        let dirty = synced.is_none();
        self.entries.insert(0, Entry { id: id.clone(), name: pdf_name(name), pages, size: bytes.len() as u64, updated: now_ms(), base: synced, dirty });
        self.save_index()?;
        Ok(id)
    }

    /// New bytes for a PDF. `synced` as in `add`.
    pub fn replace(&mut self, id: &str, bytes: &[u8], pages: u32, synced: Option<String>) -> Result<(), String> {
        self.write_bytes(id, bytes)?;
        if let Some(e) = self.get_mut(id) {
            e.size = bytes.len() as u64;
            e.pages = pages;
            e.updated = now_ms();
            match synced {
                Some(at) => {
                    e.base = Some(at);
                    e.dirty = false;
                }
                None => e.dirty = true,
            }
        }
        self.sort();
        self.save_index()
    }

    pub fn rename(&mut self, id: &str, name: &str) -> Result<(), String> {
        if let Some(e) = self.get_mut(id) {
            let name = pdf_name(name);
            if e.name != name {
                e.name = name;
                e.dirty = true;
                e.updated = now_ms();
            }
        }
        self.save_index()
    }

    /// Deletes a PDF here. A synced one is deleted on the server at the next sync.
    pub fn delete(&mut self, id: &str) -> Result<(), String> {
        if let Some(e) = self.get(id)
            && e.base.is_some()
            && !self.deleted.iter().any(|d| d == id)
        {
            self.deleted.push(id.to_string());
        }
        self.entries.retain(|e| e.id != id);
        if let Some(p) = self.path(id) {
            let _ = std::fs::remove_file(p);
        }
        self.save_index()
    }

    /// Forgets a PDF that the server deleted. Nothing goes back to the server.
    pub fn forget(&mut self, id: &str) {
        self.entries.retain(|e| e.id != id);
        if let Some(p) = self.path(id) {
            let _ = std::fs::remove_file(p);
        }
    }

    pub fn sort(&mut self) {
        self.entries.sort_by_key(|e| std::cmp::Reverse(e.updated));
    }

    /// Puts a file opened from elsewhere first in the recent list.
    pub fn remember(&mut self, path: &Path) {
        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.recent.retain(|p| p != &path);
        self.recent.insert(0, path);
        self.recent.truncate(12);
        let _ = self.save_index();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_pdfs_and_their_sync_state() {
        let dir = std::env::temp_dir().join(format!("soroi-pdf-test-{}", crate::util::random_u64()));
        let mut lib = Library::open(Some(dir.clone()));
        let id = lib.add(None, "Lease", b"%PDF-1.7 one", 2, None).unwrap();
        let synced = lib.add(Some("s1".into()), "Offer.pdf", b"%PDF-1.7 two", 1, Some("2026-12-10T10:00:00.000Z".into())).unwrap();
        assert!(lib.get(&id).unwrap().dirty);
        assert!(!lib.get(&synced).unwrap().dirty);
        lib.replace(&synced, b"%PDF-1.7 three", 3, None).unwrap();
        lib.delete(&id).unwrap();
        lib.delete(&synced).unwrap();
        lib.remember(Path::new("/tmp/elsewhere.pdf"));
        let back = Library::open(Some(dir.clone()));
        assert!(back.entries.is_empty());
        // Only the synced PDF has to be deleted on the server too.
        assert_eq!(back.deleted, vec!["s1".to_string()]);
        assert_eq!(back.recent.len(), 1);
        let _ = std::fs::remove_dir_all(dir);
    }
}
