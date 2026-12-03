//! Sync with the Soroi web app, one whole workbook at a time. `plan` runs on a thread and talks to the
//! server; `apply` runs on the UI thread and skips results for workbooks that changed meanwhile.
//!
//! - Changed here only: put it on the server.
//! - Changed on the server only: take the server copy.
//! - Changed on both sides: keep both. The local copy becomes a new workbook "… (this computer)".
//! - Deleted on one side: delete it on the other, unless the other side changed it.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use crate::api::{ApiError, Put, Remote};
use crate::model::{SyncState, Workbook, new_id, now_ms};

pub const EVERY: Duration = Duration::from_secs(60);

#[derive(Debug)]
pub enum Update {
    /// The server took the workbook as it was at revision `rev`.
    Pushed { id: String, rev: u64, base: String },
    /// The server copy replaces the local one, or is new here.
    Pulled(Workbook),
    /// Deleted on the server and unchanged here.
    Removed { id: String, rev: u64 },
    /// Both sides changed. The local copy goes on as a new workbook, the server copy replaces it.
    Conflict { copy: Workbook, server: Workbook, rev: u64 },
    /// These ids are deleted on the server now.
    DeletedRemote(Vec<String>),
}

#[derive(Debug, Default)]
pub struct Outcome {
    pub updates: Vec<Update>,
    pub error: Option<ApiError>,
}

fn conflict_copy(wb: &Workbook) -> Workbook {
    let mut copy = wb.clone();
    copy.id = new_id();
    for t in &mut copy.tabs {
        t.id = new_id();
    }
    copy.title = format!("{} (this computer)", wb.title);
    copy.sync = SyncState { base: None, dirty: true };
    copy.updated = now_ms();
    copy
}

/// Talks to the server about a snapshot of the local workbooks. Stops at the first error.
pub fn plan(books: &[Workbook], deleted: &[String], remote: &dyn Remote) -> Outcome {
    let mut out = Outcome::default();
    if let Err(e) = plan_into(books, deleted, remote, &mut out.updates) {
        out.error = Some(e);
    }
    out
}

fn plan_into(books: &[Workbook], deleted: &[String], remote: &dyn Remote, out: &mut Vec<Update>) -> Result<(), ApiError> {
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
    for wb in books {
        let at_server = server.get(wb.id.as_str()).copied();
        match (&wb.sync.base, at_server) {
            (None, _) => push(wb, None, remote, out)?,
            (Some(_), None) if wb.sync.dirty => push(wb, None, remote, out)?,
            (Some(_), None) => out.push(Update::Removed { id: wb.id.clone(), rev: wb.rev }),
            (Some(base), Some(seen)) => {
                let changed_there = base != seen;
                if changed_there && wb.sync.dirty {
                    out.push(Update::Conflict { copy: conflict_copy(wb), server: remote.get(&wb.id)?, rev: wb.rev });
                } else if changed_there {
                    out.push(Update::Pulled(remote.get(&wb.id)?));
                } else if wb.sync.dirty {
                    push(wb, Some(base), remote, out)?;
                }
            }
        }
    }
    for s in &list {
        if !books.iter().any(|b| b.id == s.id) && !deleted.contains(&s.id) {
            out.push(Update::Pulled(remote.get(&s.id)?));
        }
    }
    Ok(())
}

fn push(wb: &Workbook, base: Option<&str>, remote: &dyn Remote, out: &mut Vec<Update>) -> Result<(), ApiError> {
    match remote.put(wb, base)? {
        Put::Saved(at) => out.push(Update::Pushed { id: wb.id.clone(), rev: wb.rev, base: at }),
        Put::Conflict => out.push(Update::Conflict { copy: conflict_copy(wb), server: remote.get(&wb.id)?, rev: wb.rev }),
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

/// Applies a sync's results. A workbook edited here since the snapshot keeps its edits and stays dirty,
/// so the next sync handles it.
pub fn apply(books: &mut Vec<Workbook>, updates: Vec<Update>) -> Applied {
    let mut done = Applied::default();
    for u in updates {
        match u {
            Update::Pushed { id, rev, base } => {
                if let Some(wb) = books.iter_mut().find(|b| b.id == id) {
                    wb.sync.base = Some(base);
                    wb.sync.dirty = wb.rev != rev;
                    done.changed.push(id);
                }
            }
            Update::Pulled(server) => match books.iter().position(|b| b.id == server.id) {
                Some(i) if !books[i].sync.dirty => {
                    done.changed.push(server.id.clone());
                    books[i] = server;
                }
                Some(_) => {}
                None => {
                    done.changed.push(server.id.clone());
                    books.push(server);
                }
            },
            Update::Removed { id, rev } => {
                if let Some(i) = books.iter().position(|b| b.id == id && b.rev == rev) {
                    books.remove(i);
                    done.removed.push(id);
                }
            }
            Update::Conflict { copy, server, rev } => {
                let Some(i) = books.iter().position(|b| b.id == server.id) else { continue };
                // Edits made during the sync go into the copy too.
                let mut copy = copy;
                if books[i].rev != rev {
                    copy.tabs = books[i].tabs.clone();
                    for t in &mut copy.tabs {
                        t.id = new_id();
                    }
                }
                done.changed.push(copy.id.clone());
                done.changed.push(server.id.clone());
                done.conflicts += 1;
                books[i] = server;
                books.push(copy);
            }
            Update::DeletedRemote(ids) => done.cleared_deleted = ids,
        }
    }
    books.sort_by_key(|b| std::cmp::Reverse(b.updated));
    done
}

pub enum Ask {
    Now(Vec<Workbook>, Vec<String>),
    Stop,
}

/// The sync thread: runs `plan` for each snapshot it gets and sends the outcome back.
pub fn spawn(remote: Box<dyn Remote + Send>, rx: Receiver<Ask>, tx: Sender<Outcome>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || {
        while let Ok(Ask::Now(books, deleted)) = rx.recv() {
            let outcome = plan(&books, &deleted, remote.as_ref());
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
    use crate::formula::Cell;
    use crate::model::Change;

    /// An in-memory server that stamps every save with a counter.
    #[derive(Default)]
    struct Fake {
        books: RefCell<Vec<Workbook>>,
        tick: RefCell<u32>,
    }

    impl Fake {
        fn stamp(&self) -> String {
            *self.tick.borrow_mut() += 1;
            format!("2026-12-03T10:00:{:02}.000Z", *self.tick.borrow())
        }

        fn web_edit(&self, id: &str, input: &str) {
            let at = self.stamp();
            let mut books = self.books.borrow_mut();
            let wb = books.iter_mut().find(|b| b.id == id).unwrap();
            wb.tabs[0].cells.insert(0, Cell { input: input.into(), bold: false });
            wb.sync.base = Some(at);
        }
    }

    impl Remote for Fake {
        fn list(&self) -> crate::api::Result<Vec<Summary>> {
            Ok(self.books.borrow().iter().map(|b| Summary { id: b.id.clone(), updated_at: b.sync.base.clone().unwrap() }).collect())
        }
        fn get(&self, id: &str) -> crate::api::Result<Workbook> {
            let mut wb = self.books.borrow().iter().find(|b| b.id == id).cloned().ok_or(ApiError::Server("Sheet not found.".into()))?;
            wb.sync.dirty = false;
            Ok(wb)
        }
        fn put(&self, wb: &Workbook, base: Option<&str>) -> crate::api::Result<Put> {
            let seen = self.books.borrow().iter().find(|b| b.id == wb.id).and_then(|b| b.sync.base.clone());
            if seen.as_deref() != base {
                return Ok(Put::Conflict);
            }
            let at = self.stamp();
            let mut copy = wb.clone();
            copy.sync = SyncState { base: Some(at.clone()), dirty: false };
            let mut books = self.books.borrow_mut();
            books.retain(|b| b.id != wb.id);
            books.push(copy);
            Ok(Put::Saved(at))
        }
        fn delete(&self, id: &str) -> crate::api::Result<()> {
            self.books.borrow_mut().retain(|b| b.id != id);
            Ok(())
        }
    }

    fn edit(wb: &mut Workbook, input: &str) {
        wb.set_cells(0, &[Change { row: 0, col: 0, cell: Cell { input: input.into(), bold: false } }]);
    }

    fn a1(wb: &Workbook) -> String {
        wb.tabs[0].cells.get(&0).map(|c| c.input.clone()).unwrap_or_default()
    }

    fn sync(local: &mut Vec<Workbook>, deleted: &[String], server: &Fake) -> Applied {
        let out = plan(local, deleted, server);
        assert_eq!(out.error, None);
        apply(local, out.updates)
    }

    #[test]
    fn pushes_new_and_changed_workbooks_and_pulls_web_edits() {
        let server = Fake::default();
        let mut local = vec![Workbook::new("Budget")];
        edit(&mut local[0], "1");
        sync(&mut local, &[], &server);
        assert!(!local[0].sync.dirty);
        assert_eq!(a1(&server.books.borrow()[0]), "1");

        edit(&mut local[0], "2");
        sync(&mut local, &[], &server);
        assert_eq!(a1(&server.books.borrow()[0]), "2");

        let id = local[0].id.clone();
        server.web_edit(&id, "web");
        sync(&mut local, &[], &server);
        assert_eq!(a1(&local[0]), "web");
        assert_eq!(local.len(), 1);
    }

    #[test]
    fn keeps_both_sides_of_a_conflict() {
        let server = Fake::default();
        let mut local = vec![Workbook::new("Budget")];
        sync(&mut local, &[], &server);
        let id = local[0].id.clone();
        server.web_edit(&id, "web");
        edit(&mut local[0], "here");
        let done = sync(&mut local, &[], &server);
        assert_eq!(done.conflicts, 1);
        let mine = local.iter().find(|b| b.id != id).unwrap();
        assert_eq!(mine.title, "Budget (this computer)");
        assert_eq!(a1(mine), "here");
        assert_eq!(a1(local.iter().find(|b| b.id == id).unwrap()), "web");
        // The copy reaches the server on the next sync.
        sync(&mut local, &[], &server);
        assert_eq!(server.books.borrow().len(), 2);
    }

    #[test]
    fn deletes_travel_both_ways_and_web_sheets_arrive() {
        let server = Fake::default();
        let mut local = vec![Workbook::new("A"), Workbook::new("B")];
        sync(&mut local, &[], &server);
        let (a, b) = (local[0].id.clone(), local[1].id.clone());
        // Deleted here: the server loses it.
        local.retain(|w| w.id != a);
        let done = sync(&mut local, std::slice::from_ref(&a), &server);
        assert_eq!(done.cleared_deleted, vec![a.clone()]);
        assert!(server.books.borrow().iter().all(|w| w.id != a));
        // Deleted on the server: gone here too.
        server.delete(&b).unwrap();
        sync(&mut local, &[], &server);
        assert!(local.is_empty());
        // Made on the web: arrives here.
        let mut web = Workbook::new("From the web");
        web.sync.base = Some(server.stamp());
        server.books.borrow_mut().push(web);
        sync(&mut local, &[], &server);
        assert_eq!(local[0].title, "From the web");
    }

    #[test]
    fn edits_during_a_sync_stay() {
        let server = Fake::default();
        let mut local = vec![Workbook::new("A")];
        edit(&mut local[0], "1");
        let out = plan(&local, &[], &server);
        edit(&mut local[0], "2");
        apply(&mut local, out.updates);
        assert!(local[0].sync.dirty);
        assert_eq!(a1(&local[0]), "2");
        sync(&mut local, &[], &server);
        assert_eq!(a1(&server.books.borrow()[0]), "2");
    }
}
