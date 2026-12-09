//! Finds the photos and videos in the watched folders. The list of types is the server's list
//! (`TYPES_BY_EXTENSION` in apps/photos ingest.ts of the soroi repo): it refuses other files.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const TYPES: &[(&str, &str)] = &[
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("png", "image/png"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
    ("avif", "image/avif"),
    ("heic", "image/heic"),
    ("heif", "image/heif"),
    ("tif", "image/tiff"),
    ("tiff", "image/tiff"),
    ("dng", "image/x-adobe-dng"),
    ("cr2", "image/x-canon-cr2"),
    ("cr3", "image/x-canon-cr3"),
    ("nef", "image/x-nikon-nef"),
    ("arw", "image/x-sony-arw"),
    ("raf", "image/x-fuji-raf"),
    ("orf", "image/x-olympus-orf"),
    ("rw2", "image/x-panasonic-rw2"),
    ("mp4", "video/mp4"),
    ("m4v", "video/mp4"),
    ("mov", "video/quicktime"),
    ("webm", "video/webm"),
    ("mkv", "video/x-matroska"),
    ("3gp", "video/3gpp"),
];

/// The server takes files up to 8 GB.
pub const MAX_BYTES: u64 = 8 * 1024 * 1024 * 1024;

/// A file still being copied changes size. Files younger than this wait for the next pass.
pub const SETTLE: Duration = Duration::from_secs(10);

pub fn media_type(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    TYPES.iter().find(|(e, _)| *e == ext).map(|(_, t)| *t)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub path: PathBuf,
    pub size: u64,
    /// Modified time in milliseconds since 1970.
    pub modified: i64,
}

pub fn millis(t: SystemTime) -> i64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Every photo and video under `folders`. Skips hidden files and folders (names starting with a
/// dot, like .thumbnails or .Trash) and does not follow symbolic links, so a loop cannot trap it.
/// `stop` is asked between folders, so pause and quit do not wait for a large NAS.
pub fn walk(folders: &[PathBuf], stop: &dyn Fn() -> bool) -> (Vec<Found>, Vec<String>) {
    let mut found = Vec::new();
    let mut problems = Vec::new();
    let mut todo: Vec<PathBuf> = folders.to_vec();
    while let Some(dir) = todo.pop() {
        if stop() {
            break;
        }
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) => {
                if folders.contains(&dir) {
                    problems.push(format!("Cannot open {}: {e}", dir.display()));
                }
                continue;
            }
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            if name.to_string_lossy().starts_with('.') {
                continue;
            }
            let Ok(kind) = entry.file_type() else { continue };
            let path = entry.path();
            if kind.is_dir() {
                todo.push(path);
            } else if kind.is_file() && media_type(&path).is_some() {
                let Ok(meta) = entry.metadata() else { continue };
                found.push(Found { path, size: meta.len(), modified: meta.modified().map_or(0, millis) });
            }
        }
    }
    found.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.path.cmp(&b.path)));
    (found, problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_server_types() {
        assert_eq!(media_type(Path::new("/a/IMG_1.JPG")), Some("image/jpeg"));
        assert_eq!(media_type(Path::new("/a/clip.MOV")), Some("video/quicktime"));
        assert_eq!(media_type(Path::new("/a/raw.cr3")), Some("image/x-canon-cr3"));
        assert_eq!(media_type(Path::new("/a/notes.txt")), None);
        assert_eq!(media_type(Path::new("/a/README")), None);
    }

    #[test]
    fn walks_folders_and_skips_hidden_ones() {
        let root = std::env::temp_dir().join(format!("soroi-photos-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("2026/june")).unwrap();
        std::fs::create_dir_all(root.join(".thumbnails")).unwrap();
        std::fs::write(root.join("a.jpg"), b"a").unwrap();
        std::fs::write(root.join("2026/june/b.mp4"), b"bb").unwrap();
        std::fs::write(root.join("2026/notes.txt"), b"x").unwrap();
        std::fs::write(root.join(".thumbnails/c.png"), b"c").unwrap();
        std::fs::write(root.join(".hidden.jpg"), b"d").unwrap();
        let (found, problems) = walk(std::slice::from_ref(&root), &|| false);
        let mut names: Vec<_> = found.iter().map(|f| f.path.strip_prefix(&root).unwrap().display().to_string()).collect();
        names.sort();
        assert_eq!(names, ["2026/june/b.mp4", "a.jpg"]);
        assert!(problems.is_empty());
        let (_, problems) = walk(&[root.join("missing")], &|| false);
        assert_eq!(problems.len(), 1);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
