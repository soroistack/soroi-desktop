//! The play queue: the files of a folder in natural order, or the files and links given at start.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

pub const VIDEO: &[&str] = &[
    "mp4", "m4v", "mkv", "webm", "mov", "avi", "wmv", "flv", "mpg", "mpeg", "m2v", "ts", "m2ts", "mts", "3gp", "ogv",
    "vob", "divx", "rm", "rmvb", "asf", "f4v", "mxf", "y4m",
];
pub const AUDIO: &[&str] = &[
    "mp3", "flac", "ogg", "oga", "opus", "m4a", "aac", "wav", "wma", "aiff", "aif", "ape", "wv", "mka", "alac", "dsf",
];
pub const SUBS: &[&str] = &["srt", "ass", "ssa", "vtt", "sub", "idx", "sup", "smi"];

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

pub fn is_media(p: &Path) -> bool {
    let e = ext(p);
    VIDEO.contains(&e.as_str()) || AUDIO.contains(&e.as_str())
}

pub fn is_sub(p: &Path) -> bool {
    SUBS.contains(&ext(p).as_str())
}

/// Compares names the way people count: "Episode 2" before "Episode 10". Case is ignored.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        s.push(c);
                        it.next();
                    }
                    s
                };
                let (na, nb) = (take(&mut a), take(&mut b));
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let o = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(x), Some(y)) => {
                let o = x.to_lowercase().cmp(y.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                a.next();
                b.next();
            }
        }
    }
}

/// The media files in `dir`, in natural order. Hidden files are left out.
pub fn folder(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && is_media(p))
        .filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')))
        .collect();
    v.sort_by(|a, b| {
        natural(
            &a.file_name().unwrap_or_default().to_string_lossy(),
            &b.file_name().unwrap_or_default().to_string_lossy(),
        )
    });
    v
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Playlist {
    /// File paths or URLs.
    pub items: Vec<String>,
    pub index: usize,
}

impl Playlist {
    /// One file opens with the other media files of its folder around it. A folder plays from
    /// `first` (the first unfinished file) or its first file. Links and several files play as given.
    pub fn build(sources: &[String], first: impl Fn(&[String]) -> usize) -> Playlist {
        if sources.len() == 1 && !crate::fmt::is_url(&sources[0]) {
            let p = PathBuf::from(&sources[0]);
            let p = p.canonicalize().unwrap_or(p);
            if p.is_dir() {
                let items: Vec<String> = folder(&p).iter().map(|f| f.display().to_string()).collect();
                let index = first(&items).min(items.len().saturating_sub(1));
                return Playlist { items, index };
            }
            if let Some(dir) = p.parent() {
                let mut items: Vec<String> = folder(dir).iter().map(|f| f.display().to_string()).collect();
                let me = p.display().to_string();
                let index = match items.iter().position(|i| *i == me) {
                    Some(i) => i,
                    // A file with an odd extension still plays when it is named.
                    None => {
                        items.insert(0, me);
                        0
                    }
                };
                return Playlist { items, index };
            }
        }
        let items = sources
            .iter()
            .map(|s| {
                if crate::fmt::is_url(s) {
                    s.clone()
                } else {
                    let p = PathBuf::from(s);
                    p.canonicalize().unwrap_or(p).display().to_string()
                }
            })
            .collect();
        Playlist { items, index: 0 }
    }

    pub fn has_next(&self) -> bool {
        self.index + 1 < self.items.len()
    }

    pub fn has_prev(&self) -> bool {
        self.index > 0 && !self.items.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order() {
        let mut v = vec!["Ep 10.mkv", "ep 2.mkv", "Ep 1.mkv", "Ep 02b.mkv", "Bonus.mkv"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(v, ["Bonus.mkv", "Ep 1.mkv", "ep 2.mkv", "Ep 02b.mkv", "Ep 10.mkv"]);
        assert_eq!(natural("S01E09", "S01E10"), Ordering::Less);
        assert_eq!(natural("a", "a"), Ordering::Equal);
    }

    #[test]
    fn file_opens_with_its_folder() {
        let dir = std::env::temp_dir().join(format!("matinee-pl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["e10.mkv", "e2.mkv", "e1.mkv", "notes.txt", ".hidden.mkv", "x.srt"] {
            std::fs::write(dir.join(n), b"").unwrap();
        }
        let dir = dir.canonicalize().unwrap();
        let pl = Playlist::build(&[dir.join("e2.mkv").display().to_string()], |_| 0);
        let names: Vec<String> = pl.items.iter().map(|i| crate::fmt::name(i)).collect();
        assert_eq!(names, ["e1.mkv", "e2.mkv", "e10.mkv"]);
        assert_eq!(pl.index, 1);
        assert!(pl.has_next() && pl.has_prev());
        let pl = Playlist::build(&[dir.display().to_string()], |items| items.len() - 1);
        assert_eq!(pl.index, 2);
        let pl = Playlist::build(&["https://a.b/c.mp4".into(), dir.join("e1.mkv").display().to_string()], |_| 0);
        assert_eq!(pl.items.len(), 2);
        assert_eq!(pl.items[0], "https://a.b/c.mp4");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn kinds() {
        assert!(is_media(Path::new("a.MKV")));
        assert!(is_media(Path::new("a.flac")));
        assert!(is_sub(Path::new("a.srt")));
        assert!(!is_media(Path::new("a.srt")));
    }
}
