//! The images in one folder, in natural name order ("img2" before "img10").

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub const EXTENSIONS: [&str; 11] = [
    "jpg", "jpeg", "png", "gif", "webp", "bmp", "tif", "tiff", "ico", "jfif", "apng",
];

pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

pub struct Folder {
    pub dir: PathBuf,
    pub images: Vec<PathBuf>,
    modified: Option<SystemTime>,
}

impl Folder {
    pub fn read(dir: &Path) -> Folder {
        let mut images: Vec<PathBuf> = std::fs::read_dir(dir)
            .map(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| is_image(p) && p.is_file())
                    .filter(|p| !hidden(p))
                    .collect()
            })
            .unwrap_or_default();
        images.sort_by(|a, b| natural(&name(a), &name(b)));
        Folder {
            dir: dir.to_path_buf(),
            images,
            modified: modified(dir),
        }
    }

    /// True when files were added, removed or renamed since the last read.
    pub fn changed(&self) -> bool {
        modified(&self.dir) != self.modified
    }

    pub fn index_of(&self, path: &Path) -> Option<usize> {
        self.images.iter().position(|p| p == path)
    }
}

fn modified(dir: &Path) -> Option<SystemTime> {
    std::fs::metadata(dir).and_then(|m| m.modified()).ok()
}

fn hidden(p: &Path) -> bool {
    p.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with('.'))
}

pub fn name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Compares names case-blind, with runs of digits compared as numbers.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let na = digits(&mut a);
                let nb = digits(&mut b);
                let ta = na.trim_start_matches('0');
                let tb = nb.trim_start_matches('0');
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

fn digits(it: &mut std::iter::Peekable<std::str::Chars>) -> String {
    let mut s = String::new();
    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
        s.push(c);
        it.next();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn natural_order() {
        let mut v = vec!["img10.jpg", "IMG2.jpg", "img1.jpg", "a.png", "img02b.jpg"];
        v.sort_by(|a, b| natural(a, b));
        assert_eq!(
            v,
            vec!["a.png", "img1.jpg", "IMG2.jpg", "img02b.jpg", "img10.jpg"]
        );
    }

    #[test]
    fn image_extensions() {
        assert!(is_image(Path::new("/x/Photo.JPG")));
        assert!(is_image(Path::new("a.webp")));
        assert!(!is_image(Path::new("notes.txt")));
        assert!(!is_image(Path::new("noext")));
    }
}
