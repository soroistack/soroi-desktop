//! Every file and folder name, packed for fast matching.
//!
//! Names are stored once, case-folded and joined with `/`, with one bit per byte for the upper-case letters. Each name
//! has a list of the folders that hold it. A `node_modules`-heavy disk repeats few names very often, so this is about
//! 20 bytes per file. The saved file is memory-mapped, so it opens at once and the kernel can drop its pages.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::ops::Deref;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use memmap2::Mmap;

/// Marks a folder in a posting. The other bits are the ID of the folder that holds it.
pub const DIR: u32 = 1 << 31;

pub const NOISE: u8 = 1;
pub const HIDDEN: u8 = 2;
pub const HOME: u8 = 4;
const DEPTH_SHIFT: u8 = 3;

pub fn flags_with_depth(flags: u8, depth: usize) -> u8 {
    (flags & 7) | ((depth.min(31) as u8) << DEPTH_SHIFT)
}

pub fn depth(flags: u8) -> usize {
    (flags >> DEPTH_SHIFT) as usize
}

/// Types whose every bit pattern is a valid value, so a mapped file can be read as a slice of them.
pub trait Plain: Copy + 'static {}
impl Plain for u8 {}
impl Plain for u32 {}
impl Plain for u64 {}

/// A slice that is in memory or in the mapped file.
pub enum Arr<T: Plain> {
    Own(Vec<T>),
    Map { map: Arc<Mmap>, at: usize, len: usize },
}

impl<T: Plain> Deref for Arr<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        match self {
            Arr::Own(v) => v,
            // SAFETY: `Reader::arr` checked the bounds and the alignment, and any bytes are a valid T. Burrow replaces
            // the file with a rename and never writes into it, so the mapped bytes do not change.
            Arr::Map { map, at, len } => unsafe { std::slice::from_raw_parts(map.as_ptr().add(*at).cast(), *len) },
        }
    }
}

impl<T: Plain> Default for Arr<T> {
    fn default() -> Self {
        Arr::Own(Vec::new())
    }
}

#[derive(Default)]
pub struct Segment {
    /// Case-folded names, each followed by `/`.
    pub lower: Arr<u8>,
    /// One bit per byte of `lower`: the character that starts here was upper case.
    pub upper: Arr<u64>,
    /// Where each name starts in `lower`, plus the end.
    pub off: Arr<u32>,
    /// Where the postings of each name start, plus the end.
    pub post_off: Arr<u32>,
    pub post: Arr<u32>,
}

#[derive(Default)]
pub struct Dirs {
    /// A parent always has a smaller ID than its children.
    pub parent: Arr<u32>,
    pub name: Arr<u32>,
    /// Nanoseconds. 0 means it could not be read.
    pub mtime: Arr<u64>,
    pub flags: Arr<u8>,
}

impl Dirs {
    pub fn len(&self) -> usize {
        self.parent.len()
    }
}

impl Segment {
    pub fn names(&self) -> usize {
        self.off.len().saturating_sub(1)
    }

    pub fn folded(&self, id: usize) -> &[u8] {
        &self.lower[self.off[id] as usize..self.off[id + 1] as usize - 1]
    }

    pub fn is_upper(&self, at: usize) -> bool {
        self.upper[at / 64] >> (at % 64) & 1 == 1
    }

    /// The name as it is on disk.
    pub fn name(&self, id: usize) -> Vec<u8> {
        let start = self.off[id] as usize;
        let mut s = self.folded(id).to_vec();
        for i in 0..s.len() {
            if !self.is_upper(start + i) {
                continue;
            }
            if s[i].is_ascii() {
                s[i].make_ascii_uppercase();
                continue;
            }
            let len = match s[i] {
                0xC0..=0xDF => 2,
                0xE0..=0xEF => 3,
                _ => 4,
            };
            let up = s.get(i..i + len).and_then(|b| std::str::from_utf8(b).ok()).and_then(|c| c.chars().next());
            if let Some(u) = up.and_then(|c| c.to_uppercase().next()).filter(|u| u.len_utf8() == len) {
                u.encode_utf8(&mut s[i..i + len]);
            }
        }
        s
    }
}

/// Folds one character if its lower case has the same length and leads back to it.
fn fold_char(c: char) -> Option<char> {
    let mut l = c.to_lowercase();
    let lower = l.next()?;
    let mut u = lower.to_uppercase();
    let ok = l.next().is_none() && lower != c && lower.len_utf8() == c.len_utf8() && u.next() == Some(c) && u.next().is_none();
    ok.then_some(lower)
}

/// Appends the case-folded name. Calls `upper` with the place of each folded character.
pub fn fold_into(name: &[u8], out: &mut Vec<u8>, mut upper: impl FnMut(usize)) {
    let ascii = name.is_ascii();
    match std::str::from_utf8(name) {
        Ok(s) if !ascii => {
            let mut buf = [0; 4];
            for c in s.chars() {
                let f = fold_char(c);
                if f.is_some() {
                    upper(out.len());
                }
                out.extend_from_slice(f.unwrap_or(c).encode_utf8(&mut buf).as_bytes());
            }
        }
        _ => {
            for &b in name {
                if b.is_ascii_uppercase() {
                    upper(out.len());
                }
                out.push(b.to_ascii_lowercase());
            }
        }
    }
}

pub fn fold(name: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(name.len());
    fold_into(name, &mut v, |_| {});
    v
}

/// The saved index plus what changed since it was made.
pub struct Index {
    pub root: PathBuf,
    pub base: Arc<Base>,
    /// Entries of folders that are new or changed since `base`.
    pub delta: Segment,
    /// New folders. Their IDs follow the base ones.
    pub delta_dirs: Dirs,
    /// Base folders whose base entries no longer count.
    pub stale: Vec<u64>,
}

#[derive(Default)]
pub struct Base {
    pub names: Segment,
    pub dirs: Dirs,
    /// Unix seconds.
    pub built: u64,
}

impl Index {
    pub fn from_base(root: &Path, base: Base) -> Index {
        Index {
            root: root.to_path_buf(),
            base: Arc::new(base),
            delta: Segment::default(),
            delta_dirs: Dirs::default(),
            stale: Vec::new(),
        }
    }

    pub fn is_stale(&self, dir: u32) -> bool {
        self.stale.get(dir as usize / 64).is_some_and(|w| w >> (dir % 64) & 1 == 1)
    }

    pub fn dir_count(&self) -> usize {
        self.base.dirs.len() + self.delta_dirs.len()
    }

    /// The table that holds a folder, its place there, and the segment with its name.
    pub fn dir(&self, id: u32) -> (&Dirs, usize, &Segment) {
        let n = self.base.dirs.len();
        let id = id as usize;
        if id < n { (&self.base.dirs, id, &self.base.names) } else { (&self.delta_dirs, id - n, &self.delta) }
    }

    pub fn flags(&self, id: u32) -> u8 {
        let (d, i, _) = self.dir(id);
        d.flags[i]
    }

    pub fn dir_path(&self, id: u32) -> PathBuf {
        let mut parts = Vec::new();
        let mut at = id;
        while at != 0 {
            let (d, i, seg) = self.dir(at);
            parts.push(seg.name(d.name[i] as usize));
            at = d.parent[i];
        }
        let mut p = self.root.clone();
        for s in parts.into_iter().rev() {
            p.push(std::ffi::OsString::from_vec(s));
        }
        p
    }

    pub fn entries(&self) -> usize {
        self.base.names.post.len() + self.delta.post.len()
    }

    /// Follows `path` down from the root, one folder at a time.
    pub fn find_dir(&self, path: &Path) -> Option<u32> {
        let rest = path.strip_prefix(&self.root).ok()?;
        let mut at = 0u32;
        'parts: for c in rest.components() {
            let want = c.as_os_str().as_bytes();
            let folded = fold(want);
            for id in at + 1..self.dir_count() as u32 {
                let (d, i, seg) = self.dir(id);
                if d.parent[i] == at && seg.folded(d.name[i] as usize) == folded && seg.name(d.name[i] as usize) == want {
                    at = id;
                    continue 'parts;
                }
            }
            return None;
        }
        Some(at)
    }
}

// ---- The file ----

const MAGIC: &[u8; 8] = b"BURROWi1";

pub fn save(path: &Path, root: &Path, b: &Base) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    // File names are private, so only the owner may read the index.
    let file = File::options().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
    let mut w = BufWriter::with_capacity(1 << 20, file);
    w.write_all(MAGIC)?;
    w.write_all(&b.built.to_le_bytes())?;
    put(&mut w, root.as_os_str().as_bytes())?;
    put(&mut w, &b.names.lower)?;
    put(&mut w, &b.names.upper)?;
    put(&mut w, &b.names.off)?;
    put(&mut w, &b.names.post_off)?;
    put(&mut w, &b.names.post)?;
    put(&mut w, &b.dirs.parent)?;
    put(&mut w, &b.dirs.name)?;
    put(&mut w, &b.dirs.mtime)?;
    put(&mut w, &b.dirs.flags)?;
    w.flush()?;
    drop(w);
    std::fs::rename(&tmp, path)
}

/// The element count, then the elements, padded to 8 bytes.
fn put<T: Plain>(w: &mut impl Write, v: &[T]) -> std::io::Result<()> {
    w.write_all(&(v.len() as u64).to_le_bytes())?;
    let bytes = std::mem::size_of_val(v);
    // SAFETY: a slice of plain integers is readable as bytes.
    w.write_all(unsafe { std::slice::from_raw_parts(v.as_ptr().cast(), bytes) })?;
    w.write_all(&[0; 8][..bytes.next_multiple_of(8) - bytes])
}

struct Reader {
    map: Arc<Mmap>,
    at: usize,
}

impl Reader {
    fn u64(&mut self) -> Option<u64> {
        let b = self.map.get(self.at..self.at + 8)?;
        self.at += 8;
        Some(u64::from_le_bytes(b.try_into().ok()?))
    }

    fn arr<T: Plain>(&mut self) -> Option<Arr<T>> {
        let len = usize::try_from(self.u64()?).ok()?;
        let bytes = len.checked_mul(size_of::<T>())?;
        let at = self.at;
        let end = at.checked_add(bytes.checked_next_multiple_of(8)?)?;
        if end > self.map.len() || !at.is_multiple_of(align_of::<T>()) {
            return None;
        }
        self.at = end;
        Some(Arr::Map { map: self.map.clone(), at, len })
    }
}

pub fn load(path: &Path, root: &Path) -> Option<Base> {
    let file = File::open(path).ok()?;
    // SAFETY: see `Arr::deref`.
    let map = unsafe { Mmap::map(&file) }.ok()?;
    let mut r = Reader { map: Arc::new(map), at: 0 };
    if r.map.get(..8)? != MAGIC {
        return None;
    }
    r.at = 8;
    let built = r.u64()?;
    if *r.arr::<u8>()? != *root.as_os_str().as_bytes() {
        return None;
    }
    let names = Segment { lower: r.arr()?, upper: r.arr()?, off: r.arr()?, post_off: r.arr()?, post: r.arr()? };
    let dirs = Dirs { parent: r.arr()?, name: r.arr()?, mtime: r.arr()?, flags: r.arr()? };
    let n = names.names();
    let d = dirs.len();
    let sound = r.at == r.map.len()
        && n > 0
        && names.post_off.len() == n + 1
        && names.upper.len() == names.lower.len().div_ceil(64)
        && *names.off.last()? as usize == names.lower.len()
        && *names.post_off.last()? as usize == names.post.len()
        && d > 0
        && dirs.name.len() == d
        && dirs.mtime.len() == d
        && dirs.flags.len() == d;
    sound.then_some(Base { names, dirs, built })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(name: &str) -> Segment {
        let mut lower = Vec::new();
        let mut upper = vec![0u64; name.len() / 64 + 1];
        fold_into(name.as_bytes(), &mut lower, |i| upper[i / 64] |= 1 << (i % 64));
        lower.push(b'/');
        let end = lower.len() as u32;
        Segment { lower: Arr::Own(lower), upper: Arr::Own(upper), off: Arr::Own(vec![0, end]), ..Segment::default() }
    }

    #[test]
    fn names_fold_and_come_back() {
        for n in ["README.md", "plain", "Õhtu ÄÖÜ.TXT", "İstanbul ẞ", "日本語", "a/b"] {
            assert_eq!(one(n).name(0), n.as_bytes(), "{n}");
        }
        assert_eq!(one("Õhtu.TXT").folded(0), "õhtu.txt".as_bytes());
        let broken = b"caf\xE9.TXT";
        assert_eq!(fold(broken), b"caf\xE9.txt");
    }
}
