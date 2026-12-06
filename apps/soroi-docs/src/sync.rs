//! Sync with the Soroi web app, one whole document at a time. `plan` runs on a thread and talks to the
//! server; `apply` runs on the UI thread and skips results for documents that changed meanwhile.
//!
//! - Changed here only: put it on the server.
//! - Changed on the server only: take the server copy.
//! - Changed on both sides: keep both. The local copy becomes a new document "… (this computer)".
//! - Deleted on one side: delete it on the other, unless the other side changed it.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use crate::api::{ApiError, Put, Remote};
use crate::model::{Document, SyncState, new_id, now_ms};

pub const EVERY: Duration = Duration::from_secs(60);

#[derive(Debug)]
pub enum Update {
    /// The server took the document as it was at revision `rev`.
    Pushed { id: String, rev: u64, base: String },
    /// The server copy replaces the local one, or is new here.
    Pulled(Document),
    /// Deleted on the server and unchanged here.
    Removed { id: String, rev: u64 },
    /// Both sides changed. The local copy goes on as a new document, the server copy replaces it.
    Conflict { copy: Document, server: Document, rev: u64 },
    /// These ids are deleted on the server now.
    DeletedRemote(Vec<String>),
}

#[derive(Debug, Default)]
pub struct Outcome {
    pub updates: Vec<Update>,
    pub error: Option<ApiError>,
}

fn conflict_copy(d: &Document) -> Document {
    let mut copy = d.clone();
    copy.id = new_id();
    copy.title = format!("{} (this computer)", d.title);
    copy.sync = SyncState { base: None, dirty: true };
    copy.share_id = None;
    copy.updated = now_ms();
    copy
}

/// Talks to the server about a snapshot of the local documents. Stops at the first error.
pub fn plan(docs: &[Document], deleted: &[String], remote: &dyn Remote) -> Outcome {
    let mut out = Outcome::default();
    if let Err(e) = plan_into(docs, deleted, remote, &mut out.updates) {
        out.error = Some(e);
    }
    out
}

fn plan_into(docs: &[Document], deleted: &[String], remote: &dyn Remote, out: &mut Vec<Update>) -> Result<(), ApiError> {
    let list = remote.list()?;
    let server: HashMap<&str, &str> = list.iter().map(|s| (s.id.as_str(), s.updated_at.as_str())).collect();
    let mut gone = Vec::new();
    for id in deleted {
        if server.contains_key(id.as_str()) {
            remote.delete(id)?;
        }
        gone.push(id.clone());
    }
    if !gone.is_empty() {
        out.push(Update::DeletedRemote(gone));
    }
    for d in docs {
        let at_server = server.get(d.id.as_str()).copied();
        match (&d.sync.base, at_server) {
            (None, _) => push(d, None, remote, out)?,
            (Some(_), None) if d.sync.dirty => push(d, None, remote, out)?,
            (Some(_), None) => out.push(Update::Removed { id: d.id.clone(), rev: d.rev }),
            (Some(base), Some(seen)) => {
                let changed_there = base != seen;
                if changed_there && d.sync.dirty {
                    out.push(Update::Conflict { copy: conflict_copy(d), server: remote.get(&d.id)?, rev: d.rev });
                } else if changed_there {
                    out.push(Update::Pulled(remote.get(&d.id)?));
                } else if d.sync.dirty {
                    push(d, Some(base), remote, out)?;
                }
            }
        }
    }
    for s in &list {
        if !docs.iter().any(|b| b.id == s.id) && !deleted.contains(&s.id) {
            out.push(Update::Pulled(remote.get(&s.id)?));
        }
    }
    Ok(())
}

fn push(d: &Document, base: Option<&str>, remote: &dyn Remote, out: &mut Vec<Update>) -> Result<(), ApiError> {
    match remote.put(d, base)? {
        Put::Saved(at) => out.push(Update::Pushed { id: d.id.clone(), rev: d.rev, base: at }),
        Put::Conflict => out.push(Update::Conflict { copy: conflict_copy(d), server: remote.get(&d.id)?, rev: d.rev }),
    }
    Ok(())
}

/// What `apply` changed, for saving and for the status line.
#[derive(Debug, Default, PartialEq)]
pub struct Applied {
    pub changed: Vec<String>,
    pub removed: Vec<String>,
    pub conflicts: usize,
    pub cleared_deleted: Vec<String>,
}

/// Applies a sync's results. A document edited here since the snapshot keeps its edits and stays dirty,
/// so the next sync handles it.
pub fn apply(docs: &mut Vec<Document>, updates: Vec<Update>) -> Applied {
    let mut done = Applied::default();
    for u in updates {
        match u {
            Update::Pushed { id, rev, base } => {
                if let Some(d) = docs.iter_mut().find(|b| b.id == id) {
                    d.sync.base = Some(base);
                    d.sync.dirty = d.rev != rev;
                    done.changed.push(id);
                }
            }
            Update::Pulled(server) => match docs.iter().position(|b| b.id == server.id) {
                Some(i) if !docs[i].sync.dirty => {
                    done.changed.push(server.id.clone());
                    docs[i] = server;
                }
                Some(_) => {}
                None => {
                    done.changed.push(server.id.clone());
                    docs.push(server);
                }
            },
            Update::Removed { id, rev } => {
                if let Some(i) = docs.iter().position(|b| b.id == id && b.rev == rev) {
                    docs.remove(i);
                    done.removed.push(id);
                }
            }
            Update::Conflict { copy, server, rev } => {
                let Some(i) = docs.iter().position(|b| b.id == server.id) else { continue };
                // Edits made during the sync go into the copy too.
                let mut copy = copy;
                if docs[i].rev != rev {
                    copy.doc = docs[i].doc.clone();
                }
                done.changed.push(copy.id.clone());
                done.changed.push(server.id.clone());
                done.conflicts += 1;
                docs[i] = server;
                docs.push(copy);
            }
            Update::DeletedRemote(ids) => done.cleared_deleted = ids,
        }
    }
    docs.sort_by_key(|b| std::cmp::Reverse(b.updated));
    done
}

pub enum Ask {
    Now(Vec<Document>, Vec<String>),
    Stop,
}

/// The sync thread: runs `plan` for each snapshot it gets and sends the outcome back.
pub fn spawn(remote: Box<dyn Remote + Send>, rx: Receiver<Ask>, tx: Sender<Outcome>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        while let Ok(Ask::Now(docs, deleted)) = rx.recv() {
            let outcome = plan(&docs, &deleted, remote.as_ref());
            if tx.send(outcome).is_err() {
                break;
            }
            ctx.request_repaint();
        }
    });
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::api::Summary;
    use crate::doc::Style;
    use crate::doc::edit::Pos;

    /// An in-memory server that stamps every save with a counter.
    #[derive(Default)]
    struct Fake {
        docs: RefCell<Vec<Document>>,
        tick: RefCell<u32>,
    }

    impl Fake {
        fn stamp(&self) -> String {
            *self.tick.borrow_mut() += 1;
            format!("2026-12-03T10:00:{:02}.000Z", *self.tick.borrow())
        }

        fn web_edit(&self, id: &str, input: &str) {
            let at = self.stamp();
            let mut docs = self.docs.borrow_mut();
            let d = docs.iter_mut().find(|b| b.id == id).unwrap();
            d.doc = crate::doc::Doc::default();
            d.doc.insert_text(Pos::new(0, 0), input, &Style::default());
            d.sync.base = Some(at);
        }
    }

    impl Remote for Fake {
        fn list(&self) -> crate::api::Result<Vec<Summary>> {
            Ok(self.docs.borrow().iter().map(|b| Summary { id: b.id.clone(), updated_at: b.sync.base.clone().unwrap() }).collect())
        }
        fn get(&self, id: &str) -> crate::api::Result<Document> {
            let mut d = self.docs.borrow().iter().find(|b| b.id == id).cloned().ok_or(ApiError::Server("Document not found.".into()))?;
            d.sync.dirty = false;
            Ok(d)
        }
        fn put(&self, d: &Document, base: Option<&str>) -> crate::api::Result<Put> {
            let seen = self.docs.borrow().iter().find(|b| b.id == d.id).and_then(|b| b.sync.base.clone());
            if seen.as_deref() != base {
                return Ok(Put::Conflict);
            }
            let at = self.stamp();
            let mut copy = d.clone();
            copy.sync = SyncState { base: Some(at.clone()), dirty: false };
            let mut docs = self.docs.borrow_mut();
            docs.retain(|b| b.id != d.id);
            docs.push(copy);
            Ok(Put::Saved(at))
        }
        fn delete(&self, id: &str) -> crate::api::Result<()> {
            self.docs.borrow_mut().retain(|b| b.id != id);
            Ok(())
        }
    }

    fn edit(d: &mut Document, input: &str) {
        d.doc = crate::doc::Doc::default();
        d.doc.insert_text(Pos::new(0, 0), input, &Style::default());
        d.touch();
    }

    fn text(d: &Document) -> String {
        d.doc.plain_text()
    }

    fn sync(local: &mut Vec<Document>, deleted: &[String], server: &Fake) -> Applied {
        let out = plan(local, deleted, server);
        assert_eq!(out.error, None);
        apply(local, out.updates)
    }

    #[test]
    fn pushes_new_and_changed_documents_and_pulls_web_edits() {
        let server = Fake::default();
        let mut local = vec![Document::new("Offer")];
        edit(&mut local[0], "1");
        sync(&mut local, &[], &server);
        assert!(!local[0].sync.dirty);
        assert_eq!(text(&server.docs.borrow()[0]), "1");

        edit(&mut local[0], "2");
        sync(&mut local, &[], &server);
        assert_eq!(text(&server.docs.borrow()[0]), "2");

        let id = local[0].id.clone();
        server.web_edit(&id, "web");
        sync(&mut local, &[], &server);
        assert_eq!(text(&local[0]), "web");
        assert_eq!(local.len(), 1);
    }

    #[test]
    fn keeps_both_sides_of_a_conflict() {
        let server = Fake::default();
        let mut local = vec![Document::new("Offer")];
        sync(&mut local, &[], &server);
        let id = local[0].id.clone();
        server.web_edit(&id, "web");
        edit(&mut local[0], "here");
        let done = sync(&mut local, &[], &server);
        assert_eq!(done.conflicts, 1);
        let mine = local.iter().find(|b| b.id != id).unwrap();
        assert_eq!(mine.title, "Offer (this computer)");
        assert_eq!(text(mine), "here");
        assert_eq!(text(local.iter().find(|b| b.id == id).unwrap()), "web");
        // The copy reaches the server on the next sync.
        sync(&mut local, &[], &server);
        assert_eq!(server.docs.borrow().len(), 2);
    }

    #[test]
    fn deletes_travel_both_ways_and_web_documents_arrive() {
        let server = Fake::default();
        let mut local = vec![Document::new("A"), Document::new("B")];
        sync(&mut local, &[], &server);
        let (a, b) = (local[0].id.clone(), local[1].id.clone());
        // Deleted here: the server loses it.
        local.retain(|w| w.id != a);
        let done = sync(&mut local, std::slice::from_ref(&a), &server);
        assert_eq!(done.cleared_deleted, vec![a.clone()]);
        assert!(server.docs.borrow().iter().all(|w| w.id != a));
        // Deleted on the server: gone here too.
        server.delete(&b).unwrap();
        sync(&mut local, &[], &server);
        assert!(local.is_empty());
        // Made on the web: arrives here.
        let mut web = Document::new("From the web");
        web.sync.base = Some(server.stamp());
        server.docs.borrow_mut().push(web);
        sync(&mut local, &[], &server);
        assert_eq!(local[0].title, "From the web");
    }

    #[test]
    fn edits_during_a_sync_stay() {
        let server = Fake::default();
        let mut local = vec![Document::new("A")];
        edit(&mut local[0], "1");
        let out = plan(&local, &[], &server);
        edit(&mut local[0], "2");
        apply(&mut local, out.updates);
        assert!(local[0].sync.dirty);
        assert_eq!(text(&local[0]), "2");
        sync(&mut local, &[], &server);
        assert_eq!(text(&server.docs.borrow()[0]), "2");
    }
}

/// Runs against a real Docs server: `SOROI_DOCS_TEST_URL=… SOROI_DOCS_TEST_TOKEN=sd_… cargo test -p
/// soroi-docs -- --ignored live`. It makes and deletes its own documents.
#[cfg(test)]
mod live {
    use super::*;
    use crate::api::Api;
    use crate::doc::Style;
    use crate::doc::edit::Pos;
    use crate::doc::json::doc_json;

    fn api() -> Api {
        Api::new(&std::env::var("SOROI_DOCS_TEST_URL").unwrap(), &std::env::var("SOROI_DOCS_TEST_TOKEN").unwrap())
    }

    fn sync(docs: &mut Vec<Document>, deleted: &[String], remote: &Api) -> Applied {
        let out = plan(docs, deleted, remote);
        assert!(out.error.is_none(), "{:?}", out.error);
        apply(docs, out.updates)
    }

    #[test]
    #[ignore]
    fn live_round_trip_conflict_and_delete() {
        let remote = api();
        let mut docs: Vec<Document> = crate::demo::documents().into_iter().take(1).collect();
        docs[0].title = format!("Live test {}", now_ms());
        docs[0].touch();
        let id = docs[0].id.clone();
        sync(&mut docs, &[], &remote);
        let mine = docs.iter().find(|d| d.id == id).unwrap();
        assert!(!mine.sync.dirty);
        let server = remote.get(&id).unwrap();
        assert_eq!(doc_json(&server.doc), doc_json(&mine.doc), "the server keeps the document as sent");
        assert_eq!(server.title, mine.title);

        // Another device changes the server copy while this one edits.
        let mut other = server.clone();
        other.doc.insert_text(Pos::new(2, 0), "Web edit. ", &Style::default());
        assert!(matches!(remote.put(&other, server.sync.base.as_deref()).unwrap(), Put::Saved(_)));
        let i = docs.iter().position(|d| d.id == id).unwrap();
        docs[i].doc.insert_text(Pos::new(2, 0), "Desktop edit. ", &Style::default());
        docs[i].touch();
        let done = sync(&mut docs, &[], &remote);
        assert_eq!(done.conflicts, 1);
        let kept = docs.iter().find(|d| d.id == id).unwrap();
        assert!(kept.doc.plain_text().contains("Web edit."));
        let copy = docs.iter().find(|d| d.title.ends_with("(this computer)")).unwrap().clone();
        assert!(copy.doc.plain_text().contains("Desktop edit."));
        sync(&mut docs, &[], &remote);
        assert!(remote.list().unwrap().iter().any(|s| s.id == copy.id), "the copy is on the server too");

        // Deleting here deletes there.
        docs.retain(|d| d.id != id && d.id != copy.id);
        sync(&mut docs, &[id.clone(), copy.id.clone()], &remote);
        let left = remote.list().unwrap();
        assert!(!left.iter().any(|s| s.id == id || s.id == copy.id));
    }
}
