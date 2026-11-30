//! Search by name, and by text on request, over the whole system. One thread keeps the index, one answers queries from it.

pub mod index;
pub mod matcher;
pub mod text;
pub mod walk;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui;

use crate::fs::{Entry, Tab};
use index::{Base, Index};
use matcher::Query;
use text::{Line, Phrase, Resume};
use walk::Skip;

/// Rows shown. The status line has the full count.
pub const LIMIT: usize = 500;
/// Names shown when text is searched too, so the text matches are not far down.
const NAMES_WITH_TEXT: usize = 20;
/// How often new text matches show.
const BATCH: Duration = Duration::from_millis(120);
/// Text is read when typing stops for this long.
const TYPING: Duration = Duration::from_millis(250);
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
    /// Also looks for the text in the files.
    pub inside: bool,
}

#[derive(Default)]
pub struct Answer {
    pub seq: u64,
    /// Name matches, then the files that only match by their text.
    pub entries: Vec<Entry>,
    /// How many match by name.
    pub total: usize,
    /// How many of `entries` match by name.
    pub named: usize,
    pub took: Duration,
    /// The matching line by `Entry::name`.
    pub lines: HashMap<String, Line>,
    /// `None` when no text was asked for.
    pub reading: Option<Reading>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Reading {
    /// The text is too short to look for.
    pub short: bool,
    pub over: bool,
    /// Stopped at the limit.
    pub full: bool,
    pub done: usize,
    pub of: usize,
}

/// What the status line shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Status {
    pub entries: usize,
    /// The first full index is being made.
    pub building: bool,
    pub refreshing: bool,
}

/// What a text search found so far. It outlives a change of the index, unlike the rest of an answer.
struct TextPass {
    seq: u64,
    base: Arc<Base>,
    resume: Resume,
    read: usize,
    entries: Vec<Entry>,
    lines: HashMap<String, Line>,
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

    /// Drops the open question, so nothing reads the disk for a closed search.
    pub fn quiet(&self) {
        *lock(&self.shared.ask) = None;
        self.shared.seq.fetch_add(1, Relaxed);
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
    let mut pass: Option<TextPass> = None;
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
        let cancel = || s.seq.load(Relaxed) != seq || s.stop.load(Relaxed);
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
        let Some(found) = matcher::search(&ix, &q, set, if ask.inside { NAMES_WITH_TEXT } else { LIMIT }, threads, &cancel) else { continue };
        let took = began.elapsed();
        // The disk decides in the end: what is gone does not show.
        let mut entries = Vec::with_capacity(found.hits.len());
        for h in &found.hits {
            if cancel() {
                break;
            }
            entries.extend(result(&h.path));
        }
        if cancel() {
            continue;
        }
        let total = found.total - (found.hits.len() - entries.len());
        let phrase = if ask.inside { Phrase::new(&ask.text) } else { None };
        let send = |a: Answer| {
            let ok = tx.send(a).is_ok();
            s.ctx.request_repaint();
            ok
        };
        let names = entries;
        let Some(phrase) = phrase else {
            let reading = ask.inside.then_some(Reading { short: true, over: true, ..Default::default() });
            if !send(Answer { seq: ask_seq, named: names.len(), entries: names, total, took, reading, ..Default::default() }) {
                return;
            }
            continue;
        };
        let mut p = match pass.take().filter(|p| p.seq == ask_seq) {
            Some(p) => p,
            None => TextPass { seq: ask_seq, base: ix.base.clone(), resume: Resume::Start, read: 0, entries: Vec::new(), lines: HashMap::new() },
        };
        if !Arc::ptr_eq(&p.base, &ix.base) {
            (p.base, p.resume, p.read) = (ix.base.clone(), Resume::Start, 0);
        }
        let tell = |p: &TextPass, reading: Reading| {
            // A file that matches by name too keeps its place.
            let more = p.entries.iter().filter(|e| !names.iter().any(|n| n.name == e.name)).cloned();
            let entries = names.iter().cloned().chain(more).collect();
            send(Answer { seq: ask_seq, entries, total, named: names.len(), took: began.elapsed(), lines: p.lines.clone(), reading: Some(reading) })
        };
        if !tell(&p, Reading::default()) {
            return;
        }
        let typed = Instant::now();
        while !cancel() && (typed.elapsed() < TYPING || s.building.load(Relaxed)) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let noise = ask.scope == Scope::Here && ix.find_dir(&ask.here).is_some_and(|d| ix.flags(d) & index::NOISE != 0);
        let files = text::candidates(&ix, set, ask.kind, noise, p.resume, &cancel);
        if cancel() {
            pass = Some(p);
            continue;
        }
        let read = p.read;
        let limit = text::LIMIT.saturating_sub(p.entries.len());
        let done = read_texts(&ix, &files, &phrase, limit, threads, &cancel, |hits, mut reading| {
            for h in hits {
                let Some(e) = result(&h.path) else { continue };
                if p.lines.insert(e.name.clone(), h.line).is_none() {
                    p.entries.push(e);
                }
            }
            reading.done += read;
            reading.of += read;
            tell(&p, reading)
        });
        p.resume = text::resume_after(&files, done, threads, p.resume);
        p.read += done;
        pass = Some(p);
    }
}

/// Results come from many folders, so the whole path is the key that selection uses.
fn result(path: &Path) -> Option<Entry> {
    let mut e = Entry::from_path(path)?;
    e.name = path.to_string_lossy().into_owned();
    Some(e)
}

/// Reads `files` and gives what matches to `each` in batches, until `each` says no, `limit` match or all are read.
/// Returns how many were read.
fn read_texts(
    ix: &Index,
    files: &[text::Candidate],
    phrase: &Phrase,
    limit: usize,
    threads: usize,
    cancel: &(dyn Fn() -> bool + Sync),
    mut each: impl FnMut(Vec<text::Hit>, Reading) -> bool,
) -> usize {
    let (done, stop) = (AtomicUsize::new(0), AtomicBool::new(false));
    let (tx, rx) = mpsc::channel();
    let mut found = 0;
    std::thread::scope(|sc| {
        let halt = || stop.load(Relaxed) || cancel();
        let done = &done;
        sc.spawn(move || text::read_all(ix, files, phrase, threads, done, tx, &halt));
        let mut over = false;
        while !over && !cancel() {
            let tick = Instant::now();
            let mut hits = Vec::new();
            while tick.elapsed() < BATCH && found < limit && !cancel() {
                match rx.recv_timeout(BATCH.saturating_sub(tick.elapsed())) {
                    Ok(h) => {
                        hits.push(h);
                        found += 1;
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => break,
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        over = true;
                        break;
                    }
                }
            }
            let full = found >= limit;
            over |= full;
            if !each(hits, Reading { short: false, over, full, done: done.load(Relaxed), of: files.len() }) {
                break;
            }
        }
        stop.store(true, Relaxed);
    });
    // Threads that were stopped can have found more. Their files count as read.
    let rest: Vec<text::Hit> = rx.try_iter().take(limit.saturating_sub(found)).collect();
    let done = done.into_inner();
    if !rest.is_empty() {
        each(rest, Reading { done, of: files.len(), ..Default::default() });
    }
    done
}

/// Opens the index, or makes it, for use without a window. Prints the times on stderr.
fn open(place: &Place) -> Result<Index, String> {
    let stop = AtomicBool::new(false);
    let skip = (place.skip)();
    let began = Instant::now();
    let base = place.file.as_ref().and_then(|f| index::load(f, &place.root));
    let loaded = began.elapsed();
    Ok(match base.map(|b| Index::from_base(&place.root, b)) {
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
    })
}

/// `burrow --grep`: prints the files with the text, with the line, as they are found.
pub fn grep(place: &Place, text: &str) -> Result<(), String> {
    use std::io::Write;
    let phrase = Phrase::new(text).ok_or("the text needs two characters or more")?;
    let ix = open(place)?;
    let t = Instant::now();
    let files = text::candidates(&ix, None, Tab::All, false, Resume::Start, &|| false);
    eprintln!("{} files to read, picked in {:.1?}", files.len(), t.elapsed());
    let t = Instant::now();
    let mut out = std::io::stdout().lock();
    let mut last = Reading::default();
    read_texts(&ix, &files, &phrase, text::LIMIT, walk::threads(), &|| false, |hits, reading| {
        last = reading;
        hits.iter().all(|h| writeln!(out, "{}:{}: {}", h.path.display(), h.line.number, h.line.text).is_ok())
    });
    let end = if last.full { ", stopped at the limit" } else { "" };
    eprintln!("{} files read in {:.1?}{end}", last.done, t.elapsed());
    Ok(())
}

/// `burrow --find`: prints the best matches, and the times on stderr.
pub fn find(place: &Place, text: &str) -> Result<(), String> {
    let ix = open(place)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Asks for text and waits for the last answer.
    fn lines(e: &Engine, text: &str) -> Vec<(String, usize)> {
        let ask = Ask { text: text.into(), scope: Scope::Everywhere, here: "/".into(), kind: Tab::All, inside: true };
        let seq = e.ask(ask);
        let began = Instant::now();
        let mut last = Vec::new();
        while began.elapsed() < Duration::from_secs(10) {
            if let Some(a) = e.poll().filter(|a| a.seq == seq) {
                last = a.lines.iter().map(|(n, l)| (n.rsplit('/').next().unwrap().to_string(), l.number)).collect();
                last.sort();
                assert_eq!(a.entries.len(), a.named + a.lines.len());
                // A refresh that ends later brings the question up again.
                if e.ready() && a.reading.is_some_and(|r| r.over) && e.shared.seq.load(Relaxed) > seq {
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        last
    }

    #[test]
    fn finds_text_that_is_new_since_the_saved_index() {
        let dir = std::env::temp_dir().join(format!("burrow-engine-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("root");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("one.txt"), "a\nthe radiator\n").unwrap();
        let place = Place { root: root.clone(), home: root.clone(), file: Some(dir.join("index")), skip: Skip::none };
        let ctx = egui::Context::default();

        let e = Engine::start(&ctx, place.clone());
        assert_eq!(lines(&e, "Radiator"), vec![("one.txt".to_string(), 2)]);
        drop(e);

        std::fs::write(root.join("two.txt"), "radiator").unwrap();
        let e = Engine::start(&ctx, place);
        assert_eq!(lines(&e, "radiator"), vec![("one.txt".to_string(), 2), ("two.txt".to_string(), 1)]);
        drop(e);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
