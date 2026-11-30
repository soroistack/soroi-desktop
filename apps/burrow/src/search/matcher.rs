//! Finds and ranks the entries that match a query.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use memchr::memmem::Finder;

use super::index::{DIR, HIDDEN, HOME, Index, NOISE, Segment, depth, fold};
use crate::fs::{Kind, Tab};

const EXACT: i32 = 1000;
const STEM: i32 = 900;
const PREFIX: i32 = 700;
const WORD: i32 = 500;
const INSIDE: i32 = 300;
/// A word that only the path has.
const PATH: i32 = 150;

const CHUNK: usize = 16 * 1024;
const MAX_WORDS: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub struct Query {
    /// Case-folded.
    pub words: Vec<Vec<u8>>,
    pub kind: Tab,
}

/// Splits at spaces and slashes. Every word must match, in the name or in the path.
pub fn words(text: &str) -> Vec<Vec<u8>> {
    let mut w: Vec<Vec<u8>> =
        text.split(|c: char| c.is_whitespace() || c == '/').filter(|s| !s.is_empty()).map(|s| fold(s.as_bytes())).collect();
    w.truncate(MAX_WORDS);
    w
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub path: PathBuf,
    pub score: i32,
}

#[derive(Debug, Default, PartialEq)]
pub struct Found {
    /// Best first.
    pub hits: Vec<Hit>,
    /// How many match, also the ones past the limit.
    pub total: usize,
}

/// How well `word` fits this name, from its first place and, if that is mid-word, from later ones.
fn points(seg: &Segment, start: usize, name: &[u8], word: &[u8], first: usize) -> i32 {
    if first == 0 {
        if name.len() == word.len() {
            return EXACT;
        }
        if name[word.len()] == b'.' && !name[word.len() + 1..].contains(&b'.') {
            return STEM;
        }
        return PREFIX;
    }
    let word_start = |i: usize| {
        let before = name[i - 1];
        (before.is_ascii() && !before.is_ascii_alphanumeric()) || (seg.is_upper(start + i) && !seg.is_upper(start + i - 1))
    };
    // A dot file counts like its name without the dot.
    if first == 1 && name[0] == b'.' && name.len() == word.len() + 1 {
        return STEM;
    }
    let starts = (first..=name.len() - word.len()).any(|i| name[i..].starts_with(word) && word_start(i));
    if starts { WORD } else { INSIDE }
}

struct NameHits {
    /// One bit per word that the name has.
    mask: Vec<u8>,
    points: Vec<u16>,
}

fn match_names(seg: &Segment, words: &[Vec<u8>], threads: usize, cancel: &(dyn Fn() -> bool + Sync)) -> NameHits {
    let n = seg.names();
    let mut h = NameHits { mask: vec![0; n], points: vec![0; n] };
    let finders: Vec<Finder> = words.iter().map(Finder::new).collect();
    let per = n.div_ceil(threads).max(1);
    std::thread::scope(|s| {
        for (t, (mask, pts)) in h.mask.chunks_mut(per).zip(h.points.chunks_mut(per)).enumerate() {
            let finders = &finders;
            s.spawn(move || {
                let from = t * per;
                let hay_start = seg.off[from] as usize;
                let hay = &seg.lower[hay_start..seg.off[from + mask.len()] as usize];
                for (w, f) in finders.iter().enumerate() {
                    let (mut at, mut i) = (0, from);
                    while let Some(hit) = f.find(&hay[at..]) {
                        let abs = hay_start + at + hit;
                        i = name_at(&seg.off, i, abs);
                        let (start, end) = (seg.off[i] as usize, seg.off[i + 1] as usize);
                        let p = points(seg, start, &seg.lower[start..end - 1], &words[w], abs - start);
                        mask[i - from] |= 1 << w;
                        pts[i - from] += p as u16;
                        at = end - hay_start;
                        if i % 4096 == 0 && cancel() {
                            return;
                        }
                    }
                }
            });
        }
    });
    h
}

/// The name that holds byte `at`, searching on from name `i` in growing steps.
fn name_at(off: &[u32], i: usize, at: usize) -> usize {
    let mut step = 1;
    let mut lo = i;
    while lo + step < off.len() && off[lo + step] as usize <= at {
        lo += step;
        step *= 2;
    }
    let hi = (lo + step).min(off.len());
    lo + off[lo..hi].partition_point(|&o| o as usize <= at) - 1
}

/// Folders that are `scope` or below it. A parent comes before its children, so one pass is enough.
pub fn scope_set(ix: &Index, scope: u32) -> Vec<bool> {
    let mut inside = vec![false; ix.dir_count()];
    inside[scope as usize] = true;
    let base = ix.base.dirs.len();
    for (from, dirs) in [(0, &ix.base.dirs), (base, &ix.delta_dirs)] {
        for (i, &p) in dirs.parent.iter().enumerate() {
            if from + i != 0 && inside[p as usize] {
                inside[from + i] = true;
            }
        }
    }
    inside
}

/// The words that the path of each folder has, its own name included.
fn path_masks(ix: &Index, base: &NameHits, delta: &NameHits) -> Vec<u8> {
    let mut m = Vec::with_capacity(ix.dir_count());
    for (dirs, hits) in [(&ix.base.dirs, base), (&ix.delta_dirs, delta)] {
        for (&p, &n) in dirs.parent.iter().zip(dirs.name.iter()) {
            let above = m.get(p as usize).copied().unwrap_or(0);
            m.push(above | hits.mask.get(n as usize).copied().unwrap_or(0));
        }
    }
    m
}

pub fn place_score(flags: u8, is_dir: bool, name_len: usize) -> i32 {
    let mut s = -4 * depth(flags) as i32 - name_len.min(60) as i32;
    if flags & NOISE != 0 {
        s -= 450;
    }
    if flags & HIDDEN != 0 {
        s -= 90;
    }
    if flags & HOME == 0 {
        s -= 120;
    }
    if is_dir {
        s += 30;
    }
    s
}

/// `None` when `cancel` says a newer query waits.
pub fn search(ix: &Index, q: &Query, scope: Option<&[bool]>, limit: usize, threads: usize, cancel: &(dyn Fn() -> bool + Sync)) -> Option<Found> {
    if q.words.is_empty() {
        return Some(Found::default());
    }
    let all = ((1u16 << q.words.len()) - 1) as u8;
    let base = &ix.base.names;
    let hits = [match_names(base, &q.words, threads, cancel), match_names(&ix.delta, &q.words, threads, cancel)];
    if cancel() {
        return None;
    }
    let paths = if q.words.len() > 1 { path_masks(ix, &hits[0], &hits[1]) } else { Vec::new() };

    type Key = (i32, Reverse<u32>, Reverse<u32>);
    let mut best: Vec<(Key, usize)> = Vec::new();
    let mut total = 0;
    for (s, seg) in [base, &ix.delta].into_iter().enumerate() {
        let next = AtomicUsize::new(0);
        let names = &hits[s];
        let n = seg.names();
        let found = std::thread::scope(|sc| {
            let workers: Vec<_> = (0..threads)
                .map(|_| {
                    let (next, paths) = (&next, &paths);
                    sc.spawn(move || {
                        // The smallest of the best ones is on top, ready to leave.
                        let mut heap: BinaryHeap<Reverse<Key>> = BinaryHeap::with_capacity(limit + 1);
                        let mut count = 0;
                        loop {
                            let from = next.fetch_add(CHUNK, Relaxed);
                            if from >= n || cancel() {
                                break;
                            }
                            for i in from..(from + CHUNK).min(n) {
                                let mask = names.mask[i];
                                if mask == 0 {
                                    continue;
                                }
                                let name_len = seg.folded(i).len();
                                let kind_ok = q.kind == Tab::All || q.kind == Tab::Folders || kind_shows(q.kind, seg.folded(i));
                                if !kind_ok {
                                    continue;
                                }
                                for &p in &seg.post[seg.post_off[i] as usize..seg.post_off[i + 1] as usize] {
                                    let (parent, is_dir) = (p & !DIR, p & DIR != 0);
                                    if (s == 0 && ix.is_stale(parent)) || scope.is_some_and(|set| !set[parent as usize]) {
                                        continue;
                                    }
                                    if (q.kind == Tab::Folders && !is_dir) || (is_dir && !matches!(q.kind, Tab::All | Tab::Folders)) {
                                        continue;
                                    }
                                    let mut pts = names.points[i] as i32;
                                    if mask != all {
                                        if mask | paths.get(parent as usize).copied().unwrap_or(0) != all {
                                            continue;
                                        }
                                        pts += PATH * (all & !mask).count_ones() as i32;
                                    }
                                    count += 1;
                                    let mut flags = ix.flags(parent);
                                    // The name itself can be the hidden one.
                                    if seg.lower[seg.off[i] as usize] == b'.' {
                                        flags |= HIDDEN;
                                    }
                                    let score = pts / q.words.len() as i32 + place_score(flags, is_dir, name_len);
                                    let key = (score, Reverse(i as u32), Reverse(parent));
                                    if heap.len() < limit {
                                        heap.push(Reverse(key));
                                    } else if heap.peek().is_some_and(|w| w.0 < key) {
                                        heap.pop();
                                        heap.push(Reverse(key));
                                    }
                                }
                            }
                        }
                        (heap, count)
                    })
                })
                .collect();
            workers.into_iter().filter_map(|w| w.join().ok()).collect::<Vec<_>>()
        });
        for (heap, count) in found {
            total += count;
            best.extend(heap.into_iter().map(|Reverse(k)| (k, s)));
        }
    }
    if cancel() {
        return None;
    }
    best.sort_by_key(|b| Reverse(b.0));
    best.truncate(limit);
    let mut hits: Vec<Hit> = best
        .into_iter()
        .map(|((score, Reverse(name), Reverse(parent)), s)| {
            let seg = if s == 0 { base } else { &ix.delta };
            let path = ix.dir_path(parent).join(OsString::from_vec(seg.name(name as usize)));
            Hit { path, score }
        })
        .collect();
    hits.sort_by(|a, b| b.score.cmp(&a.score).then_with(|| a.path.cmp(&b.path)));
    Some(Found { hits, total })
}

pub fn kind_shows(tab: Tab, name: &[u8]) -> bool {
    let kind = Kind::from_name(&String::from_utf8_lossy(name), false);
    tab.shows_kind(kind)
}

#[cfg(test)]
mod tests {
    use super::super::walk::{Skip, full, refresh};
    use super::*;
    use std::fs;
    use std::path::Path;
    use std::sync::atomic::AtomicBool;

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str, files: &[&str]) -> Temp {
            let d = std::env::temp_dir().join(format!("burrow-search-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            for f in files {
                let p = d.join(f);
                fs::create_dir_all(p.parent().unwrap()).unwrap();
                fs::write(&p, "").unwrap();
            }
            Temp(d)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn index(root: &Path) -> Index {
        let base = full(root, root, &Skip::none(), &AtomicBool::new(false), &AtomicUsize::new(0), &|_| {}).unwrap();
        Index::from_base(root, base)
    }

    fn run(ix: &Index, text: &str, scope: Option<u32>, kind: Tab) -> (Vec<String>, usize) {
        let q = Query { words: words(text), kind };
        let set = scope.map(|s| scope_set(ix, s));
        let f = search(ix, &q, set.as_deref(), 100, 3, &|| false).unwrap();
        (f.hits.iter().map(|h| h.path.strip_prefix(&ix.root).unwrap().display().to_string()).collect(), f.total)
    }

    fn all(ix: &Index, text: &str) -> Vec<String> {
        run(ix, text, None, Tab::All).0
    }

    #[test]
    fn ranks_by_how_the_name_fits() {
        let t = Temp::new("rank", &["a/report", "a/report.pdf", "a/reports-2026.pdf", "a/old-report-x.pdf", "a/myreporting.txt", "node_modules/report"]);
        let ix = index(&t.0);
        assert_eq!(
            all(&ix, "Report"),
            vec!["a/report", "a/report.pdf", "a/reports-2026.pdf", "node_modules/report", "a/old-report-x.pdf", "a/myreporting.txt"]
        );
    }

    #[test]
    fn noise_and_hidden_rank_lower_but_stay() {
        let t = Temp::new("noise", &["src/main.rs", ".hid/main.rs", "node_modules/x/main.rs", "t/CACHEDIR.TAG", "t/debug/main.rs"]);
        let got = all(&index(&t.0), "main.rs");
        assert_eq!(got[..2], ["src/main.rs", ".hid/main.rs"]);
        assert_eq!(got.len(), 4);
        assert!(got[2..].contains(&"t/debug/main.rs".to_string()));
    }

    #[test]
    fn every_word_must_match_the_name_or_the_path() {
        let t = Temp::new("words", &["apps/burrow/src/main.rs", "apps/tidings/src/main.rs", "apps/burrow/Cargo.toml"]);
        let ix = index(&t.0);
        assert_eq!(all(&ix, "burrow main"), vec!["apps/burrow/src/main.rs"]);
        assert_eq!(all(&ix, "burrow/src"), vec!["apps/burrow/src"]);
        assert_eq!(all(&ix, "main nothing"), Vec::<String>::new());
        assert!(all(&ix, "  ").is_empty());
    }

    #[test]
    fn scope_kind_and_folders() {
        let t = Temp::new("scope", &["a/cat.png", "a/cat.txt", "b/cat.png", "b/cats/x"]);
        let ix = index(&t.0);
        let b = ix.find_dir(&t.0.join("b")).unwrap();
        assert_eq!(ix.find_dir(&t.0.join("missing")), None);
        assert_eq!(run(&ix, "cat", Some(b), Tab::All).1, 2);
        assert_eq!(run(&ix, "cat", None, Tab::Images).1, 2);
        assert_eq!(run(&ix, "cat", None, Tab::Folders).0, vec!["b/cats"]);
    }

    #[test]
    fn finds_accents_in_any_case_and_word_starts() {
        let t = Temp::new("accents", &["Õhtu PLAAN.txt", "myOpenFile.rs", "reopen.rs"]);
        let ix = index(&t.0);
        assert_eq!(all(&ix, "õhtu plaan"), vec!["Õhtu PLAAN.txt"]);
        assert_eq!(all(&ix, "open"), vec!["myOpenFile.rs", "reopen.rs"]);
    }

    #[test]
    fn saved_index_loads_and_refresh_sees_changes() {
        let t = Temp::new("refresh", &["keep/one.txt", "keep/sub/deep.txt", "gone/two.txt", "node_modules/p/three.txt"]);
        let file = std::env::temp_dir().join(format!("burrow-index-{}", std::process::id()));
        let ix = index(&t.0);
        super::super::index::save(&file, &t.0, &ix.base).unwrap();
        assert!(super::super::index::load(&file, Path::new("/other")).is_none());
        let base = super::super::index::load(&file, &t.0).unwrap();
        let ix = Index::from_base(&t.0, base);
        assert_eq!(all(&ix, "deep"), vec!["keep/sub/deep.txt"]);

        fs::remove_dir_all(t.0.join("gone")).unwrap();
        fs::remove_file(t.0.join("keep/one.txt")).unwrap();
        fs::create_dir_all(t.0.join("keep/New dir")).unwrap();
        fs::write(t.0.join("keep/New dir/fresh.txt"), "").unwrap();
        let ix = refresh(&t.0, &t.0, &ix.base, &Skip::none(), &AtomicBool::new(false)).unwrap();
        assert_eq!(all(&ix, "txt"), vec!["keep/sub/deep.txt", "keep/New dir/fresh.txt", "node_modules/p/three.txt"]);
        assert_eq!(all(&ix, "new"), vec!["keep/New dir"]);
        assert_eq!(all(&ix, "keep fresh"), vec!["keep/New dir/fresh.txt"]);
        assert!(all(&ix, "gone").is_empty());
        let new = ix.find_dir(&t.0.join("keep/New dir")).unwrap();
        assert_eq!(run(&ix, "txt", Some(new), Tab::All).1, 1);
        fs::remove_file(file).unwrap();
    }

    #[test]
    fn the_limit_keeps_the_best_and_counts_all() {
        let names: Vec<String> = (0..300).map(|i| format!("d/item{i}.log")).chain(["item".into()]).collect();
        let t = Temp::new("limit", &names.iter().map(String::as_str).collect::<Vec<_>>());
        let ix = index(&t.0);
        let q = Query { words: words("item"), kind: Tab::All };
        let f = search(&ix, &q, None, 10, 4, &|| false).unwrap();
        assert_eq!((f.hits.len(), f.total), (10, 301));
        assert!(f.hits[0].path.ends_with("item"));
        assert_eq!(search(&ix, &q, None, 10, 4, &|| true), None);
    }
}
