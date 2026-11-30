//! Saved scans, so a folder opens at once with its last sizes while a new scan runs.
//! A full home folder has millions of tiny files. The saved copy keeps every item above about a
//! millionth of the scan and merges the rest of each folder into one `Rest` entry.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::format;
use crate::tree::{Id, Kind, ROOT, Tree};

const MAGIC: &[u8] = b"HEADROOM-SCAN-1\n";

/// A scan read back from disk.
pub struct Saved {
    pub tree: Tree,
    /// When the scan finished, in seconds since the epoch.
    pub at: u64,
    pub took: f64,
}

fn file(root: &Path) -> Option<PathBuf> {
    let mut h = DefaultHasher::new();
    root.hash(&mut h);
    Some(dirs::cache_dir()?.join("headroom").join(format!("{:016x}.scan", h.finish())))
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The encoded scan. Fast enough for the UI thread: it walks only the kept nodes.
pub fn encode(tree: &Tree, took: f64) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    let root = tree.root_path.to_string_lossy();
    put_str(&mut out, &root);
    put(&mut out, now());
    out.extend_from_slice(&took.to_le_bytes());
    put(&mut out, tree.denied);
    let min = (tree.root().size >> 20).max(1);
    let mut stack = vec![ROOT];
    while let Some(id) = stack.pop() {
        let n = tree.get(id);
        out.push(kind_byte(n.kind));
        put(&mut out, n.size);
        put(&mut out, n.files.into());
        put(&mut out, n.mtime.into());
        put_str(&mut out, if id == ROOT { "" } else { tree.name(id) });
        let kids = tree.children(id);
        // Children are sorted largest first, so the kept ones are a prefix.
        let keep = kids.iter().take_while(|&&c| tree.get(c).size >= min).count();
        let rest = &kids[keep..];
        put(&mut out, (keep + usize::from(!rest.is_empty())) as u64);
        if !rest.is_empty() {
            let size: u64 = rest.iter().map(|&c| tree.get(c).size).sum();
            let files: u64 = rest.iter().map(|&c| u64::from(tree.get(c).files)).sum();
            out.push(kind_byte(Kind::Rest));
            put(&mut out, size);
            put(&mut out, files);
            put(&mut out, 0);
            put_str(&mut out, &format::count(rest.len() as u64, "smaller item", "smaller items"));
            put(&mut out, 0);
        }
        // Reversed, so the stack pops them in order and the file stays in preorder.
        stack.extend(kids[..keep].iter().rev());
    }
    out
}

/// Writes the encoded scan next to the others. A rename makes the switch atomic.
pub fn write(root: &Path, bytes: &[u8]) {
    let Some(path) = file(root) else { return };
    let tmp = path.with_extension("tmp");
    let res = (|| -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        std::fs::rename(&tmp, &path)
    })();
    if let Err(e) = res {
        eprintln!("headroom: cannot save the scan to {}: {e}", path.display());
    }
}

pub fn load(root: &Path) -> Option<Saved> {
    let bytes = std::fs::read(file(root)?).ok()?;
    let saved = decode(&bytes)?;
    (saved.tree.root_path == root).then_some(saved)
}

fn decode(bytes: &[u8]) -> Option<Saved> {
    let mut r = Reader { b: bytes.strip_prefix(MAGIC)?, at: 0 };
    let root = PathBuf::from(r.str()?);
    let at = r.num()?;
    let took = f64::from_le_bytes(r.take(8)?.try_into().ok()?);
    let denied = r.num()?;
    let mut tree = Tree::new(root);
    tree.denied = denied;
    // (node, children still to read)
    let mut open: Vec<(Id, u64)> = Vec::new();
    let mut first = true;
    loop {
        let parent = loop {
            match open.last_mut() {
                Some((_, 0)) => {
                    open.pop();
                }
                Some((id, left)) => {
                    *left -= 1;
                    break Some(*id);
                }
                None => break None,
            }
        };
        if parent.is_none() && !first {
            break;
        }
        first = false;
        let kind = kind_from(r.byte()?)?;
        let (size, files, mtime) = (r.num()?, r.num()?, r.num()?);
        let name = r.str()?;
        let kids = r.num()?;
        let id = match parent {
            None => {
                tree.nodes[ROOT as usize].size = size;
                tree.nodes[ROOT as usize].mtime = mtime as u32;
                ROOT
            }
            Some(p) => tree.add(p, &name, kind, size, mtime as i64),
        };
        tree.set_files(id, files.min(u32::MAX as u64) as u32);
        open.push((id, kids));
    }
    tree.link();
    Some(Saved { tree, at, took })
}

fn kind_byte(k: Kind) -> u8 {
    match k {
        Kind::Dir => 0,
        Kind::File => 1,
        Kind::Mount => 2,
        Kind::Denied => 3,
        Kind::Rest => 4,
    }
}

fn kind_from(b: u8) -> Option<Kind> {
    Some(match b {
        0 => Kind::Dir,
        1 => Kind::File,
        2 => Kind::Mount,
        3 => Kind::Denied,
        4 => Kind::Rest,
        _ => return None,
    })
}

/// LEB128: seven bits per byte, the high bit says another byte follows.
fn put(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

fn put_str(out: &mut Vec<u8>, s: &str) {
    put(out, s.len() as u64);
    out.extend_from_slice(s.as_bytes());
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let s = self.b.get(self.at..self.at.checked_add(n)?)?;
        self.at += n;
        Some(s)
    }

    fn byte(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn num(&mut self) -> Option<u64> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let b = self.byte()?;
            v |= u64::from(b & 0x7f) << shift;
            if b & 0x80 == 0 {
                return Some(v);
            }
        }
        None
    }

    fn str(&mut self) -> Option<String> {
        let n = self.num()? as usize;
        Some(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_keeps_big_items_and_merges_small_ones() {
        let mut t = Tree::new(PathBuf::from("/data"));
        t.denied = 3;
        let big = t.add(ROOT, "big", Kind::Dir, 0, 100);
        t.add(big, "movie.mkv", Kind::File, 4 << 30, 200);
        for i in 0..50 {
            t.add(big, &format!("tiny{i}"), Kind::File, 10, 0);
        }
        t.add(ROOT, "other", Kind::Mount, 0, 0);
        t.finish();
        let s = decode(&encode(&t, 12.5)).unwrap();
        let l = s.tree;
        assert_eq!(l.root_path, PathBuf::from("/data"));
        assert_eq!(l.denied, 3);
        assert_eq!(s.took, 12.5);
        assert_eq!(l.root().size, t.root().size);
        assert_eq!(l.root().files, t.root().files);
        let big = l.find("big").unwrap();
        assert_eq!(l.get(big).size, t.get(t.find("big").unwrap()).size);
        assert_eq!(l.get(l.find("big/movie.mkv").unwrap()).mtime, 200);
        let rest = l.find("big/50 smaller items").unwrap();
        assert_eq!(l.get(rest).kind, Kind::Rest);
        assert_eq!(l.get(rest).size, 500);
        assert_eq!(l.get(rest).files, 50);
        // The empty mount is below the cut, so it merges into the root's rest entry.
        assert_eq!(l.children(ROOT).len(), 2);
    }

    #[test]
    fn empty_folder_round_trips() {
        let mut t = Tree::new(PathBuf::from("/empty"));
        t.finish();
        let l = decode(&encode(&t, 0.1)).unwrap().tree;
        assert_eq!(l.nodes.len(), 1);
    }

    #[test]
    fn rejects_garbage() {
        assert!(decode(b"nope").is_none());
        let mut b = encode(&Tree::new(PathBuf::from("/x")), 1.0);
        b.truncate(b.len() - 1);
        assert!(decode(&b).is_none());
    }
}
