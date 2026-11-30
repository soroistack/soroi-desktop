//! Two-way sync between the pages on this computer and a Soroi workspace.
//! It runs only while an account is connected. Network calls happen without the store lock,
//! so typing and saving never wait for the server.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use eframe::egui;
use serde_json::Value;

use crate::api::{Api, ApiError, Page, Result, Summary};
use crate::backend::Msg;
use crate::doc;
use crate::store::{LocalPage, Store};

/// A sync also runs this often without a trigger, to fetch changes made on other devices.
const EVERY: Duration = Duration::from_secs(60);
/// Triggers that come in this close together make one sync.
const SETTLE: Duration = Duration::from_millis(1500);

/// The server calls sync needs. The tests use a fake server.
pub trait Remote {
    fn list(&self) -> Result<Vec<Summary>>;
    fn get(&self, id: &str) -> Result<Page>;
    fn create(&self, title: &str) -> Result<Summary>;
    fn update(&self, id: &str, title: &str, doc: &Value) -> Result<Summary>;
    fn remove(&self, id: &str) -> Result<()>;
    fn upload(&self, bytes: &[u8], mime: &str, name: &str) -> Result<String>;
}

impl Remote for Api {
    fn list(&self) -> Result<Vec<Summary>> {
        Api::list(self)
    }
    fn get(&self, id: &str) -> Result<Page> {
        Api::get(self, id)
    }
    fn create(&self, title: &str) -> Result<Summary> {
        Api::create(self, title)
    }
    fn update(&self, id: &str, title: &str, doc: &Value) -> Result<Summary> {
        Api::update(self, id, Some(title), Some(doc))
    }
    fn remove(&self, id: &str) -> Result<()> {
        Api::remove(self, id)
    }
    fn upload(&self, bytes: &[u8], mime: &str, name: &str) -> Result<String> {
        Api::upload(self, bytes, mime, name)
    }
}

#[derive(Debug, Default)]
pub struct Outcome {
    /// Pages here changed, so the page list needs a reload.
    pub changed: bool,
    /// Pages edited here and on the server. Each got a copy, so no edit is lost.
    pub conflicts: usize,
    /// Pages the server refused, like one that is too long. They stay here and retry next time.
    pub refused: Vec<String>,
}

fn lock(store: &Mutex<Store>) -> MutexGuard<'_, Store> {
    store.lock().unwrap_or_else(|e| e.into_inner())
}

/// Network and sign-in errors end the sync. A refused page only skips that page.
fn page_step<T>(r: Result<T>, out: &mut Outcome, title: &str) -> Result<Option<T>> {
    match r {
        Ok(v) => Ok(Some(v)),
        Err(ApiError::Server(e)) => {
            let title = if title.trim().is_empty() { "Untitled" } else { title };
            out.refused.push(format!("{title}: {e}"));
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// The doc as the server stores it: server page ids in links, server addresses for images.
fn to_server(s: &Store, d: &Value) -> Value {
    let ids: HashMap<&str, &str> = s
        .pages
        .iter()
        .filter_map(|p| Some((p.id.as_str(), p.remote_id.as_deref()?)))
        .collect();
    doc::map_refs(d, &|id| ids.get(id).map(|r| r.to_string()), &|src| {
        s.uploads.iter().find(|(l, _)| l == src).map(|(_, r)| r.clone())
    })
}

/// The doc as this computer stores it. A link to a page that is not here yet keeps the server id,
/// because a page pulled from the server keeps its server id as its local id.
fn from_server(s: &Store, d: &Value) -> Value {
    let ids: HashMap<&str, &str> = s
        .pages
        .iter()
        .filter_map(|p| Some((p.remote_id.as_deref()?, p.id.as_str())))
        .collect();
    doc::map_refs(d, &|id| ids.get(id).map(|l| l.to_string()), &|src| {
        s.uploads.iter().find(|(_, r)| r == src).map(|(l, _)| l.clone())
    })
}

pub fn run(store: &Mutex<Store>, remote: &dyn Remote) -> Result<Outcome> {
    let mut out = Outcome::default();
    let mut on_server: HashMap<String, String> = remote.list()?.into_iter().map(|s| (s.id, s.updated_at)).collect();

    // Pages deleted here.
    let deleted = lock(store).deleted.clone();
    for rid in deleted {
        if on_server.remove(&rid).is_some() && page_step(remote.remove(&rid), &mut out, "A deleted page")?.is_none() {
            continue;
        }
        let mut s = lock(store);
        s.deleted.retain(|d| *d != rid);
        s.write_state();
    }

    // Pages deleted on the server. A page edited here since goes back up as a new page.
    {
        let mut s = lock(store);
        let gone: Vec<(String, bool)> = s
            .pages
            .iter()
            .filter(|p| p.remote_id.as_ref().is_some_and(|r| !on_server.contains_key(r)))
            .map(|p| (p.id.clone(), p.dirty))
            .collect();
        for (id, dirty) in gone {
            if dirty {
                if let Some(p) = s.find_mut(&id) {
                    p.remote_id = None;
                    p.remote_at = None;
                    p.share_id = None;
                }
                s.write(&id);
            } else {
                s.drop_page(&id);
                out.changed = true;
            }
        }
    }

    // New pages get a server id first, so every link in the pushed docs has a target.
    let new: Vec<(String, String)> = lock(store)
        .pages
        .iter()
        .filter(|p| p.remote_id.is_none())
        .map(|p| (p.id.clone(), p.title.clone()))
        .collect();
    for (id, title) in new {
        let Some(made) = page_step(remote.create(&title), &mut out, &title)? else {
            continue;
        };
        let mut s = lock(store);
        match s.find_mut(&id) {
            Some(p) => {
                p.remote_id = Some(made.id.clone());
                p.remote_at = Some(made.updated_at.clone());
                p.dirty = true;
                s.write(&id);
            }
            // Deleted here during the call: delete it on the server next time.
            None => {
                s.deleted.push(made.id.clone());
                s.write_state();
            }
        }
        on_server.insert(made.id, made.updated_at);
    }

    // Edits made here.
    let dirty: Vec<LocalPage> = lock(store)
        .pages
        .iter()
        .filter(|p| p.dirty && p.remote_id.is_some())
        .cloned()
        .collect();
    for p in dirty {
        let rid = p.remote_id.clone().unwrap_or_default();
        if on_server.get(&rid) != p.remote_at.as_ref() {
            // Changed on both sides. The edit made here becomes a new page and the server version wins.
            let mut s = lock(store);
            s.insert(&format!("{} (conflict copy)", p.title.trim()), p.doc.clone());
            if let Some(local) = s.find_mut(&p.id) {
                local.dirty = false;
                local.remote_at = None;
            }
            s.write(&p.id);
            out.conflicts += 1;
            out.changed = true;
            continue;
        }
        let local_images: Vec<String> = {
            let s = lock(store);
            doc::image_srcs(&p.doc)
                .into_iter()
                .filter(|src| src.starts_with("local:") && !s.uploads.iter().any(|(l, _)| l == src))
                .collect()
        };
        for src in local_images {
            let Some(bytes) = lock(store).file(&src) else { continue };
            let name = src.trim_start_matches("local:");
            let mime = crate::backend::image_mime(name).unwrap_or("image/png");
            let Some(url) = page_step(remote.upload(&bytes, mime, name), &mut out, &p.title)? else {
                continue;
            };
            let mut s = lock(store);
            s.cache_file(&url, &bytes);
            s.uploads.push((src, url));
            s.write_state();
        }
        let body = to_server(&lock(store), &p.doc);
        let Some(saved) = page_step(remote.update(&rid, &p.title, &body), &mut out, &p.title)? else {
            continue;
        };
        let mut s = lock(store);
        if let Some(local) = s.find_mut(&p.id) {
            local.remote_at = Some(saved.updated_at.clone());
            if local.version == p.version {
                local.dirty = false;
            }
        }
        s.write(&p.id);
        on_server.insert(rid, saved.updated_at);
    }

    // Changes made on the server.
    for (rid, at) in &on_server {
        let wanted = {
            let s = lock(store);
            match s.pages.iter().find(|p| p.remote_id.as_deref() == Some(rid)) {
                Some(p) => !p.dirty && p.remote_at.as_ref() != Some(at),
                None => !s.deleted.contains(rid),
            }
        };
        if !wanted {
            continue;
        }
        let Some(page) = page_step(remote.get(rid), &mut out, rid)? else {
            continue;
        };
        let mut s = lock(store);
        let d = from_server(&s, &page.doc);
        match s.pages.iter().position(|p| p.remote_id.as_deref() == Some(rid)) {
            // Edited here during the call: the next sync sees both changes and keeps a copy.
            Some(i) if s.pages[i].dirty => continue,
            Some(i) => {
                let p = &mut s.pages[i];
                p.title = page.title;
                p.doc = d;
                p.updated_at = page.updated_at.clone();
                p.share_id = page.share_id;
                p.remote_at = Some(page.updated_at);
                let id = p.id.clone();
                s.write(&id);
            }
            None => {
                s.pages.push(LocalPage {
                    id: rid.clone(),
                    title: page.title,
                    doc: d,
                    updated_at: page.updated_at.clone(),
                    share_id: page.share_id,
                    plan: page.plan,
                    remote_id: Some(rid.clone()),
                    remote_at: Some(page.updated_at),
                    dirty: false,
                    version: 0,
                });
                s.write(rid);
            }
        }
        out.changed = true;
    }
    Ok(out)
}

/// Starts the sync thread. Send `()` to sync soon. The thread syncs only while `cloud` holds an account.
pub fn spawn(store: Arc<Mutex<Store>>, cloud: Arc<Mutex<Option<Api>>>, msgs: Sender<Msg>, ctx: egui::Context) -> Sender<()> {
    let (tx, rx): (Sender<()>, Receiver<()>) = channel();
    std::thread::spawn(move || {
        loop {
            match rx.recv_timeout(EVERY) {
                Ok(()) => {
                    std::thread::sleep(SETTLE);
                    while rx.try_recv().is_ok() {}
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            let api = cloud.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let Some(api) = api else { continue };
            if msgs.send(Msg::Syncing).is_err() {
                break;
            }
            ctx.request_repaint();
            let result = run(&store, &api);
            if msgs.send(Msg::Synced(result)).is_err() {
                break;
            }
            ctx.request_repaint();
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    use crate::doc::Links;

    #[derive(Default)]
    struct Fake {
        pages: RefCell<Vec<(String, String, Value, u64)>>,
        clock: RefCell<u64>,
        files: RefCell<Vec<Vec<u8>>>,
    }

    impl Fake {
        fn tick(&self) -> String {
            *self.clock.borrow_mut() += 1;
            format!("2026-11-30T12:00:00.{:03}Z", *self.clock.borrow())
        }
        fn at(n: u64) -> String {
            format!("2026-11-30T12:00:00.{n:03}Z")
        }
        fn summary(p: &(String, String, Value, u64)) -> Summary {
            Summary {
                id: p.0.clone(),
                title: p.1.clone(),
                excerpt: String::new(),
                shared: false,
                updated_at: Fake::at(p.3),
                plan: Default::default(),
            }
        }
        fn web_edit(&self, id: &str, title: &str) {
            self.tick();
            let now = *self.clock.borrow();
            let mut pages = self.pages.borrow_mut();
            let p = pages.iter_mut().find(|p| p.0 == id).unwrap();
            p.1 = title.into();
            p.3 = now;
        }
        fn titles(&self) -> Vec<String> {
            let mut t: Vec<String> = self.pages.borrow().iter().map(|p| p.1.clone()).collect();
            t.sort();
            t
        }
    }

    impl Remote for Fake {
        fn list(&self) -> Result<Vec<Summary>> {
            Ok(self.pages.borrow().iter().map(Fake::summary).collect())
        }
        fn get(&self, id: &str) -> Result<Page> {
            let pages = self.pages.borrow();
            let p = pages.iter().find(|p| p.0 == id).ok_or(ApiError::Server("Page not found.".into()))?;
            Ok(Page {
                id: p.0.clone(),
                title: p.1.clone(),
                doc: p.2.clone(),
                share_id: None,
                updated_at: Fake::at(p.3),
                plan: Default::default(),
                backlinks: Vec::new(),
            })
        }
        fn create(&self, title: &str) -> Result<Summary> {
            self.tick();
            let p = (
                format!("srv-{}", self.clock.borrow()),
                title.to_string(),
                doc::from_markdown("", &Links::default()),
                *self.clock.borrow(),
            );
            let s = Fake::summary(&p);
            self.pages.borrow_mut().push(p);
            Ok(s)
        }
        fn update(&self, id: &str, title: &str, d: &Value) -> Result<Summary> {
            self.tick();
            let now = *self.clock.borrow();
            let mut pages = self.pages.borrow_mut();
            let p = pages
                .iter_mut()
                .find(|p| p.0 == id)
                .ok_or(ApiError::Server("Page not found.".into()))?;
            p.1 = title.into();
            p.2 = d.clone();
            p.3 = now;
            Ok(Fake::summary(p))
        }
        fn remove(&self, id: &str) -> Result<()> {
            self.pages.borrow_mut().retain(|p| p.0 != id);
            Ok(())
        }
        fn upload(&self, bytes: &[u8], _mime: &str, _name: &str) -> Result<String> {
            self.files.borrow_mut().push(bytes.to_vec());
            Ok(format!("/files/img-{}", self.files.borrow().len()))
        }
    }

    fn titles(store: &Mutex<Store>) -> Vec<String> {
        let mut t: Vec<String> = lock(store).pages.iter().map(|p| p.title.clone()).collect();
        t.sort();
        t
    }

    #[test]
    fn pushes_new_pages_with_links_and_images() {
        let dir = std::env::temp_dir().join(format!("soroi-notes-sync-{:x}", crate::account::random_u64()));
        let store = Mutex::new(Store::open(dir.clone()).unwrap());
        let server = Fake::default();
        let (a, b) = {
            let mut s = lock(&store);
            let a = s.create("Target");
            let b = s.create("Source");
            let img = s.save_image(b"picture", "pic.png").unwrap();
            let links = Links::new(vec![(a.id.clone(), "Target".into())]);
            let d = doc::from_markdown(&format!("See [[Target]]\n![]({img})"), &links);
            s.update(&b.id, None, Some(&d)).unwrap();
            (a, b)
        };
        let out = run(&store, &server).unwrap();
        assert_eq!(out.conflicts, 0);
        assert_eq!(server.titles(), ["Source", "Target"]);
        // A second sync has nothing to send.
        run(&store, &server).unwrap();
        assert_eq!(server.files.borrow().len(), 1);

        let s = lock(&store);
        let (ra, rb) = (s.find(&a.id).unwrap(), s.find(&b.id).unwrap());
        assert!(!ra.dirty && !rb.dirty);
        let pushed = server.get(rb.remote_id.as_deref().unwrap()).unwrap().doc;
        assert_eq!(doc::link_ids(&pushed), [ra.remote_id.clone().unwrap()]);
        assert_eq!(doc::image_srcs(&pushed), ["/files/img-1"]);
        assert_eq!(server.files.borrow()[0], b"picture");
        // The doc here keeps local ids and the local image.
        assert_eq!(doc::link_ids(&rb.doc), std::slice::from_ref(&a.id));
        assert!(doc::image_srcs(&rb.doc)[0].starts_with("local:"));
        drop(s);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Syncs against a real Notes server: `SOROI_NOTES_TEST_URL` and `SOROI_NOTES_TEST_TOKEN`,
    /// then `cargo test -- --ignored`. It deletes the pages it makes. The uploaded image stays.
    #[test]
    #[ignore]
    fn live_sync_round_trip() {
        let (Ok(url), Ok(token)) = (std::env::var("SOROI_NOTES_TEST_URL"), std::env::var("SOROI_NOTES_TEST_TOKEN")) else {
            panic!("set SOROI_NOTES_TEST_URL and SOROI_NOTES_TEST_TOKEN");
        };
        let api = Api::new(&url, &token);
        let dir = std::env::temp_dir().join(format!("soroi-notes-live-{:x}", crate::account::random_u64()));
        let store = Mutex::new(Store::open(dir.clone()).unwrap());
        let tag = format!("{:x}", crate::account::random_u64() & 0xffffff);
        let (target, source) = {
            let mut s = lock(&store);
            let target = s.create(&format!("Sync target {tag}"));
            let source = s.create(&format!("Sync source {tag}"));
            let png = crate::demo::Demo::new()
                .file("/files/d0000000-0000-4000-8000-0000000000aa")
                .unwrap();
            let img = s.save_image(&png, "chart.png").unwrap();
            let links = Links::new(vec![(target.id.clone(), target.title.clone())]);
            let d = doc::from_markdown(&format!("See [[{}]]\n![]({img})", target.title), &links);
            s.update(&source.id, None, Some(&d)).unwrap();
            (target, source)
        };
        let out = run(&store, &api).expect("first sync");
        assert!(out.refused.is_empty(), "{:?}", out.refused);
        let (rt, rs) = {
            let s = lock(&store);
            (
                s.find(&target.id).unwrap().remote_id.clone().unwrap(),
                s.find(&source.id).unwrap().remote_id.clone().unwrap(),
            )
        };
        let pushed = api.get(&rs).expect("source on the server");
        assert_eq!(doc::link_ids(&pushed.doc), std::slice::from_ref(&rt));
        assert!(doc::image_srcs(&pushed.doc)[0].starts_with("/files/"));
        assert!(api.get(&rt).unwrap().backlinks.iter().any(|b| b.id == rs), "backlink on the server");

        // A web edit comes down. Second-precision timestamps on the server need a moment between edits.
        std::thread::sleep(Duration::from_millis(1100));
        api.update(&rt, Some(&format!("Renamed on the web {tag}")), None).unwrap();
        let out = run(&store, &api).expect("second sync");
        assert!(out.changed);
        assert_eq!(lock(&store).find(&target.id).unwrap().title, format!("Renamed on the web {tag}"));

        // A delete here goes up, a delete on the web comes down.
        lock(&store).remove(&source.id);
        api.remove(&rt).unwrap();
        run(&store, &api).expect("third sync");
        assert!(lock(&store).find(&target.id).is_none());
        let left = api.list().unwrap();
        assert!(!left.iter().any(|p| p.id == rs || p.id == rt));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn pulls_server_pages_and_keeps_both_sides_of_a_conflict() {
        let store = Mutex::new(Store::memory());
        let server = Fake::default();
        let web = server.create("From the web").unwrap();
        run(&store, &server).unwrap();
        assert_eq!(titles(&store), ["From the web"]);
        let local_id = lock(&store).pages[0].id.clone();
        assert_eq!(local_id, web.id);

        // Edited on the web only: the change comes down.
        server.web_edit(&web.id, "Renamed on the web");
        let out = run(&store, &server).unwrap();
        assert!(out.changed);
        assert_eq!(titles(&store), ["Renamed on the web"]);

        // Edited on both sides: the server wins the page, the local edit becomes a copy.
        lock(&store).update(&local_id, Some("Mine"), None).unwrap();
        server.web_edit(&web.id, "Theirs");
        let out = run(&store, &server).unwrap();
        assert_eq!(out.conflicts, 1);
        run(&store, &server).unwrap();
        assert_eq!(titles(&store), ["Mine (conflict copy)", "Theirs"]);
        assert_eq!(server.titles(), ["Mine (conflict copy)", "Theirs"]);
    }

    #[test]
    fn deletes_travel_both_ways() {
        let store = Mutex::new(Store::memory());
        let server = Fake::default();
        let one = lock(&store).create("One");
        lock(&store).create("Two");
        run(&store, &server).unwrap();
        assert_eq!(server.titles(), ["One", "Two"]);

        lock(&store).remove(&one.id);
        run(&store, &server).unwrap();
        assert_eq!(server.titles(), ["Two"]);
        assert!(lock(&store).deleted.is_empty());

        let two = server.pages.borrow()[0].0.clone();
        server.remove(&two).unwrap();
        run(&store, &server).unwrap();
        assert!(titles(&store).is_empty());
    }

    #[test]
    fn a_page_edited_here_and_deleted_on_the_server_comes_back() {
        let store = Mutex::new(Store::memory());
        let server = Fake::default();
        let p = lock(&store).create("Keep me");
        run(&store, &server).unwrap();
        let rid = lock(&store).find(&p.id).unwrap().remote_id.clone().unwrap();
        server.remove(&rid).unwrap();
        lock(&store).update(&p.id, Some("Keep me, edited"), None).unwrap();
        run(&store, &server).unwrap();
        assert_eq!(server.titles(), ["Keep me, edited"]);
    }

    #[test]
    fn another_account_gets_every_page_as_new() {
        let store = Mutex::new(Store::memory());
        lock(&store).claim("a");
        let server = Fake::default();
        lock(&store).create("Note");
        run(&store, &server).unwrap();
        lock(&store).claim("b");
        let other = Fake::default();
        run(&store, &other).unwrap();
        assert_eq!(other.titles(), ["Note"]);
    }
}
