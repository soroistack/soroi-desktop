//! Reads the disk into an index: a full parallel walk, or only the folders that changed since the saved one.

use std::collections::HashMap;
use std::hash::Hasher;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use rustc_hash::{FxHashMap, FxHashSet, FxHasher};

use super::index::{Arr, Base, DIR, Dirs, HIDDEN, HOME, Index, NOISE, Segment, depth, flags_with_depth, fold_into};

/// Folders that tools fill. They are found too, but rank lower and are read last.
const NOISE_NAMES: &[&str] = &[
    "node_modules", ".git", ".cache", "__pycache__", ".venv", "venv", ".next", ".nuxt", ".turbo", ".gradle", ".m2",
    ".rustup", ".cargo", ".npm", ".pnpm-store", "site-packages", "vendor", ".svn", ".hg", "CMakeFiles",
];

const SHARDS: usize = 64;
/// With more changes than this a new full index is better than a growing list of changes.
pub const MAX_DELTA: usize = 400_000;

pub fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8)
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the walk must not enter.
pub struct Skip(FxHashSet<PathBuf>);

impl Skip {
    /// Mounts of kernel, network and user-space file systems, and second mounts of a disk that is already there.
    pub fn from_system() -> Skip {
        let text = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
        let mut s = Skip::parse(&text);
        s.0.extend(["/proc", "/sys", "/dev", "/run", "/lost+found"].map(PathBuf::from));
        s
    }

    pub fn none() -> Skip {
        Skip(FxHashSet::default())
    }

    fn parse(mountinfo: &str) -> Skip {
        let disk = ["ext2", "ext3", "ext4", "btrfs", "xfs", "f2fs", "zfs", "bcachefs", "vfat", "exfat", "ntfs", "ntfs3", "fuseblk", "tmpfs", "jfs", "nilfs2", "reiserfs"];
        let mut seen: FxHashSet<(String, String)> = FxHashSet::default();
        let mut skip = FxHashSet::default();
        for line in mountinfo.lines() {
            let f: Vec<&str> = line.split(' ').collect();
            let Some(sep) = f.iter().position(|x| *x == "-") else { continue };
            let (Some(dev), Some(root), Some(at), Some(kind)) = (f.get(2), f.get(3), f.get(4), f.get(sep + 1)) else { continue };
            let at = PathBuf::from(at.replace("\\040", " ").replace("\\011", "\t").replace("\\134", "\\"));
            // The same tree mounted again would list every file twice.
            let again = !seen.insert((dev.to_string(), root.to_string()));
            if !disk.contains(kind) || (again && at != Path::new("/")) {
                skip.insert(at);
            }
        }
        Skip(skip)
    }

    fn has(&self, p: &Path) -> bool {
        self.0.contains(p)
    }
}

/// Gives each distinct name an ID. The ID holds the shard in its low bits until the index is packed.
struct Interner {
    shards: Vec<Mutex<FxHashMap<Box<[u8]>, u32>>>,
}

impl Interner {
    fn new() -> Interner {
        Interner { shards: (0..SHARDS).map(|_| Mutex::default()).collect() }
    }

    fn id(&self, name: &[u8]) -> u32 {
        let mut h = FxHasher::default();
        h.write(name);
        let shard = (h.finish() >> 40) as usize % SHARDS;
        let mut m = lock(&self.shards[shard]);
        if let Some(id) = m.get(name) {
            return *id;
        }
        let id = (m.len() * SHARDS + shard) as u32;
        m.insert(name.into(), id);
        id
    }
}

#[derive(Default)]
struct Out {
    /// (name, holding folder or that with DIR)
    entries: Vec<(u32, u32)>,
    /// (ID, parent, name, flags)
    dirs: Vec<(u32, u32, u32, u8)>,
    mtimes: Vec<(u32, u64)>,
}

struct Job {
    id: u32,
    path: PathBuf,
    flags: u8,
}

#[derive(Default)]
struct Queue {
    now: Vec<Job>,
    /// Noise folders wait until everything else is read.
    later: Vec<Job>,
    /// Workers that hold jobs.
    active: usize,
    second_pass: bool,
}

struct Walk<'a> {
    home: PathBuf,
    skip: &'a Skip,
    names: Interner,
    next_id: AtomicU32,
    queue: Mutex<Queue>,
    wake: Condvar,
    outs: Vec<Mutex<Out>>,
    seen: AtomicUsize,
    stop: &'a AtomicBool,
}

fn mtime_ns(m: &std::fs::Metadata) -> u64 {
    (m.mtime().max(0) as u64) * 1_000_000_000 + m.mtime_nsec().max(0) as u64
}

impl<'a> Walk<'a> {
    fn new(home: &Path, skip: &'a Skip, first_id: u32, stop: &'a AtomicBool) -> Walk<'a> {
        Walk {
            home: home.to_path_buf(),
            skip,
            names: Interner::new(),
            next_id: AtomicU32::new(first_id),
            queue: Mutex::default(),
            wake: Condvar::new(),
            outs: (0..threads()).map(|_| Mutex::default()).collect(),
            seen: AtomicUsize::new(0),
            stop,
        }
    }

    fn child_flags(&self, parent: u8, name: &[u8], path: &Path) -> u8 {
        let mut f = parent & (NOISE | HIDDEN | HOME);
        // Go keeps downloaded modules in folders like `tools@v0.34.0`.
        if NOISE_NAMES.iter().any(|n| n.as_bytes() == name) || name.windows(2).any(|w| w == b"@v") {
            f |= NOISE;
        }
        if name.first() == Some(&b'.') {
            f |= HIDDEN;
        }
        // The folders above home are hidden or noise for nobody, so home starts clean.
        if path == self.home {
            f = HOME;
        }
        flags_with_depth(f, depth(parent) + 1)
    }

    /// Reads one folder. New subfolders get an ID and come back as jobs, except those `known` already has.
    fn read(&self, job: &Job, known: Option<&FxHashMap<(u32, u32), u32>>, out: &Mutex<Out>, jobs: &mut Vec<Job>) {
        let Ok(meta) = std::fs::symlink_metadata(&job.path) else { return };
        let Ok(rd) = std::fs::read_dir(&job.path) else {
            lock(out).mtimes.push((job.id, mtime_ns(&meta)));
            return;
        };
        let mut entries = Vec::new();
        let mut dirs = Vec::new();
        let mut cache_tag = false;
        let first = jobs.len();
        for e in rd.flatten() {
            let name = e.file_name();
            let bytes = name.as_bytes();
            let id = self.names.id(bytes);
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
            if !is_dir {
                cache_tag |= bytes == b"CACHEDIR.TAG";
                entries.push((id, job.id));
                continue;
            }
            entries.push((id, job.id | DIR));
            if known.is_some_and(|k| k.contains_key(&(job.id, id))) {
                continue;
            }
            let path = e.path();
            if self.skip.has(&path) || bytes == b".snapshots" {
                continue;
            }
            let flags = self.child_flags(job.flags, bytes, &path);
            let dir = self.next_id.fetch_add(1, Relaxed);
            dirs.push((dir, job.id, id, flags));
            jobs.push(Job { id: dir, path, flags });
        }
        // A cache folder, like cargo's `target`, marks itself with this file.
        if cache_tag {
            for (j, d) in jobs[first..].iter_mut().zip(&mut dirs) {
                j.flags |= NOISE;
                d.3 |= NOISE;
            }
        }
        self.seen.fetch_add(entries.len(), Relaxed);
        let mut o = lock(out);
        o.entries.append(&mut entries);
        o.dirs.append(&mut dirs);
        o.mtimes.push((job.id, mtime_ns(&meta)));
    }

    fn worker(&self, n: usize, on_first_pass: &(dyn Fn() + Sync)) {
        be_nice();
        let mut mine: Vec<Job> = Vec::new();
        loop {
            if mine.is_empty() {
                let mut q = lock(&self.queue);
                loop {
                    if self.stop.load(Relaxed) {
                        return;
                    }
                    if !q.now.is_empty() {
                        let from = q.now.len() - q.now.len().div_ceil(4).min(64);
                        mine.extend(q.now.drain(from..));
                        q.active += 1;
                        break;
                    }
                    if q.active == 0 {
                        if !q.second_pass {
                            q.second_pass = true;
                            q.now = std::mem::take(&mut q.later);
                            if !q.now.is_empty() {
                                drop(q);
                                on_first_pass();
                                q = lock(&self.queue);
                                self.wake.notify_all();
                                continue;
                            }
                        }
                        self.wake.notify_all();
                        return;
                    }
                    q = self.wake.wait_timeout(q, Duration::from_millis(50)).unwrap_or_else(|e| e.into_inner()).0;
                }
            }
            let mut later = Vec::new();
            let mut rounds = 0;
            while let Some(job) = mine.pop() {
                if self.stop.load(Relaxed) {
                    break;
                }
                let before = mine.len();
                self.read(&job, None, &self.outs[n], &mut mine);
                if job.flags & NOISE == 0 {
                    let mut i = before;
                    while i < mine.len() {
                        if mine[i].flags & NOISE != 0 {
                            later.push(mine.swap_remove(i));
                        } else {
                            i += 1;
                        }
                    }
                }
                rounds += 1;
                if mine.len() > 128 || (rounds % 16 == 0 && mine.len() > 1) {
                    let mut q = lock(&self.queue);
                    if q.now.len() < 64 {
                        let half = mine.len() / 2;
                        q.now.extend(mine.drain(..half));
                        self.wake.notify_all();
                    }
                }
            }
            let mut q = lock(&self.queue);
            q.later.append(&mut later);
            q.active -= 1;
            self.wake.notify_all();
        }
    }

    fn run(&self, on_first_pass: &(dyn Fn() + Sync)) {
        std::thread::scope(|s| {
            for n in 0..self.outs.len() {
                s.spawn(move || self.worker(n, on_first_pass));
            }
        });
    }

    /// Packs what is read so far. Holds every lock at once, so no folder is in it without its parent.
    fn pack(&self, dirs_from: u32) -> (Segment, Dirs) {
        let outs: Vec<MutexGuard<Out>> = self.outs.iter().map(lock).collect();
        let shards: Vec<_> = self.names.shards.iter().map(lock).collect();
        let mut first = vec![0u32; SHARDS + 1];
        for (i, s) in shards.iter().enumerate() {
            first[i + 1] = first[i] + s.len() as u32;
        }
        let names = first[SHARDS] as usize;
        let real = |id: u32| (first[id as usize % SHARDS] + id / SHARDS as u32) as usize;

        let total: usize = shards.iter().flat_map(|s| s.keys()).map(|k| k.len() + 1).sum();
        let mut lower = Vec::with_capacity(total);
        let mut upper = vec![0u64; total.div_ceil(64)];
        let mut off = Vec::with_capacity(names + 1);
        for s in &shards {
            let mut by_id: Vec<&[u8]> = vec![&[]; s.len()];
            for (k, id) in s.iter() {
                by_id[*id as usize / SHARDS] = k;
            }
            for k in by_id {
                off.push(lower.len() as u32);
                fold_into(k, &mut lower, |i| upper[i / 64] |= 1 << (i % 64));
                lower.push(b'/');
            }
        }
        off.push(lower.len() as u32);

        let mut post_off = vec![0u32; names + 1];
        for (n, _) in outs.iter().flat_map(|o| &o.entries) {
            post_off[real(*n) + 1] += 1;
        }
        for i in 0..names {
            post_off[i + 1] += post_off[i];
        }
        let mut post = vec![0u32; post_off[names] as usize];
        let mut next = post_off.clone();
        for (n, p) in outs.iter().flat_map(|o| &o.entries) {
            let slot = &mut next[real(*n)];
            post[*slot as usize] = *p;
            *slot += 1;
        }

        let count = (self.next_id.load(Relaxed) - dirs_from) as usize;
        let (mut parent, mut name, mut flags, mut mtime) = (vec![0; count], vec![0; count], vec![0; count], vec![0; count]);
        for &(id, p, n, f) in outs.iter().flat_map(|o| &o.dirs) {
            let i = (id - dirs_from) as usize;
            (parent[i], name[i], flags[i]) = (p, real(n) as u32, f);
        }
        for &(id, m) in outs.iter().flat_map(|o| &o.mtimes) {
            if id >= dirs_from {
                mtime[(id - dirs_from) as usize] = m;
            }
        }
        let seg = Segment { lower: Arr::Own(lower), upper: Arr::Own(upper), off: Arr::Own(off), post_off: Arr::Own(post_off), post: Arr::Own(post) };
        let dirs = Dirs { parent: Arr::Own(parent), name: Arr::Own(name), mtime: Arr::Own(mtime), flags: Arr::Own(flags) };
        (seg, dirs)
    }
}

/// Indexing must not slow down what the user does.
fn be_nice() {
    // SAFETY: plain system call. 0 is the calling thread on Linux.
    unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, 10) };
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Walks everything under `root`. `partial` gets an early index without noise folders, and `progress` the entry count.
pub fn full(root: &Path, home: &Path, skip: &Skip, stop: &AtomicBool, progress: &AtomicUsize, partial: &(dyn Fn(Index) + Sync)) -> Option<Base> {
    let w = Walk::new(home, skip, 1, stop);
    let root_name = w.names.id(b"");
    let root_flags = if root == home { HOME } else { 0 };
    lock(&w.outs[0]).dirs.push((0, 0, root_name, root_flags));
    lock(&w.queue).now.push(Job { id: 0, path: root.to_path_buf(), flags: root_flags });
    let publish = || {
        let (names, dirs) = w.pack(0);
        partial(Index::from_base(root, Base { names, dirs, built: now() }));
    };
    let done = AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            // The first results show while the walk still runs.
            let mut tick = 0u32;
            while !done.load(Relaxed) {
                std::thread::sleep(Duration::from_millis(100));
                progress.store(w.seen.load(Relaxed), Relaxed);
                tick += 1;
                if matches!(tick, 8 | 25) && !done.load(Relaxed) && !lock(&w.queue).second_pass {
                    publish();
                }
            }
        });
        w.run(&publish);
        done.store(true, Relaxed);
    });
    if stop.load(Relaxed) {
        return None;
    }
    let (names, dirs) = w.pack(0);
    Some(Base { names, dirs, built: now() })
}

/// Checks the saved folders against the disk and reads the changed ones. Noise folders are only checked at their top.
/// `None` means a full walk is better.
pub fn refresh(root: &Path, home: &Path, base: &Arc<Base>, skip: &Skip, stop: &AtomicBool) -> Option<Index> {
    let mut index = Index {
        root: root.to_path_buf(),
        base: base.clone(),
        delta: Segment::default(),
        delta_dirs: Dirs::default(),
        stale: vec![0; base.dirs.len().div_ceil(64)],
    };
    let n = base.dirs.len();
    let checked: Vec<u32> = (0..n as u32)
        .filter(|&i| base.dirs.flags[i as usize] & NOISE == 0 || base.dirs.flags[base.dirs.parent[i as usize] as usize] & NOISE == 0)
        .collect();
    let at = AtomicUsize::new(0);
    let (changed, gone) = (Mutex::new(Vec::new()), Mutex::new(Vec::new()));
    std::thread::scope(|s| {
        for _ in 0..threads() {
            s.spawn(|| {
                be_nice();
                let (mut c, mut g) = (Vec::new(), Vec::new());
                loop {
                    let from = at.fetch_add(512, Relaxed);
                    let Some(chunk) = checked.get(from..(from + 512).min(checked.len())).filter(|c| !c.is_empty()) else { break };
                    if stop.load(Relaxed) {
                        break;
                    }
                    for &id in chunk {
                        let path = index.dir_path(id);
                        match std::fs::symlink_metadata(&path) {
                            Ok(m) if m.is_dir() => {
                                if mtime_ns(&m) != base.dirs.mtime[id as usize] && !skip.has(&path) {
                                    c.push(id);
                                }
                            }
                            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {}
                            _ => g.push(id),
                        }
                    }
                }
                lock(&changed).append(&mut c);
                lock(&gone).append(&mut g);
            });
        }
    });
    if stop.load(Relaxed) {
        return None;
    }
    let (changed, gone) = (changed.into_inner().ok()?, gone.into_inner().ok()?);
    let mut stale = vec![0u64; n.div_ceil(64)];
    let mark = |stale: &mut Vec<u64>, id: u32| stale[id as usize / 64] |= 1 << (id % 64);
    let is = |stale: &[u64], id: u32| stale[id as usize / 64] >> (id % 64) & 1 == 1;
    gone.iter().for_each(|&id| mark(&mut stale, id));
    // Noise folders are not checked, so a removed parent removes them here. Parents come first.
    for id in 1..n as u32 {
        if base.dirs.flags[id as usize] & NOISE != 0 && is(&stale, base.dirs.parent[id as usize]) {
            mark(&mut stale, id);
        }
    }
    let dead = stale.clone();
    let mut reread = vec![0u64; n.div_ceil(64)];
    for &id in &changed {
        mark(&mut reread, id);
        mark(&mut stale, id);
    }

    let w = Walk::new(home, skip, n as u32, stop);
    // Subfolders that a changed folder already had keep their ID.
    let mut known: FxHashMap<(u32, u32), u32> = HashMap::with_capacity_and_hasher(changed.len(), Default::default());
    for id in 1..n as u32 {
        let p = base.dirs.parent[id as usize];
        if is(&reread, p) && !is(&dead, id) {
            known.insert((p, w.names.id(&base.names.name(base.dirs.name[id as usize] as usize))), id);
        }
    }
    let at = AtomicUsize::new(0);
    let fresh = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for o in &w.outs {
            let (w, index, known, at, changed, fresh) = (&w, &index, &known, &at, &changed, &fresh);
            s.spawn(move || {
                be_nice();
                let mut jobs = Vec::new();
                while let Some(&id) = changed.get(at.fetch_add(1, Relaxed)) {
                    if stop.load(Relaxed) || w.seen.load(Relaxed) > MAX_DELTA {
                        break;
                    }
                    let job = Job { id, path: index.dir_path(id), flags: index.flags(id) };
                    w.read(&job, Some(known), o, &mut jobs);
                }
                lock(fresh).append(&mut jobs);
            });
        }
    });
    lock(&w.queue).now = fresh.into_inner().ok()?;
    let too_many = || w.seen.load(Relaxed) > MAX_DELTA;
    if !too_many() {
        w.run(&|| {});
    }
    if stop.load(Relaxed) || too_many() {
        return None;
    }
    (index.delta, index.delta_dirs) = w.pack(n as u32);
    index.stale = stale;
    Some(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_virtual_network_and_repeated_mounts() {
        let s = Skip::parse(
            "32 2 259:2 / / rw shared:1 - ext4 /dev/nvme0n1p2 rw\n\
             27 32 0:25 / /sys rw shared:6 - sysfs sys rw\n\
             40 32 259:2 / /mnt/again rw - ext4 /dev/nvme0n1p2 rw\n\
             59 32 0:46 / /tmp rw shared:141 - tmpfs tmpfs rw\n\
             60 32 0:50 / /mnt/my\\040nas rw - nfs4 nas:/ rw\n\
             ",
        );
        for p in ["/sys", "/mnt/again", "/mnt/my nas"] {
            assert!(s.has(Path::new(p)), "{p}");
        }
        assert!(!s.has(Path::new("/")) && !s.has(Path::new("/tmp")));
    }
}
