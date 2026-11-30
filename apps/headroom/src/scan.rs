//! Walks a folder on worker threads and builds the tree on one builder thread.
//! The walk stays on the filesystem of the start folder, like `du -x`.

use std::collections::HashSet;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::tree::{Id, Kind, ROOT, Tree};

/// Counters the window shows while a scan runs.
#[derive(Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub dirs: AtomicU64,
    pub bytes: AtomicU64,
    pub current: Mutex<String>,
}

pub struct Scan {
    pub path: PathBuf,
    pub progress: Arc<Progress>,
    pub started: Instant,
    pub rx: Receiver<Result<Tree, String>>,
    cancel: Arc<AtomicBool>,
}

impl Scan {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Drop for Scan {
    fn drop(&mut self) {
        self.cancel();
    }
}

struct Entry {
    name: String,
    is_dir: bool,
    dev: u64,
    ino: u64,
    nlink: u64,
    bytes: u64,
    mtime: i64,
}

struct Batch {
    dir: Id,
    path: PathBuf,
    entries: Option<Vec<Entry>>,
}

/// Folders that wait for a worker. A stack, so the walk goes deep first and the queue stays short.
#[derive(Default)]
struct Queue {
    jobs: Mutex<(Vec<(Id, PathBuf)>, bool)>,
    ready: Condvar,
}

impl Queue {
    fn push(&self, id: Id, path: PathBuf) {
        if let Ok(mut q) = self.jobs.lock() {
            q.0.push((id, path));
        }
        self.ready.notify_one();
    }

    fn close(&self) {
        if let Ok(mut q) = self.jobs.lock() {
            q.1 = true;
        }
        self.ready.notify_all();
    }

    /// The next folder, or None when the scan is over.
    fn pop(&self) -> Option<(Id, PathBuf)> {
        let mut q = self.jobs.lock().ok()?;
        loop {
            if q.1 {
                return None;
            }
            if let Some(job) = q.0.pop() {
                return Some(job);
            }
            q = self.ready.wait(q).ok()?;
        }
    }
}

/// Starts a scan on its own threads. With `save`, a finished scan also goes to the cache.
pub fn start(path: PathBuf, ctx: egui::Context, save: bool) -> Scan {
    let progress = Arc::new(Progress::default());
    let cancel = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel();
    let (p, c, root) = (progress.clone(), cancel.clone(), path.clone());
    std::thread::Builder::new()
        .name("scan".into())
        .spawn(move || {
            let started = Instant::now();
            let out = build(root.clone(), &p, &c);
            if save && let Ok(tree) = &out {
                crate::cache::write(&root, &crate::cache::encode(tree, started.elapsed().as_secs_f64()));
            }
            if !c.load(Ordering::Relaxed) {
                let _ = tx.send(out);
                ctx.request_repaint();
            }
        })
        .expect("cannot start the scan thread");
    Scan { path, progress, started: Instant::now(), rx, cancel }
}

/// Scans without a window, for tests and `--print`.
pub fn run_now(path: PathBuf) -> Result<Tree, String> {
    build(path, &Progress::default(), &AtomicBool::new(false))
}

fn build(root: PathBuf, progress: &Progress, cancel: &AtomicBool) -> Result<Tree, String> {
    let meta = std::fs::symlink_metadata(&root).map_err(|e| format!("cannot read {}: {e}", root.display()))?;
    if !meta.is_dir() {
        return Err(format!("{} is not a folder", root.display()));
    }
    let root_dev = meta.dev();
    let mut tree = Tree::new(root.clone());
    tree.nodes[ROOT as usize].size = meta.blocks() * 512;
    tree.nodes[ROOT as usize].mtime = meta.mtime().clamp(0, u32::MAX as i64) as u32;

    let queue = Arc::new(Queue::default());
    let (tx, rx) = mpsc::channel::<Batch>();
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8);
    let mut handles = Vec::new();
    for i in 0..workers {
        let (queue, tx) = (queue.clone(), tx.clone());
        let h = std::thread::Builder::new().name(format!("scan-{i}")).spawn(move || work(&queue, &tx));
        handles.extend(h.ok());
    }
    drop(tx);
    if handles.is_empty() {
        return Err("cannot start scan workers".into());
    }

    queue.push(ROOT, root);
    let mut pending: u64 = 1;
    // A file with more than one link counts once, at its first path.
    let mut seen = HashSet::new();
    let mut last_label = Instant::now();
    while pending > 0 {
        if cancel.load(Ordering::Relaxed) {
            queue.close();
            return Err("cancelled".into());
        }
        let batch = match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(b) => b,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        pending -= 1;
        progress.dirs.fetch_add(1, Ordering::Relaxed);
        let Some(entries) = batch.entries else {
            tree.nodes[batch.dir as usize].kind = Kind::Denied;
            tree.denied += 1;
            continue;
        };
        let (mut files, mut bytes) = (0, 0);
        for e in entries {
            if e.is_dir {
                if e.dev != root_dev {
                    tree.add(batch.dir, &e.name, Kind::Mount, 0, e.mtime);
                    continue;
                }
                let id = tree.add(batch.dir, &e.name, Kind::Dir, e.bytes, e.mtime);
                queue.push(id, batch.path.join(&e.name));
                pending += 1;
            } else {
                let size = if e.nlink > 1 && !seen.insert((e.dev, e.ino)) { 0 } else { e.bytes };
                tree.add(batch.dir, &e.name, Kind::File, size, e.mtime);
                files += 1;
            }
            bytes += e.bytes;
        }
        progress.files.fetch_add(files, Ordering::Relaxed);
        progress.bytes.fetch_add(bytes, Ordering::Relaxed);
        if last_label.elapsed() > Duration::from_millis(80) {
            if let Ok(mut c) = progress.current.lock() {
                *c = batch.path.to_string_lossy().into_owned();
            }
            last_label = Instant::now();
        }
    }
    queue.close();
    for h in handles {
        let _ = h.join();
    }
    tree.finish();
    Ok(tree)
}

fn work(queue: &Queue, tx: &Sender<Batch>) {
    while let Some((dir, path)) = queue.pop() {
        let entries = read(&path);
        if tx.send(Batch { dir, path, entries }).is_err() {
            return;
        }
    }
}

/// Reads one folder. Entries that vanish or fail to stat while we read are skipped.
fn read(path: &std::path::Path) -> Option<Vec<Entry>> {
    let rd = std::fs::read_dir(path).ok()?;
    let mut out = Vec::new();
    for ent in rd.flatten() {
        let Ok(m) = ent.metadata() else { continue };
        out.push(Entry {
            name: ent.file_name().to_string_lossy().into_owned(),
            is_dir: m.is_dir(),
            dev: m.dev(),
            ino: m.ino(),
            nlink: m.nlink(),
            bytes: m.blocks() * 512,
            mtime: m.mtime(),
        });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("headroom-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn scans_files_and_counts_hard_links_once() {
        let root = tmp("links");
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::write(root.join("a/b/big"), vec![7u8; 256 * 1024]).unwrap();
        std::fs::write(root.join("a/small"), b"hi").unwrap();
        std::fs::hard_link(root.join("a/b/big"), root.join("twin")).unwrap();
        let t = run_now(root.clone()).unwrap();
        assert_eq!(t.root().files, 3);
        // The link the scan meets first gets the size. Either path can be first.
        let big = t.get(t.find("a/b/big").unwrap()).size;
        let twin = t.get(t.find("twin").unwrap()).size;
        assert!(big + twin >= 256 * 1024, "the file has {} bytes on disk", big + twin);
        assert!(big == 0 || twin == 0, "a hard link counts once");
        let sizes: Vec<u64> = t.children(ROOT).iter().map(|&c| t.get(c).size).collect();
        assert!(sizes.windows(2).all(|w| w[0] >= w[1]), "children sort largest first: {sizes:?}");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_file_is_not_a_scan_root() {
        let root = tmp("file");
        std::fs::write(root.join("f"), b"x").unwrap();
        assert!(run_now(root.join("f")).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }
}
