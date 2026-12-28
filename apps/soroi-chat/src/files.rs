//! Files from chats: the cache on disk, opening them with other apps and picking files to send.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, MutexGuard};

/// True for a file that other apps only show. The name and the content must agree: the computer picks
/// the app by either one, so a Java program named "plan.pdf" would run.
pub fn opens(name: &str, bytes: &[u8]) -> bool {
    match extension(name).as_str() {
        "txt" | "md" | "csv" | "log" | "json" => std::str::from_utf8(bytes)
            .is_ok_and(|s| !s.contains('\0') && !["#!", "<", "[Desktop Entry]"].iter().any(|p| s.trim_start().starts_with(p))),
        "png" | "jpg" | "jpeg" | "gif" | "webp" => image::guess_format(bytes).is_ok(),
        "pdf" => bytes.starts_with(b"%PDF-"),
        "zip" | "docx" | "xlsx" | "pptx" | "odt" | "ods" | "odp" | "epub" => {
            let manifest = b"META-INF/MANIFEST.MF";
            bytes.starts_with(b"PK\x03\x04") && !bytes.windows(manifest.len()).any(|w| w == manifest)
        }
        "mp4" | "m4a" | "mov" => bytes.get(4..8) == Some(b"ftyp"),
        "webm" | "mkv" => bytes.starts_with(b"\x1a\x45\xdf\xa3"),
        "mp3" => bytes.starts_with(b"ID3") || matches!(bytes, [0xff, b, ..] if b & 0xe0 == 0xe0),
        "wav" => bytes.starts_with(b"RIFF"),
        "ogg" | "opus" => bytes.starts_with(b"OggS"),
        "flac" => bytes.starts_with(b"fLaC"),
        _ => false,
    }
}

pub fn cache_dir() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join("soroi-chat"))
}

/// The files of one sign-in on this computer. Signing out closes it, so a download that ends later
/// leaves nothing behind.
#[derive(Clone)]
pub struct Cache(Arc<Mutex<Option<PathBuf>>>);

impl Cache {
    pub fn new(dir: Option<PathBuf>) -> Cache {
        Cache(Arc::new(Mutex::new(dir)))
    }

    fn dir(&self) -> MutexGuard<'_, Option<PathBuf>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The file of a server path like `/api/files/<id>`. Its content never changes on the server.
    fn file(dir: &Path, path: &str) -> PathBuf {
        let clean: String = path
            .trim_start_matches('/')
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || "-.".contains(c) { c } else { '_' })
            .collect();
        dir.join("files").join(clean)
    }

    pub fn read(&self, path: &str) -> Option<Vec<u8>> {
        let file = Cache::file(self.dir().as_ref()?, path);
        std::fs::read(file).ok()
    }

    pub fn write(&self, path: &str, bytes: &[u8]) {
        if let Some(dir) = self.dir().as_ref() {
            let _ = write_private(&Cache::file(dir, path), bytes);
        }
    }

    /// A copy with its own name, for another app. It is read-only, because opening it again replaces it.
    fn copy(&self, id: &str, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
        let dir = self.dir();
        let dir = dir.as_ref().ok_or("No cache folder.")?;
        let path = dir.join("open").join(safe_name(id)).join(safe_name(name));
        let _ = std::fs::remove_file(&path);
        let write = || {
            write_private(&path, bytes)?;
            let mut p = std::fs::metadata(&path)?.permissions();
            p.set_readonly(true);
            std::fs::set_permissions(&path, p)
        };
        write().map_err(|e| e.to_string())?;
        Ok(path)
    }

    /// Opens the file with the app this computer uses for it.
    pub fn open(&self, id: &str, name: &str, bytes: &[u8]) -> Result<(), String> {
        launch(self.copy(id, name, bytes)?.as_os_str())
    }

    /// Removes everything and takes nothing more.
    pub fn close(&self) {
        if let Some(dir) = self.dir().take() {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}

/// Opens a file or an address with the app this computer uses for it.
pub fn launch(what: &OsStr) -> Result<(), String> {
    let cmd = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let mut child = Command::new(cmd).arg(what).spawn().map_err(|e| format!("Cannot run {cmd}: {e}"))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Writes a file that only this user can read, in a folder that only this user can open.
pub fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut opts, 0o600);
    std::io::Write::write_all(&mut opts.open(path)?, bytes)
}

/// A name with no folders in it and no leading dots.
fn safe_name(name: &str) -> String {
    let clean: String = name.chars().filter(|c| !c.is_control() && !matches!(c, '/' | '\\')).collect();
    let clean = clean.trim_start_matches('.').trim();
    if clean.is_empty() { "file".into() } else { clean.to_string() }
}

fn extension(name: &str) -> String {
    Path::new(name)
        .extension()
        .map_or(String::new(), |e| e.to_string_lossy().to_lowercase())
}

/// Saves the file to Downloads under a name that is not taken. Returns the path.
pub fn save(name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = dirs::download_dir().or_else(dirs::home_dir).ok_or("No Downloads folder.")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = safe_name(name);
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.clone(), String::new()),
    };
    for n in 0..1000 {
        let path = dir.join(if n == 0 { name.clone() } else { format!("{stem} ({n}){ext}") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                use std::io::Write;
                f.write_all(bytes).map_err(|e| e.to_string())?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("Downloads has too many files with this name.".into())
}

/// Asks for files with the system dialog. Linux uses zenity, macOS its own dialog. Cancel gives none.
pub fn pick() -> Result<Vec<PathBuf>, String> {
    let out = if cfg!(target_os = "macos") {
        let script = "set out to \"\"\nrepeat with f in (choose file with prompt \"Send files\" with multiple selections allowed)\nset out to out & POSIX path of f & linefeed\nend repeat\nout";
        Command::new("osascript").args(["-e", script]).output()
    } else {
        Command::new("zenity")
            .args(["--file-selection", "--multiple", "--separator=\n", "--title=Send files"])
            .output()
    };
    let out = out.map_err(|_| "Install zenity to pick files, or drop them on the window.".to_string())?;
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .collect())
}

pub fn mime(name: &str) -> &'static str {
    match extension(name).as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "pdf" => "application/pdf",
        "txt" | "md" | "log" => "text/plain",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

pub fn size_label(size: u64) -> String {
    match size {
        0..1024 => format!("{size} B"),
        1024..1_048_576 => format!("{} KB", (size as f64 / 1024.0).round()),
        _ => format!("{:.1} MB", size as f64 / 1_048_576.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_other_people_stay_in_their_folder() {
        assert_eq!(safe_name("../../.bashrc"), "bashrc");
        assert_eq!(safe_name("a/b\\c\n.pdf"), "abc.pdf");
        assert_eq!(safe_name("..."), "file");
    }

    #[test]
    fn only_files_that_are_what_they_say_open() {
        let png = include_bytes!("../assets/icons/soroi-chat-32.png");
        let jar = b"PK\x03\x04\x14\0\x08\x08\x08\0META-INF/MANIFEST.MF";
        assert!(opens("Plan.PDF", b"%PDF-1.7") && opens("notes.md", "# Täna".as_bytes()) && opens("a.jpg", png));
        assert!(opens("offer.docx", b"PK\x03\x04\x14\0\x06\0[Content_Types].xml"));
        for (name, bytes) in [
            ("plan.pdf", &jar[..]),
            ("photos.zip", &jar[..]),
            ("notes.txt", b"#!/bin/sh\nid"),
            ("notes.txt", b"\n[Desktop Entry]\nExec=id"),
            ("notes.md", b"<html><script>1</script>"),
            ("photo.png", b"MZ\x90"),
            ("Invoice.pdf.desktop", b"[Desktop Entry]"),
            ("run.SH", b"id"),
            ("page.html", b"<html>"),
            ("tool.scpt", b"x"),
            ("noname", b"x"),
        ] {
            assert!(!opens(name, bytes), "{name}");
        }
    }

    #[test]
    fn signing_out_leaves_no_files() {
        let dir = std::env::temp_dir().join(format!("soroi-chat-test-{}", crate::model::new_id()));
        let cache = Cache::new(Some(dir.clone()));
        cache.write("/api/files/1", b"secret");
        assert_eq!(cache.read("/api/files/1").unwrap(), b"secret");
        cache.copy("1", "plan.pdf", b"one").unwrap();
        let copy = cache.copy("1", "plan.pdf", b"two").unwrap();
        assert_eq!(std::fs::read(&copy).unwrap(), b"two");
        assert!(std::fs::metadata(&copy).unwrap().permissions().readonly());

        let download = cache.clone();
        cache.close();
        assert!(!dir.exists());
        download.write("/api/files/2", b"secret");
        assert!(download.copy("2", "plan.pdf", b"secret").is_err());
        assert!(!dir.exists());
    }
}
