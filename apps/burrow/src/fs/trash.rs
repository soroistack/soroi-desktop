//! The freedesktop.org trash in the home folder: `files/` holds the items, `info/` where each came from.
//! Other file managers and `gio trash` read and write the same folders.
//! On macOS the home trash is `~/.Trash`, and Finder moves items in and out, so "Put Back" works.
//! Burrow then keeps its own record of where each item came from, for undo and restore.

use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::date;

/// How long an item in Downloads stays unchanged before `put_old` takes it.
pub const OLD_DAYS: i64 = 30;

#[derive(Clone, Debug)]
pub struct Trash {
    pub root: PathBuf,
    /// The macOS home trash: Finder moves the items, `root` only holds the records.
    pub finder: bool,
}

/// One item moved to the trash. `stored` is `None` when `gio` moved it to another drive's trash.
#[derive(Clone, Debug)]
pub struct Trashed {
    pub from: PathBuf,
    pub stored: Option<String>,
}

impl Trash {
    #[cfg(not(target_os = "macos"))]
    pub fn home() -> Option<Trash> {
        Some(Trash { root: dirs::data_dir()?.join("Trash"), finder: false })
    }

    #[cfg(target_os = "macos")]
    pub fn home() -> Option<Trash> {
        Some(Trash { root: dirs::data_dir()?.join("burrow/trash"), finder: true })
    }

    pub fn files(&self) -> PathBuf {
        if self.finder {
            return dirs::home_dir().unwrap_or_default().join(".Trash");
        }
        self.root.join("files")
    }

    fn info(&self, name: &str) -> PathBuf {
        self.root.join("info").join(format!("{name}.trashinfo"))
    }

    pub fn contains(&self, dir: &Path) -> bool {
        dir == self.files()
    }

    /// Moves `path` to the trash. Items on other drives go through `gio trash`, which knows their trash folders.
    pub fn put(&self, path: &Path) -> Result<Trashed, String> {
        if self.finder {
            return self.finder_put(path);
        }
        std::fs::create_dir_all(self.files()).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(self.root.join("info")).map_err(|e| e.to_string())?;
        let same_drive = match (std::fs::symlink_metadata(path), std::fs::metadata(&self.root)) {
            (Ok(a), Ok(b)) => a.dev() == b.dev(),
            (Err(e), _) => return Err(e.to_string()),
            _ => false,
        };
        if !same_drive {
            return gio_trash(path).map(|()| Trashed { from: path.to_path_buf(), stored: None });
        }
        let base = path.file_name().ok_or("Cannot move this to the trash")?.to_string_lossy().into_owned();
        // The spec reserves a name by creating its info file first, with O_EXCL.
        for n in 1..10_000 {
            let name = if n == 1 { base.clone() } else { numbered(&base, n) };
            let mut f = match OpenOptions::new().write(true).create_new(true).open(self.info(&name)) {
                Ok(f) => f,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.to_string()),
            };
            let record = format!(
                "[Trash Info]\nPath={}\nDeletionDate={}\n",
                percent_encode(&path.to_string_lossy()),
                date::iso_local(date::now())
            );
            let moved = f.write_all(record.as_bytes()).and_then(|()| std::fs::rename(path, self.files().join(&name)));
            if let Err(e) = moved {
                let _ = std::fs::remove_file(self.info(&name));
                return Err(e.to_string());
            }
            return Ok(Trashed { from: path.to_path_buf(), stored: Some(name) });
        }
        Err("The trash has too many items with this name".into())
    }

    /// Moves the items of `dir` that did not change for `OLD_DAYS` to the trash. Hidden items stay.
    /// Returns what moved and the first error.
    pub fn put_old(&self, dir: &Path, now: i64) -> (Vec<Trashed>, Option<String>) {
        let since = now - OLD_DAYS * 86_400;
        let mut done = Vec::new();
        let mut failed = None;
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || changed_since(&e.path(), since) {
                continue;
            }
            match self.put(&e.path()) {
                Ok(t) => done.push(t),
                Err(err) => {
                    failed.get_or_insert(format!("{name}: {err}"));
                }
            }
        }
        (done, failed)
    }

    /// Where a trashed item came from, read from its info file.
    pub fn origin(&self, name: &str) -> Option<PathBuf> {
        let text = std::fs::read_to_string(self.info(name)).ok()?;
        let raw = text.lines().find_map(|l| l.strip_prefix("Path="))?;
        let p = PathBuf::from(super::percent_decode(raw));
        // Relative paths are relative to the trash's drive. The home trash uses absolute paths.
        Some(if p.is_absolute() { p } else { self.root.join("..").join(p) })
    }

    /// Moves a trashed item back. Fails when something new already has its old name.
    pub fn restore(&self, name: &str) -> Result<PathBuf, String> {
        let to = self.origin(name).ok_or("This item has no record of where it came from")?;
        if to.symlink_metadata().is_ok() {
            return Err(format!("{} already exists", to.display()));
        }
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        if self.finder {
            finder_restore(name, &to)?;
            let _ = std::fs::remove_file(self.info(name));
            return Ok(to);
        }
        std::fs::rename(self.files().join(name), &to).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(self.info(name));
        Ok(to)
    }

    /// Deletes everything in the home trash. Returns the number of items.
    pub fn empty(&self) -> Result<usize, String> {
        if self.finder {
            let n = finder("count items of trash")?.trim().parse().unwrap_or(0);
            finder("empty trash")?;
            let _ = std::fs::remove_dir_all(self.root.join("info"));
            return Ok(n);
        }
        let rd = match std::fs::read_dir(self.files()) {
            Ok(rd) => rd,
            Err(_) => return Ok(0),
        };
        let mut n = 0;
        for e in rd.flatten() {
            let p = e.path();
            let r = if e.file_type().is_ok_and(|t| t.is_dir()) { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
            r.map_err(|err| format!("{}: {err}", p.display()))?;
            let _ = std::fs::remove_file(self.info(&e.file_name().to_string_lossy()));
            n += 1;
        }
        Ok(n)
    }
}

impl Trash {
    /// Finder picks the name in the trash and returns it, so the record matches the item.
    fn finder_put(&self, path: &Path) -> Result<Trashed, String> {
        std::fs::create_dir_all(self.root.join("info")).map_err(|e| e.to_string())?;
        let p = soroi_desktop_mac::applescript_string(&path.to_string_lossy());
        let name = finder(&format!("set t to delete (POSIX file {p} as alias)\nreturn name of t"))?;
        let name = name.trim().to_string();
        if name.is_empty() {
            return Ok(Trashed { from: path.to_path_buf(), stored: None });
        }
        let record = format!(
            "[Trash Info]\nPath={}\nDeletionDate={}\n",
            percent_encode(&path.to_string_lossy()),
            date::iso_local(date::now())
        );
        let _ = std::fs::write(self.info(&name), record);
        Ok(Trashed { from: path.to_path_buf(), stored: Some(name) })
    }
}

/// Moves an item out of the trash with Finder, then gives it its old name back.
fn finder_restore(name: &str, to: &Path) -> Result<(), String> {
    let dir = to.parent().ok_or("No folder to restore to")?;
    let script = format!(
        "move (item {} of trash) to (POSIX file {} as alias)",
        soroi_desktop_mac::applescript_string(name),
        soroi_desktop_mac::applescript_string(&dir.to_string_lossy())
    );
    finder(&script)?;
    let landed = dir.join(name);
    if landed != to {
        std::fs::rename(&landed, to).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Runs AppleScript inside `tell application "Finder"`.
fn finder(script: &str) -> Result<String, String> {
    soroi_desktop_mac::run("osascript", &["-e", "tell application \"Finder\"", "-e", script, "-e", "end tell"])
}

/// True when the item, or anything in it, changed after `since`. What cannot be read counts as changed.
fn changed_since(path: &Path, since: i64) -> bool {
    let Ok(m) = std::fs::symlink_metadata(path) else { return true };
    // A download or a moved file can keep an old modified time. Its ctime says when it arrived here.
    if m.mtime().max(m.ctime()) >= since {
        return true;
    }
    if !m.is_dir() {
        return false;
    }
    let Ok(rd) = std::fs::read_dir(path) else { return true };
    rd.flatten().any(|e| changed_since(&e.path(), since))
}

/// `report.pdf` becomes `report.2.pdf`, like GLib names duplicates.
fn numbered(name: &str, n: usize) -> String {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => format!("{stem}.{n}.{ext}"),
        _ => format!("{name}.{n}"),
    }
}

fn gio_trash(path: &Path) -> Result<(), String> {
    let out = Command::new("gio")
        .arg("trash")
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .map_err(|_| "This drive has no trash Burrow can use, and gio is not installed".to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

pub(crate) fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn put_and_restore() {
        let dir = std::env::temp_dir().join(format!("burrow-trash-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("home")).unwrap();
        let trash = Trash { root: dir.join("Trash"), finder: false };
        let file = dir.join("home/a b.txt");
        std::fs::write(&file, "x").unwrap();
        let t = trash.put(&file).unwrap();
        assert!(!file.exists());
        let name = t.stored.unwrap();
        assert_eq!(trash.origin(&name).unwrap(), file);
        std::fs::write(&file, "y").unwrap();
        let again = trash.put(&file).unwrap().stored.unwrap();
        assert_eq!(again, "a b.2.txt");
        // A new file with the old name blocks the restore.
        std::fs::write(&file, "z").unwrap();
        assert!(trash.restore(&name).is_err());
        std::fs::remove_file(&file).unwrap();
        assert_eq!(trash.restore(&name).unwrap(), file);
        assert_eq!(trash.empty().unwrap(), 1);
        assert!(trash.origin(&again).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn put_old_keeps_what_is_new_or_in_use() {
        let dir = std::env::temp_dir().join(format!("burrow-old-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let dl = dir.join("Downloads");
        std::fs::create_dir_all(dl.join("project/src")).unwrap();
        std::fs::create_dir_all(dl.join("unpacked")).unwrap();
        for f in ["old.pdf", ".hidden", "project/src/main.rs", "unpacked/a.txt"] {
            std::fs::write(dl.join(f), "x").unwrap();
        }
        let trash = Trash { root: dir.join("Trash"), finder: false };
        // An old modified time alone does not make a file that just arrived old.
        let f = std::fs::File::open(dl.join("old.pdf")).unwrap();
        f.set_modified(std::time::UNIX_EPOCH).unwrap();
        assert!(trash.put_old(&dl, date::now()).0.is_empty());

        let later = date::now() + (OLD_DAYS + 1) * 86_400;
        let f = std::fs::File::open(dl.join("project/src/main.rs")).unwrap();
        f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(later as u64)).unwrap();
        let (done, failed) = trash.put_old(&dl, later);
        let mut names: Vec<_> = done.into_iter().filter_map(|t| t.stored).collect();
        names.sort();
        assert_eq!(names, ["old.pdf", "unpacked"]);
        assert_eq!(failed, None);
        assert!(dl.join("project/src/main.rs").exists() && dl.join(".hidden").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
