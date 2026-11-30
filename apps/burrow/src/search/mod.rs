//! Search by name over the whole system. One thread keeps the index, one answers queries from it.

pub mod index;
pub mod matcher;
pub mod walk;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui;

use crate::fs::{Entry, Tab};
use index::Index;
use matcher::Query;
use walk::Skip;

/// Rows shown. The status line has the full count.
pub const LIMIT: usize = 500;
/// A saved index older than this is made again, so folders that are not checked one by one catch up.
const MAX_AGE: u64 = 7 * 24 * 3600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Everywhere,
    Home,
    Here,
}

impl Scope {
    pub const ALL: [Scope; 3] = [Scope::Everywhere, Scope::Home, Scope::Here];

    pub fn label(self) -> &'static str {
        match self {
            Scope::Everywhere => "Everywhere",
            Scope::Home => "Home",
            Scope::Here => "This folder",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Scope::Everywhere => "everywhere",
            Scope::Home => "home",
            Scope::Here => "here",
        }
    }

    pub fn from_key(s: &str) -> Option<Scope> {
        Scope::ALL.into_iter().find(|x| x.key() == s)
    }
}

/// Where the index is made from and kept.
#[derive(Clone)]
pub struct Place {
    pub root: PathBuf,
    pub home: PathBuf,
    /// `None` keeps it in memory only.
    pub file: Option<PathBuf>,
    pub skip: fn() -> Skip,
}

impl Place {
    pub fn system(home: &Path) -> Place {
        let file = dirs::cache_dir().map(|d| d.join("burrow").join("index"));
        Place { root: "/".into(), home: home.into(), file, skip: Skip::from_system }
    }

    pub fn only(home: &Path) -> Place {
        Place { root: home.into(), home: home.into(), file: None, skip: Skip::none }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub text: String,
    pub scope: Scope,
    pub here: PathBuf,
    pub kind: Tab,
}

pub struct Answer {
    pub seq: u64,
    pub entries: Vec<Entry>,
    pub total: usize,
    pub took: Duration,
}

/// What the status line shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Status {
    pub entries: usize,
    /// The first full index is being made.
    pub building: bool,
    pub refreshing: bool,
}

struct Shared {
    place: Place,
    index: Mutex<Option<Arc<Index>>>,
    /// The newest question. `seq` grows with each one and with each new index.
    ask: Mutex<Option<(u64, Ask)>>,
    wake: Condvar,
    seq: AtomicU64,
    stop: AtomicBool,
    working: AtomicBool,
    building: AtomicBool,
    refreshing: AtomicBool,
    progress: AtomicUsize,
    ctx: egui::Context,
}

pub struct Engine {
    shared: Arc<Shared>,
    rx: Receiver<Answer>,
    updated: Option<Instant>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Engine {
    pub fn start(ctx: &egui::Context, place: Place) -> Engine {
        let shared = Arc::new(Shared {
            place,
            index: Mutex::new(None),
            ask: Mutex::new(None),
            wake: Condvar::new(),
            seq: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            working: AtomicBool::new(false),
            building: AtomicBool::new(false),
            refreshing: AtomicBool::new(false),
            progress: AtomicUsize::new(0),
            ctx: ctx.clone(),
        });
        let (tx, rx) = mpsc::channel();
        let s = shared.clone();
        std::thread::Builder::new().name("search".into()).spawn(move || answer(&s, &tx)).expect("spawn search thread");
        let mut e = Engine { shared, rx, updated: None };
        e.update();
        e
    }

    /// Brings the index up to date in the background, unless it just was.
    pub fn update(&mut self) {
        if self.updated.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) || self.shared.working.swap(true, Relaxed) {
            return;
        }
        self.updated = Some(Instant::now());
        let s = self.shared.clone();
        std::thread::Builder::new()
            .name("index".into())
            .spawn(move || {
                update(&s);
                s.building.store(false, Relaxed);
                s.refreshing.store(false, Relaxed);
                s.working.store(false, Relaxed);
                s.ctx.request_repaint();
            })
            .expect("spawn index thread");
    }

    pub fn ask(&self, a: Ask) -> u64 {
        let mut slot = lock(&self.shared.ask);
        let seq = self.shared.seq.fetch_add(1, Relaxed) + 1;
        *slot = Some((seq, a));
        drop(slot);
        self.shared.wake.notify_all();
        seq
    }

    /// The newest answer, if one came since the last call.
    pub fn poll(&self) -> Option<Answer> {
        self.rx.try_iter().last()
    }

    pub fn status(&self) -> Status {
        let s = &self.shared;
        let building = s.building.load(Relaxed);
        let entries = if building { s.progress.load(Relaxed) } else { lock(&s.index).as_ref().map_or(0, |i| i.entries()) };
        Status { entries, building, refreshing: s.refreshing.load(Relaxed) }
    }

    pub fn ready(&self) -> bool {
        lock(&self.shared.index).is_some() && !self.shared.working.load(Relaxed)
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shared.stop.store(true, Relaxed);
        self.shared.wake.notify_all();
    }
}

fn publish(s: &Shared, ix: Index) {
    *lock(&s.index) = Some(Arc::new(ix));
    // The open question runs again on the new index.
    s.seq.fetch_add(1, Relaxed);
    s.wake.notify_all();
}

fn update(s: &Shared) {
    let place = &s.place;
    let skip = (place.skip)();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut base = lock(&s.index).as_ref().map(|i| i.base.clone());
    if base.is_none()
        && let Some(b) = place.file.as_ref().and_then(|f| index::load(f, &place.root))
    {
        let ix = Index::from_base(&place.root, b);
        base = Some(ix.base.clone());
        publish(s, ix);
    }
    if let Some(base) = base.filter(|b| now.saturating_sub(b.built) < MAX_AGE) {
        s.refreshing.store(true, Relaxed);
        if let Some(ix) = walk::refresh(&place.root, &place.home, &base, &skip, &s.stop) {
            publish(s, ix);
            return;
        }
        s.refreshing.store(false, Relaxed);
    }
    if s.stop.load(Relaxed) {
        return;
    }
    // An older full index answers better than the first part of a new one.
    let has_old = lock(&s.index).is_some();
    s.building.store(!has_old, Relaxed);
    s.refreshing.store(has_old, Relaxed);
    let partial = |ix: Index| {
        if !has_old {
            publish(s, ix);
        }
    };
    let Some(base) = walk::full(&place.root, &place.home, &skip, &s.stop, &s.progress, &partial) else { return };
    let base = match &place.file {
        // The mapped file replaces the copy in memory.
        Some(f) => match index::save(f, &place.root, &base) {
            Ok(()) => index::load(f, &place.root).unwrap_or(base),
            Err(e) => {
                eprintln!("burrow: cannot save the search index: {e}");
                base
            }
        },
        None => base,
    };
    publish(s, Index::from_base(&place.root, base));
    // SAFETY: plain libc call that gives freed memory back to the system.
    #[cfg(target_env = "gnu")]
    unsafe {
        libc::malloc_trim(0);
    }
}

/// Answers the newest question each time it or the index changes.
fn answer(s: &Shared, tx: &Sender<Answer>) {
    let threads = walk::threads();
    let mut done = 0;
    let mut scope: Option<(u64, PathBuf, Vec<bool>)> = None;
    let mut index_id = 0u64;
    let mut last: Option<Arc<Index>> = None;
    loop {
        let (seq, ask_seq, ask) = {
            let mut a = lock(&s.ask);
            loop {
                if s.stop.load(Relaxed) {
                    return;
                }
                let now = s.seq.load(Relaxed);
                if now != done
                    && let Some((n, q)) = a.as_ref()
                {
                    break (now, *n, q.clone());
                }
                a = s.wake.wait_timeout(a, Duration::from_millis(200)).unwrap_or_else(|e| e.into_inner()).0;
            }
        };
        done = seq;
        let Some(ix) = lock(&s.index).clone() else { continue };
        if last.as_ref().is_none_or(|l| !Arc::ptr_eq(l, &ix)) {
            last = Some(ix.clone());
            index_id += 1;
        }
        let began = Instant::now();
        let cancel = || s.seq.load(Relaxed) != seq;
        let below = match ask.scope {
            Scope::Everywhere => None,
            Scope::Home => Some(&s.place.home),
            Scope::Here => Some(&ask.here),
        };
        if let Some(dir) = below.filter(|d| **d != s.place.root)
            && scope.as_ref().is_none_or(|(id, d, _)| *id != index_id || d != dir)
        {
            // A folder that is not in the index has no entries in it.
            let set = ix.find_dir(dir).map_or_else(|| vec![false; ix.dir_count()], |d| matcher::scope_set(&ix, d));
            scope = Some((index_id, dir.clone(), set));
        }
        let set = below.filter(|d| **d != s.place.root).and(scope.as_ref()).map(|(_, _, v)| v.as_slice());
        let q = Query { words: matcher::words(&ask.text), kind: ask.kind };
        let Some(found) = matcher::search(&ix, &q, set, LIMIT, threads, &cancel) else { continue };
        let took = began.elapsed();
        // The disk decides in the end: what is gone does not show.
        let mut entries = Vec::with_capacity(found.hits.len());
        for h in &found.hits {
            if cancel() {
                break;
            }
            if let Some(mut e) = Entry::from_path(&h.path) {
                // Results come from many folders, so the whole path is the key that selection uses.
                e.name = h.path.to_string_lossy().into_owned();
                entries.push(e);
            }
        }
        if cancel() {
            continue;
        }
        let total = found.total - (found.hits.len() - entries.len());
        if tx.send(Answer { seq: ask_seq, entries, total, took }).is_err() {
            return;
        }
        s.ctx.request_repaint();
    }
}

/// `burrow --find`: prints the best matches, and the times on stderr.
pub fn find(place: &Place, text: &str) -> Result<(), String> {
    let stop = AtomicBool::new(false);
    let skip = (place.skip)();
    let began = Instant::now();
    let base = place.file.as_ref().and_then(|f| index::load(f, &place.root));
    let loaded = began.elapsed();
    let ix = match base.map(|b| Index::from_base(&place.root, b)) {
        Some(ix) => {
            let t = Instant::now();
            let ix = walk::refresh(&place.root, &place.home, &ix.base, &skip, &stop).unwrap_or(ix);
            eprintln!("opened in {loaded:.1?}, checked for changes in {:.1?} ({} new entries)", t.elapsed(), ix.delta.post.len());
            ix
        }
        None => {
            let base = walk::full(&place.root, &place.home, &skip, &stop, &AtomicUsize::new(0), &|_| {}).ok_or("stopped")?;
            let walked = began.elapsed();
            let base = match &place.file {
                Some(f) => {
                    index::save(f, &place.root, &base).map_err(|e| format!("cannot save the index: {e}"))?;
                    index::load(f, &place.root).unwrap_or(base)
                }
                None => base,
            };
            eprintln!("indexed in {walked:.1?}, saved in {:.1?}", began.elapsed() - walked);
            Index::from_base(&place.root, base)
        }
    };
    let t = Instant::now();
    let q = Query { words: matcher::words(text), kind: Tab::All };
    let found = matcher::search(&ix, &q, None, LIMIT, walk::threads(), &|| false).unwrap_or_default();
    eprintln!("{} of {} entries match, in {:.1?}", found.total, ix.entries(), t.elapsed());
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    for h in found.hits.iter().filter(|h| h.path.symlink_metadata().is_ok()) {
        // A closed pipe, as with `head`, ends the list.
        if writeln!(out, "{}", h.path.display()).is_err() {
            break;
        }
    }
    Ok(())
}
