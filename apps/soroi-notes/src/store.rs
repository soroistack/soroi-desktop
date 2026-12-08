//! Pages on this computer: one JSON file per page in `~/.local/share/soroi-notes/pages`.
//! The app always reads and writes here. `sync` copies pages to and from a Soroi workspace
//! only when an account is connected.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::account::random_u64;
use crate::api::{ApiError, Hit, Page, Result, Summary};
use crate::doc::{self, Links};
use crate::format;
use crate::plan::Plan;

#[derive(Clone, Debug)]
pub struct LocalPage {
    pub id: String,
    pub title: String,
    pub doc: Value,
    pub updated_at: String,
    pub share_id: Option<String>,
    /// Date, reminder and task state. Sync keeps it, because the server does not store it.
    pub plan: Plan,
    /// The id of the page on the server. The server picks its own ids, so they differ for pages made here.
    pub remote_id: Option<String>,
    /// The server's `updatedAt` at the last sync. Another value on the server means it changed there.
    pub remote_at: Option<String>,
    /// Changed here since the last sync.
    pub dirty: bool,
    /// Counts edits in this session. Sync clears `dirty` only if no edit came in during the upload.
    pub version: u64,
}

pub struct Store {
    /// None keeps everything in memory, for tests.
    dir: Option<PathBuf>,
    pub pages: Vec<LocalPage>,
    /// Server ids of synced pages deleted here. Sync deletes them on the server.
    pub deleted: Vec<String>,
    /// Local image source to its server address, so each image uploads once.
    pub uploads: Vec<(String, String)>,
    /// The account the server ids belong to. Another account starts the sync state again.
    pub owner: String,
}

pub fn new_id() -> String {
    let (a, b) = (random_u64(), random_u64());
    format!(
        "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
        a >> 32,
        (a >> 16) & 0xffff,
        a & 0xfff,
        0x8000 | (b >> 48) & 0x3fff,
        b & 0xffff_ffff_ffff
    )
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(tmp, path)
}

/// Only letters, digits, `-` and `.` survive, so a name from a doc never leaves its folder.
fn safe_name(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.'))
        .collect::<String>()
        .trim_start_matches('.')
        .to_string()
}

fn page_json(p: &LocalPage) -> Value {
    let plan = p.plan.to_json();
    json!({
        "id": p.id,
        "title": p.title,
        "doc": p.doc,
        "updatedAt": p.updated_at,
        "shareId": p.share_id,
        "when": plan["when"],
        "done": plan["done"],
        "remoteId": p.remote_id,
        "remoteAt": p.remote_at,
        "dirty": p.dirty,
    })
}

fn page_from(v: &Value) -> Option<LocalPage> {
    let s = |k: &str| v[k].as_str().map(str::to_string);
    Some(LocalPage {
        id: s("id")?,
        title: s("title").unwrap_or_default(),
        doc: if v["doc"]["type"] == "doc" {
            v["doc"].clone()
        } else {
            doc::from_markdown("", &Links::default())
        },
        updated_at: s("updatedAt").unwrap_or_else(|| format::iso(format::now())),
        share_id: s("shareId"),
        plan: Plan::from_json(v),
        remote_id: s("remoteId"),
        remote_at: s("remoteAt"),
        dirty: v["dirty"].as_bool().unwrap_or(true),
        version: 0,
    })
}

impl Store {
    pub fn memory() -> Store {
        Store {
            dir: None,
            pages: Vec::new(),
            deleted: Vec::new(),
            uploads: Vec::new(),
            owner: String::new(),
        }
    }

    pub fn default_dir() -> Option<PathBuf> {
        Some(dirs::data_dir()?.join("soroi-notes"))
    }

    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// Reads every page file. A file that does not parse is skipped and left on disk.
    pub fn open(dir: PathBuf) -> std::result::Result<Store, String> {
        let pages_dir = dir.join("pages");
        std::fs::create_dir_all(&pages_dir).map_err(|e| format!("Cannot open {}: {e}", pages_dir.display()))?;
        let mut pages = Vec::new();
        for entry in std::fs::read_dir(&pages_dir).map_err(|e| e.to_string())?.flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let parsed = std::fs::read_to_string(&path)
                .ok()
                .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                .and_then(|v| page_from(&v));
            match parsed {
                Some(p) => pages.push(p),
                None => eprintln!("soroi-notes: skipped {}, it does not parse", path.display()),
            }
        }
        let state: Value = std::fs::read_to_string(dir.join("sync.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(Value::Null);
        let strings = |v: &Value| -> Vec<String> {
            v.as_array()
                .map_or(Vec::new(), |a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect())
        };
        let uploads = state["uploads"].as_object().map_or(Vec::new(), |m| {
            m.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()
        });
        Ok(Store {
            dir: Some(dir),
            pages,
            deleted: strings(&state["deleted"]),
            uploads,
            owner: state["owner"].as_str().unwrap_or("").to_string(),
        })
    }

    pub fn write(&self, id: &str) {
        let (Some(dir), Some(p)) = (&self.dir, self.pages.iter().find(|p| p.id == id)) else {
            return;
        };
        let path = dir.join("pages").join(format!("{}.json", safe_name(id)));
        if let Err(e) = write_atomic(&path, page_json(p).to_string().as_bytes()) {
            eprintln!("soroi-notes: cannot save {}: {e}", path.display());
            soroi_desktop_report::capture(&e);
        }
    }

    fn unlink(&self, id: &str) {
        if let Some(dir) = &self.dir {
            let _ = std::fs::remove_file(dir.join("pages").join(format!("{}.json", safe_name(id))));
        }
    }

    pub fn write_state(&self) {
        let Some(dir) = &self.dir else { return };
        let uploads: serde_json::Map<String, Value> = self.uploads.iter().map(|(k, v)| (k.clone(), Value::from(v.as_str()))).collect();
        let state = json!({ "owner": self.owner, "deleted": self.deleted, "uploads": uploads });
        if let Err(e) = write_atomic(&dir.join("sync.json"), state.to_string().as_bytes()) {
            eprintln!("soroi-notes: cannot save the sync state: {e}");
            soroi_desktop_report::capture(&e);
        }
    }

    fn summary(p: &LocalPage) -> Summary {
        let text = doc::to_markdown(&p.doc, &Links::default());
        Summary {
            id: p.id.clone(),
            title: p.title.clone(),
            excerpt: text.chars().take(160).collect(),
            shared: p.share_id.is_some(),
            updated_at: p.updated_at.clone(),
            plan: p.plan,
        }
    }

    pub fn find(&self, id: &str) -> Option<&LocalPage> {
        self.pages.iter().find(|p| p.id == id)
    }

    pub fn find_mut(&mut self, id: &str) -> Option<&mut LocalPage> {
        self.pages.iter_mut().find(|p| p.id == id)
    }

    pub fn list(&self) -> Vec<Summary> {
        let mut out: Vec<&LocalPage> = self.pages.iter().collect();
        out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        out.into_iter().map(Store::summary).collect()
    }

    pub fn get(&self, id: &str) -> Result<Page> {
        let p = self.find(id).ok_or(ApiError::Server("Page not found.".into()))?;
        let mut backlinks: Vec<&LocalPage> = self
            .pages
            .iter()
            .filter(|o| o.id != id && doc::link_ids(&o.doc).iter().any(|l| l == id))
            .collect();
        backlinks.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        Ok(Page {
            id: p.id.clone(),
            title: p.title.clone(),
            doc: p.doc.clone(),
            share_id: p.share_id.clone(),
            updated_at: p.updated_at.clone(),
            plan: p.plan,
            backlinks: backlinks.into_iter().map(Store::summary).collect(),
        })
    }

    pub fn create(&mut self, title: &str) -> Summary {
        self.insert(title, doc::from_markdown("", &Links::default()))
    }

    pub fn insert(&mut self, title: &str, d: Value) -> Summary {
        let p = LocalPage {
            id: new_id(),
            title: title.trim().chars().take(200).collect(),
            doc: d,
            updated_at: format::iso(format::now()),
            share_id: None,
            plan: Plan::default(),
            remote_id: None,
            remote_at: None,
            dirty: true,
            version: 1,
        };
        let s = Store::summary(&p);
        let id = p.id.clone();
        self.pages.push(p);
        self.write(&id);
        s
    }

    /// Saves an edit. An edit that changes nothing keeps the page clean, so it does not sync.
    pub fn update(&mut self, id: &str, title: Option<&str>, d: Option<&Value>) -> Result<Summary> {
        let p = self.find_mut(id).ok_or(ApiError::Server("Page not found.".into()))?;
        let mut changed = false;
        if let Some(t) = title
            && p.title != t
        {
            p.title = t.to_string();
            changed = true;
        }
        if let Some(d) = d
            && doc::normalize(&p.doc) != doc::normalize(d)
        {
            p.doc = d.clone();
            changed = true;
        }
        if changed {
            p.updated_at = format::iso(format::now());
            p.dirty = true;
            p.version += 1;
        }
        let s = Store::summary(p);
        if changed {
            self.write(id);
        }
        Ok(s)
    }

    /// Sets the date, reminder and task state. The page keeps its place in the list and does not sync.
    pub fn set_plan(&mut self, id: &str, plan: Plan) -> Result<Summary> {
        let p = self.find_mut(id).ok_or(ApiError::Server("Page not found.".into()))?;
        let changed = p.plan != plan;
        p.plan = plan;
        let s = Store::summary(p);
        if changed {
            self.write(id);
        }
        Ok(s)
    }

    pub fn remove(&mut self, id: &str) {
        let Some(at) = self.pages.iter().position(|p| p.id == id) else {
            return;
        };
        let p = self.pages.remove(at);
        self.unlink(id);
        if let Some(rid) = p.remote_id {
            self.deleted.push(rid);
            self.write_state();
        }
    }

    /// Deletes a page here only, because it is gone from the server.
    pub fn drop_page(&mut self, id: &str) {
        self.pages.retain(|p| p.id != id);
        self.unlink(id);
    }

    pub fn search(&self, query: &str) -> Vec<Hit> {
        let q = query.to_lowercase();
        let mut hits = Vec::new();
        for s in self.list() {
            let Some(p) = self.find(&s.id) else { continue };
            let text = doc::to_markdown(&p.doc, &Links::default()).replace('\n', " ");
            let lower = text.to_lowercase();
            let in_title = s.title.to_lowercase().contains(&q);
            let at = lower.find(&q);
            if !in_title && at.is_none() {
                continue;
            }
            let snippet = at.map(|byte| {
                let start = lower[..byte].chars().count().saturating_sub(24);
                text.chars().skip(start).take(70).collect()
            });
            hits.push(Hit {
                id: s.id,
                title: s.title,
                snippet,
            });
        }
        hits
    }

    pub fn set_share(&mut self, id: &str, share: Option<String>) {
        if let Some(p) = self.find_mut(id) {
            p.share_id = share;
        }
        self.write(id);
    }

    /// Keeps an image in the data folder and returns its `local:<name>` source.
    pub fn save_image(&self, bytes: &[u8], name: &str) -> Result<String> {
        let ext = name
            .rsplit('.')
            .next()
            .map(safe_name)
            .filter(|e| !e.is_empty())
            .unwrap_or("png".into());
        let file = format!("{:016x}.{}", random_u64(), ext.to_lowercase());
        if let Some(dir) = &self.dir {
            write_atomic(&dir.join("files").join(&file), bytes).map_err(|e| ApiError::Server(e.to_string()))?;
        }
        Ok(format!("local:{file}"))
    }

    fn file_path(&self, src: &str) -> Option<PathBuf> {
        let dir = self.dir.as_ref()?;
        if let Some(name) = src.strip_prefix("local:") {
            return Some(dir.join("files").join(safe_name(name)));
        }
        let name = safe_name(src.strip_prefix("/files/")?);
        (!name.is_empty()).then(|| dir.join("cache").join(name))
    }

    /// The bytes of a local image, or of a server image this computer already has.
    pub fn file(&self, src: &str) -> Option<Vec<u8>> {
        std::fs::read(self.file_path(src)?).ok()
    }

    pub fn cache_file(&self, src: &str, bytes: &[u8]) {
        if let Some(path) = self.file_path(src).filter(|_| src.starts_with("/files/")) {
            let _ = write_atomic(&path, bytes);
        }
    }

    /// Ties the sync state to one account. Another account gets every page as new.
    pub fn claim(&mut self, owner: &str) {
        if self.owner == owner {
            return;
        }
        if !self.owner.is_empty() {
            for p in &mut self.pages {
                p.remote_id = None;
                p.remote_at = None;
                p.share_id = None;
                p.dirty = true;
            }
            let ids: Vec<String> = self.pages.iter().map(|p| p.id.clone()).collect();
            for id in ids {
                self.write(&id);
            }
            self.deleted.clear();
            self.uploads.clear();
        }
        self.owner = owner.to_string();
        self.write_state();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("soroi-notes-test-{name}-{:x}", random_u64()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn pages_survive_a_restart() {
        let dir = temp_dir("restart");
        let mut s = Store::open(dir.clone()).unwrap();
        let a = s.create("");
        let links = Links::new(vec![(a.id.clone(), "First".into())]);
        s.update(&a.id, Some("First"), Some(&doc::from_markdown("Hello **you**", &links)))
            .unwrap();
        let b = s.create("Second");
        let d = doc::from_markdown("See [[First]]", &Links::new(vec![(a.id.clone(), "First".into())]));
        s.update(&b.id, None, Some(&d)).unwrap();
        let img = s.save_image(b"png", "shot.PNG").unwrap();
        assert!(img.starts_with("local:") && img.ends_with(".png"), "{img}");

        let s = Store::open(dir.clone()).unwrap();
        assert_eq!(s.pages.len(), 2);
        let first = s.get(&a.id).unwrap();
        assert_eq!(first.title, "First");
        assert_eq!(first.backlinks.len(), 1);
        assert_eq!(s.file(&img).as_deref(), Some(&b"png"[..]));
        assert_eq!(s.search("hello")[0].id, a.id);
        assert!(s.search("nothing like this").is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn plans_survive_a_restart_and_do_not_sync() {
        let dir = temp_dir("plan");
        let mut s = Store::open(dir.clone()).unwrap();
        let a = s.create("Dinner");
        s.find_mut(&a.id).unwrap().dirty = false;
        let plan = Plan {
            when: Some(crate::plan::When::on(chrono::NaiveDate::from_ymd_opt(2026, 12, 3).unwrap())),
            done: Some(false),
        };
        assert_eq!(s.set_plan(&a.id, plan).unwrap().updated_at, a.updated_at);
        assert!(!s.find(&a.id).unwrap().dirty);
        // An edit of the text keeps the plan.
        s.update(&a.id, Some("Dinner at eight"), None).unwrap();
        let s = Store::open(dir.clone()).unwrap();
        assert_eq!(s.get(&a.id).unwrap().plan, plan);
        assert_eq!(s.list()[0].plan, plan);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_unchanged_save_stays_clean() {
        let mut s = Store::memory();
        let a = s.create("A");
        s.find_mut(&a.id).unwrap().dirty = false;
        let d = s.find(&a.id).unwrap().doc.clone();
        s.update(&a.id, Some("A"), Some(&d)).unwrap();
        assert!(!s.find(&a.id).unwrap().dirty);
        s.update(&a.id, Some("B"), None).unwrap();
        assert!(s.find(&a.id).unwrap().dirty);
    }

    #[test]
    fn file_names_stay_in_their_folder() {
        let s = Store {
            dir: Some(PathBuf::from("/data")),
            ..Store::memory()
        };
        assert_eq!(s.file_path("local:../../etc/passwd"), Some(PathBuf::from("/data/files/etcpasswd")));
        assert_eq!(s.file_path("/files/../x"), Some(PathBuf::from("/data/cache/x")));
        assert_eq!(s.file_path("https://example.com/a.png"), None);
    }

    #[test]
    fn ids_look_like_uuids() {
        let id = new_id();
        assert_eq!(id.len(), 36);
        assert_eq!(id.as_bytes()[14], b'4');
    }
}
