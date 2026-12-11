//! Sync with the Soroi PDF web app, one whole PDF at a time. `plan` runs on a thread and talks to the
//! server; `apply` runs on the UI thread and skips results for PDFs that changed meanwhile.
//!
//! - Changed here only: send it to the server.
//! - Changed on the server only: take the server copy.
//! - Changed on both sides: keep both. The copy from here becomes a new PDF "… (this computer)".
//! - Deleted on one side: delete it on the other, unless the other side changed it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use crate::api::{ApiError, Put, Remote, Summary};
use crate::library::{Entry, Library};
use crate::util::{new_id, stem};

pub const EVERY: Duration = Duration::from_secs(60);

#[derive(Debug)]
pub struct Pulled {
    pub id: String,
    pub name: String,
    pub pages: u32,
    pub base: String,
    pub bytes: Vec<u8>,
}

#[derive(Debug)]
pub enum Update {
    /// The server took the PDF as it was when the entry's `updated` was `seen`.
    Pushed { id: String, seen: u64, base: String },
    /// The server copy replaces the one here, or is new here.
    Pulled(Pulled),
    /// Deleted on the server and unchanged here.
    Removed { id: String, seen: u64 },
    /// Both sides changed. The copy here goes on as a new PDF; the server copy replaces it.
    Conflict { seen: u64, server: Pulled },
    /// These ids are deleted on the server now.
    DeletedRemote(Vec<String>),
}

#[derive(Debug, Default)]
pub struct Outcome {
    pub updates: Vec<Update>,
    pub error: Option<ApiError>,
}

/// What sync needs from the library, copied so the thread does not hold it.
pub struct Snapshot {
    pub entries: Vec<(Entry, PathBuf)>,
    pub deleted: Vec<String>,
}

impl Snapshot {
    pub fn of(lib: &Library) -> Snapshot {
        Snapshot {
            entries: lib.entries.iter().filter_map(|e| Some((e.clone(), lib.path(&e.id)?))).collect(),
            deleted: lib.deleted.clone(),
        }
    }
}

fn pull(remote: &dyn Remote, s: &Summary) -> Result<Pulled, ApiError> {
    Ok(Pulled { id: s.id.clone(), name: s.name.clone(), pages: s.pages, base: s.updated_at.clone(), bytes: remote.get(&s.id)? })
}

/// Talks to the server about a snapshot of the library. Stops at the first error.
pub fn plan(snap: &Snapshot, remote: &dyn Remote) -> Outcome {
    let mut out = Outcome::default();
    if let Err(e) = plan_into(snap, remote, &mut out.updates) {
        out.error = Some(e);
    }
    out
}

fn plan_into(snap: &Snapshot, remote: &dyn Remote, out: &mut Vec<Update>) -> Result<(), ApiError> {
    let list = remote.list()?;
    let server: HashMap<&str, &Summary> = list.iter().map(|s| (s.id.as_str(), s)).collect();
    let mut gone = Vec::new();
    for id in &snap.deleted {
        if server.contains_key(id.as_str()) {
            remote.delete(id)?;
        }
        gone.push(id.clone());
    }
    if !gone.is_empty() {
        out.push(Update::DeletedRemote(gone));
    }
    for (e, path) in &snap.entries {
        let read = || std::fs::read(path).map_err(|err| ApiError::Server(format!("Cannot read {}: {err}", path.display())));
        let at_server = server.get(e.id.as_str()).copied();
        match (&e.base, at_server) {
            (None, _) | (Some(_), None) if e.dirty || e.base.is_none() => match remote.put(&e.id, &e.name, &read()?, None)? {
                Put::Saved(base) => out.push(Update::Pushed { id: e.id.clone(), seen: e.updated, base }),
                // The id is taken on the server. The server copy wins; this one goes on as a copy.
                Put::Conflict => {
                    if let Some(s) = at_server {
                        out.push(Update::Conflict { seen: e.updated, server: pull(remote, s)? });
                    }
                }
            },
            (Some(_), None) => out.push(Update::Removed { id: e.id.clone(), seen: e.updated }),
            (Some(base), Some(s)) => {
                let changed_there = *base != s.updated_at;
                if changed_there && e.dirty {
                    out.push(Update::Conflict { seen: e.updated, server: pull(remote, s)? });
                } else if changed_there {
                    out.push(Update::Pulled(pull(remote, s)?));
                } else if e.dirty {
                    let mut base = base.clone();
                    if s.name != e.name {
                        base = remote.rename(&e.id, &e.name)?;
                    }
                    match remote.put(&e.id, &e.name, &read()?, Some(&base))? {
                        Put::Saved(at) => out.push(Update::Pushed { id: e.id.clone(), seen: e.updated, base: at }),
                        Put::Conflict => out.push(Update::Conflict { seen: e.updated, server: pull(remote, s)? }),
                    }
                }
            }
            _ => {}
        }
    }
    for s in &list {
        if !snap.entries.iter().any(|(e, _)| e.id == s.id) && !snap.deleted.contains(&s.id) {
            out.push(Update::Pulled(pull(remote, s)?));
        }
    }
    Ok(())
}

/// What `apply` changed, for the open PDF and the status line.
#[derive(Debug, Default, PartialEq)]
pub struct Applied {
    pub changed: Vec<String>,
    pub removed: Vec<String>,
    pub conflicts: usize,
}

/// Applies a sync's results. A PDF changed here since the snapshot keeps its changes and stays
/// dirty, so the next sync handles it. `busy` is a PDF open with unsaved changes; it waits too.
pub fn apply(lib: &mut Library, updates: Vec<Update>, busy: Option<&str>) -> Result<Applied, String> {
    let mut done = Applied::default();
    let unchanged = |lib: &Library, id: &str, seen: u64| lib.get(id).is_none_or(|e| e.updated == seen) && busy != Some(id);
    for u in updates {
        match u {
            Update::Pushed { id, seen, base } => {
                if let Some(e) = lib.get_mut(&id) {
                    e.base = Some(base);
                    if e.updated == seen {
                        e.dirty = false;
                    }
                }
            }
            Update::Pulled(p) => {
                if busy == Some(p.id.as_str()) || lib.get(&p.id).is_some_and(|e| e.dirty) {
                    continue;
                }
                if lib.get(&p.id).is_some() {
                    lib.replace(&p.id, &p.bytes, p.pages, Some(p.base.clone()))?;
                    if let Some(e) = lib.get_mut(&p.id) {
                        e.name = p.name;
                    }
                } else {
                    lib.add(Some(p.id.clone()), &p.name, &p.bytes, p.pages, Some(p.base))?;
                }
                done.changed.push(p.id);
            }
            Update::Removed { id, seen } => {
                if unchanged(lib, &id, seen) {
                    lib.forget(&id);
                    done.removed.push(id);
                }
            }
            Update::Conflict { seen, server } => {
                if !unchanged(lib, &server.id, seen) {
                    continue;
                }
                if let (Some(e), Ok(bytes)) = (lib.get(&server.id).cloned(), lib.read(&server.id)) {
                    lib.add(Some(new_id()), &format!("{} (this computer).pdf", stem(&e.name)), &bytes, e.pages, None)?;
                    done.conflicts += 1;
                }
                lib.replace(&server.id, &server.bytes, server.pages, Some(server.base))?;
                if let Some(e) = lib.get_mut(&server.id) {
                    e.name = server.name;
                }
                done.changed.push(server.id);
            }
            Update::DeletedRemote(ids) => lib.deleted.retain(|d| !ids.contains(d)),
        }
    }
    lib.sort();
    lib.save_index()?;
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    struct Fake {
        pdfs: RefCell<Vec<(Summary, Vec<u8>)>>,
        clock: RefCell<u32>,
    }

    impl Fake {
        fn tick(&self) -> String {
            *self.clock.borrow_mut() += 1;
            format!("2026-12-10T10:00:{:02}.000Z", self.clock.borrow())
        }
    }

    impl Remote for Fake {
        fn list(&self) -> crate::api::Result<Vec<Summary>> {
            Ok(self.pdfs.borrow().iter().map(|(s, _)| s.clone()).collect())
        }
        fn get(&self, id: &str) -> crate::api::Result<Vec<u8>> {
            Ok(self.pdfs.borrow().iter().find(|(s, _)| s.id == id).map(|(_, b)| b.clone()).unwrap_or_default())
        }
        fn put(&self, id: &str, name: &str, bytes: &[u8], replace: Option<&str>) -> crate::api::Result<Put> {
            let at = self.tick();
            let mut pdfs = self.pdfs.borrow_mut();
            match (replace, pdfs.iter_mut().find(|(s, _)| s.id == id)) {
                (Some(base), Some((s, b))) if s.updated_at == base => {
                    s.updated_at = at.clone();
                    *b = bytes.to_vec();
                    Ok(Put::Saved(at))
                }
                (_, Some(_)) => Ok(Put::Conflict),
                (_, None) => {
                    pdfs.push((Summary { id: id.into(), name: name.into(), pages: 1, updated_at: at.clone() }, bytes.to_vec()));
                    Ok(Put::Saved(at))
                }
            }
        }
        fn rename(&self, id: &str, name: &str) -> crate::api::Result<String> {
            let at = self.tick();
            if let Some((s, _)) = self.pdfs.borrow_mut().iter_mut().find(|(s, _)| s.id == id) {
                s.name = name.into();
                s.updated_at = at.clone();
            }
            Ok(at)
        }
        fn delete(&self, id: &str) -> crate::api::Result<()> {
            self.pdfs.borrow_mut().retain(|(s, _)| s.id != id);
            Ok(())
        }
    }

    fn run(lib: &mut Library, server: &Fake) -> Applied {
        let out = plan(&Snapshot::of(lib), server);
        assert_eq!(out.error, None);
        apply(lib, out.updates, None).unwrap()
    }

    #[test]
    fn sends_takes_and_keeps_both() {
        let dir = std::env::temp_dir().join(format!("soroi-pdf-sync-{}", crate::util::random_u64()));
        let mut lib = Library::open(Some(dir.clone()));
        let server = Fake::default();
        let id = lib.add(None, "Lease", b"here 1", 1, None).unwrap();
        run(&mut lib, &server);
        assert!(!lib.get(&id).unwrap().dirty);
        assert_eq!(server.get(&id).unwrap(), b"here 1");

        // Changed on the server only.
        server.pdfs.borrow_mut()[0].1 = b"web 2".to_vec();
        server.pdfs.borrow_mut()[0].0.updated_at = server.tick();
        run(&mut lib, &server);
        assert_eq!(lib.read(&id).unwrap(), b"web 2");

        // Renamed and changed here only.
        lib.rename(&id, "Lease signed").unwrap();
        lib.replace(&id, b"here 3", 1, None).unwrap();
        run(&mut lib, &server);
        assert_eq!(server.pdfs.borrow()[0].0.name, "Lease signed.pdf");
        assert_eq!(server.get(&id).unwrap(), b"here 3");

        // Changed on both sides: both copies stay.
        lib.replace(&id, b"here 4", 1, None).unwrap();
        server.pdfs.borrow_mut()[0].1 = b"web 4".to_vec();
        server.pdfs.borrow_mut()[0].0.updated_at = server.tick();
        assert_eq!(run(&mut lib, &server).conflicts, 1);
        assert_eq!(lib.read(&id).unwrap(), b"web 4");
        let copy = lib.entries.iter().find(|e| e.name == "Lease signed (this computer).pdf").unwrap().id.clone();
        run(&mut lib, &server);
        assert_eq!(server.get(&copy).unwrap(), b"here 4");

        // Deleted here, then on the server.
        lib.delete(&copy).unwrap();
        run(&mut lib, &server);
        assert_eq!(server.pdfs.borrow().len(), 1);
        server.pdfs.borrow_mut().clear();
        run(&mut lib, &server);
        assert!(lib.entries.is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
