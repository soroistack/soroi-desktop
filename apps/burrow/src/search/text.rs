//! Finds files by the text in them. No index of the text exists: it reads the files, the likely ones first.

use std::cmp::Reverse;
use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::ops::Range;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::Sender;

use memchr::memmem::Finder;
use memchr::{memchr, memchr_iter, memrchr};

use super::index::{DIR, HIDDEN, Index, NOISE, fold};
use super::matcher::{kind_shows, place_score};
use crate::fs::Tab;

/// One character is in almost every file.
const MIN_CHARS: usize = 2;
/// Bigger files are logs and data dumps.
pub const MAX_BYTES: u64 = 8 << 20;
/// Files found before the reading stops.
pub const LIMIT: usize = 500;
/// Enough of a file to tell if it is binary.
const SNIFF: usize = 8 << 10;
const CHUNK: usize = 32;
/// Bytes of a line kept before and after the match.
const BEFORE: usize = 48;
const AFTER: usize = 200;

/// Extensions that never hold plain text. Other binary files show it in their first bytes.
const BINARY: &[&[u8]] = &[
    b"png", b"jpg", b"jpeg", b"gif", b"webp", b"bmp", b"avif", b"heic", b"ico", b"tif", b"tiff", b"mp4", b"mkv", b"webm",
    b"mov", b"avi", b"m4v", b"mp3", b"flac", b"ogg", b"opus", b"wav", b"m4a", b"aac", b"pdf", b"doc", b"docx", b"odt",
    b"xls", b"xlsx", b"ods", b"ppt", b"pptx", b"odp", b"epub", b"zip", b"tar", b"gz", b"tgz", b"xz", b"zst", b"bz2", b"7z",
    b"rar", b"deb", b"rpm", b"iso", b"img", b"appimage", b"exe", b"bin", b"so", b"o", b"a", b"rlib", b"rmeta", b"pyc",
    b"class", b"jar", b"wasm", b"ttf", b"otf", b"woff", b"woff2", b"sqlite", b"db", b"mo",
];

/// The case-folded text to find. Spaces count, so two words must stand side by side.
pub struct Phrase(Vec<u8>);

impl Phrase {
    pub fn new(text: &str) -> Option<Phrase> {
        let text = text.trim();
        (text.chars().count() >= MIN_CHARS).then(|| Phrase(fold(text.as_bytes())))
    }
}

/// The first line with the phrase, cut around it.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Counts from 1.
    pub number: usize,
    pub text: String,
    /// Where the phrase is in `text`.
    pub mark: Range<usize>,
}

pub struct Hit {
    pub path: PathBuf,
    pub line: Line,
}

/// A file to read: its segment, name and folder. Likely ones have a higher score.
pub struct Candidate {
    score: i32,
    parent: u32,
    name: u32,
    delta: bool,
}

pub type Order = (Reverse<i32>, u32, u32);

impl Candidate {
    fn order(&self) -> Order {
        (Reverse(self.score), self.parent, self.name)
    }
}

/// How far an earlier pass over the same base index came. New and changed files are not in the base.
#[derive(Clone, Copy, PartialEq)]
pub enum Resume {
    Start,
    After(Order),
    NewFilesOnly,
}

/// The files to read, likely ones first. Files of one folder stay together, which is faster to read.
pub fn candidates(ix: &Index, scope: Option<&[bool]>, kind: Tab, noise: bool, resume: Resume, cancel: &dyn Fn() -> bool) -> Vec<Candidate> {
    let mut out = Vec::new();
    if kind == Tab::Folders {
        return out;
    }
    for (delta, seg) in [(false, &ix.base.names), (true, &ix.delta)] {
        if !delta && resume == Resume::NewFilesOnly {
            continue;
        }
        for name in 0..seg.names() {
            if name % 65_536 == 0 && cancel() {
                return Vec::new();
            }
            let folded = seg.folded(name);
            if is_binary_name(folded) || (kind != Tab::All && !kind_shows(kind, folded)) {
                continue;
            }
            for &p in &seg.post[seg.post_off[name] as usize..seg.post_off[name + 1] as usize] {
                if p & DIR != 0 || (!delta && ix.is_stale(p)) || scope.is_some_and(|set| !set[p as usize]) {
                    continue;
                }
                let mut flags = ix.flags(p);
                if flags & NOISE != 0 && !noise {
                    continue;
                }
                if folded.first() == Some(&b'.') {
                    flags |= HIDDEN;
                }
                let c = Candidate { score: place_score(flags, false, 0), parent: p, name: name as u32, delta };
                if !delta && matches!(resume, Resume::After(o) if c.order() <= o) {
                    continue;
                }
                out.push(c);
            }
        }
    }
    out.sort_unstable_by_key(Candidate::order);
    out
}

/// Where to go on after `done` of `files` were read. Reads a few again, because threads finish out of order.
pub fn resume_after(files: &[Candidate], done: usize, threads: usize, before: Resume) -> Resume {
    if done >= files.len() {
        return Resume::NewFilesOnly;
    }
    let sure = done.saturating_sub(threads * CHUNK);
    files[..sure].iter().rev().find(|c| !c.delta).map_or(before, |c| Resume::After(c.order()))
}

fn is_binary_name(folded: &[u8]) -> bool {
    memrchr(b'.', folded).is_some_and(|i| BINARY.contains(&&folded[i + 1..]))
}

/// Reads the files on `threads` threads and sends what matches. `done` counts the files read.
pub fn read_all(ix: &Index, files: &[Candidate], phrase: &Phrase, threads: usize, done: &AtomicUsize, tx: Sender<Hit>, cancel: &(dyn Fn() -> bool + Sync)) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        for _ in 0..threads {
            let (next, tx) = (&next, tx.clone());
            s.spawn(move || {
                be_nice();
                let mut reader = Reader::new(phrase);
                let mut folder: Option<(u32, PathBuf)> = None;
                loop {
                    let from = next.fetch_add(CHUNK, Relaxed);
                    if from >= files.len() {
                        return;
                    }
                    for c in &files[from..(from + CHUNK).min(files.len())] {
                        if cancel() {
                            return;
                        }
                        if folder.as_ref().is_none_or(|(id, _)| *id != c.parent) {
                            folder = Some((c.parent, ix.dir_path(c.parent)));
                        }
                        let Some((_, dir)) = &folder else { continue };
                        let seg = if c.delta { &ix.delta } else { &ix.base.names };
                        let path = dir.join(OsString::from_vec(seg.name(c.name as usize)));
                        let line = reader.find(&path);
                        done.fetch_add(1, Relaxed);
                        if let Some(line) = line
                            && tx.send(Hit { path, line }).is_err()
                        {
                            return;
                        }
                    }
                }
            });
        }
    });
}

/// Other programs go first while this thread reads.
fn be_nice() {
    // SAFETY: plain libc call. On Linux, 0 means the calling thread.
    #[cfg(target_os = "linux")]
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
    }
}

/// Keeps its buffers from file to file.
struct Reader<'a> {
    phrase: &'a Phrase,
    finder: Finder<'a>,
    buf: Vec<u8>,
    low: Vec<u8>,
}

impl<'a> Reader<'a> {
    fn new(phrase: &'a Phrase) -> Reader<'a> {
        Reader { phrase, finder: Finder::new(&phrase.0), buf: Vec::new(), low: Vec::new() }
    }

    fn find(&mut self, path: &Path) -> Option<Line> {
        self.load(path)?;
        if self.phrase.0.is_ascii() {
            self.low.clear();
            self.low.extend_from_slice(&self.buf);
            self.low.make_ascii_lowercase();
        } else if self.buf.is_ascii() {
            return None;
        } else {
            // Folding keeps the length of each character, so places in both buffers agree.
            self.low = fold(&self.buf);
        }
        let at = self.finder.find(&self.low)?;
        Some(line_at(&self.buf, at..at + self.phrase.0.len()))
    }

    /// Reads a whole text file. Never opens pipes or devices, and never follows links.
    fn load(&mut self, path: &Path) -> Option<()> {
        let meta = path.symlink_metadata().ok()?;
        if !meta.is_file() || meta.len() < self.phrase.0.len() as u64 || meta.len() > MAX_BYTES {
            return None;
        }
        let mut f = File::options().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path).ok()?;
        self.buf.clear();
        f.by_ref().take(SNIFF as u64).read_to_end(&mut self.buf).ok()?;
        if memchr(0, &self.buf).is_some() {
            return None;
        }
        if self.buf.len() < SNIFF {
            return Some(());
        }
        // The file can grow while it is read.
        f.take(MAX_BYTES).read_to_end(&mut self.buf).ok()?;
        Some(())
    }
}

fn line_at(buf: &[u8], hit: Range<usize>) -> Line {
    let start = memrchr(b'\n', &buf[..hit.start]).map_or(0, |i| i + 1);
    let end = memchr(b'\n', &buf[hit.end..]).map_or(buf.len(), |i| hit.end + i);
    let cont = |i: usize| buf.get(i).is_some_and(|b| b & 0xC0 == 0x80);
    let mut from = start.max(hit.start.saturating_sub(BEFORE));
    while from < hit.start && from > start && cont(from) {
        from += 1;
    }
    let mut to = end.min(hit.end + AFTER);
    while to > hit.end && to < end && cont(to) {
        to -= 1;
    }
    let show = |r: Range<usize>| String::from_utf8_lossy(&buf[r]).replace(|c: char| c.is_control(), " ");
    let mut text = if from > start { "\u{2026}".to_string() } else { String::new() };
    text.push_str(show(from..hit.start).trim_start());
    let at = text.len();
    text.push_str(&show(hit.clone()));
    let mark = at..text.len();
    text.push_str(show(hit.end..to).trim_end());
    if to < end {
        text.push('\u{2026}');
    }
    Line { number: memchr_iter(b'\n', &buf[..start]).count() + 1, text, mark }
}

#[cfg(test)]
mod tests {
    use super::super::matcher::scope_set;
    use super::super::walk::{Skip, full};
    use super::*;
    use std::fs;
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc;

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str, files: &[(&str, &[u8])]) -> Temp {
            let d = std::env::temp_dir().join(format!("burrow-text-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            for (f, body) in files {
                let p = d.join(f);
                fs::create_dir_all(p.parent().unwrap()).unwrap();
                fs::write(&p, body).unwrap();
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

    fn run(ix: &Index, text: &str, scope: Option<u32>, kind: Tab, noise: bool) -> Vec<String> {
        let set = scope.map(|s| scope_set(ix, s));
        let files = candidates(ix, set.as_deref(), kind, noise, Resume::Start, &|| false);
        let (tx, rx) = mpsc::channel();
        read_all(ix, &files, &Phrase::new(text).unwrap(), 3, &AtomicUsize::new(0), tx, &|| false);
        let mut v: Vec<String> = rx.iter().map(|h| h.path.strip_prefix(&ix.root).unwrap().display().to_string()).collect();
        v.sort();
        v
    }

    fn line(body: &str, phrase: &str) -> Line {
        let p = Phrase::new(phrase).unwrap();
        let at = Finder::new(&p.0).find(&fold(body.as_bytes())).unwrap();
        line_at(body.as_bytes(), at..at + p.0.len())
    }

    #[test]
    fn finds_text_in_any_case_and_skips_binary_files() {
        let t = Temp::new(
            "find",
            &[
                ("a/notes.txt", b"one\nThe Radiator leaks\n"),
                ("a/PLAIN", b"radiator"),
                ("b/data.xyz", b"\0\0radiator"),
                ("b/fake.png", b"radiator"),
                ("b/other.md", b"nothing"),
                ("b/empty.md", b""),
            ],
        );
        let ix = index(&t.0);
        assert_eq!(run(&ix, " radiator ", None, Tab::All, false), vec!["a/PLAIN", "a/notes.txt"]);
        assert_eq!(run(&ix, "the radiator", None, Tab::All, false), vec!["a/notes.txt"]);
        assert!(run(&ix, "radiator the", None, Tab::All, false).is_empty());
    }

    #[test]
    fn keeps_to_the_scope_the_kind_and_out_of_noise() {
        let t = Temp::new("scope", &[("a/x.rs", b"needle"), ("a/x.md", b"needle"), ("b/y.rs", b"needle"), ("b/node_modules/z.js", b"needle")]);
        let ix = index(&t.0);
        let b = ix.find_dir(&t.0.join("b")).unwrap();
        assert_eq!(run(&ix, "needle", None, Tab::All, false), vec!["a/x.md", "a/x.rs", "b/y.rs"]);
        assert_eq!(run(&ix, "needle", Some(b), Tab::All, true), vec!["b/node_modules/z.js", "b/y.rs"]);
        assert_eq!(run(&ix, "needle", None, Tab::Code, false), vec!["a/x.rs", "b/y.rs"]);
        assert!(run(&ix, "needle", None, Tab::Folders, false).is_empty());
    }

    #[test]
    fn finds_accents_and_never_opens_pipes_or_links() {
        let t = Temp::new("odd", &[("a.txt", "Täna ÕHTUL".as_bytes())]);
        std::os::unix::fs::symlink(t.0.join("a.txt"), t.0.join("link.txt")).unwrap();
        let pipe = std::ffi::CString::new(t.0.join("pipe.txt").to_str().unwrap()).unwrap();
        // SAFETY: the path is a valid C string.
        assert_eq!(unsafe { libc::mkfifo(pipe.as_ptr(), 0o600) }, 0);
        assert_eq!(run(&index(&t.0), "õhtul", None, Tab::All, false), vec!["a.txt"]);
    }

    #[test]
    fn goes_on_where_an_earlier_pass_stopped() {
        let names: Vec<String> = (0..200).map(|i| format!("d{}/f{i}.txt", i % 7)).collect();
        let t = Temp::new("resume", &names.iter().map(|n| (n.as_str(), &b"x"[..])).collect::<Vec<_>>());
        let ix = index(&t.0);
        let all = candidates(&ix, None, Tab::All, false, Resume::Start, &|| false);
        let at = resume_after(&all, 150, 2, Resume::Start);
        let rest = candidates(&ix, None, Tab::All, false, at, &|| false);
        assert_eq!(rest.len(), 200 - (150 - 2 * CHUNK));
        assert!(rest[0].order() == all[150 - 2 * CHUNK].order());
        assert!(resume_after(&all, 10, 2, Resume::Start) == Resume::Start);
        let end = resume_after(&all, 200, 2, Resume::Start);
        assert!(candidates(&ix, None, Tab::All, false, end, &|| false).is_empty());
    }

    #[test]
    fn short_text_is_not_searched() {
        assert!(Phrase::new(" a ").is_none());
        assert!(Phrase::new("õõ").is_some());
    }

    #[test]
    fn the_line_is_cut_around_the_match() {
        let l = line("first\n\tlet Needle = 1;\r\nlast", "needle");
        assert_eq!((l.number, l.text.as_str()), (2, "let Needle = 1;"));
        assert_eq!(&l.text[l.mark.clone()], "Needle");
        let long = format!("{} needle {}", "õ".repeat(400), "ä".repeat(400));
        let l = line(&long, "needle");
        assert!(l.text.starts_with('\u{2026}') && l.text.ends_with('\u{2026}') && l.text.len() < 300);
        assert!(!l.text.contains('\u{fffd}'));
        assert_eq!(&l.text[l.mark.clone()], "needle");
    }
}
