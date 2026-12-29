//! Hands a finished file to the rest of the desktop: the clipboard, the Downloads folder and the
//! file manager.

use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The Downloads folder. Save dialogs start here.
pub fn downloads() -> PathBuf {
    dirs::download_dir().or_else(|| Some(dirs::home_dir()?.join("Downloads"))).unwrap_or_default()
}

/// Shows the file in the file manager. Finder selects it; on Linux xdg-open opens its folder.
pub fn reveal(path: &Path) -> Result<(), String> {
    let path = std::path::absolute(path).map_err(|e| e.to_string())?;
    if cfg!(target_os = "macos") {
        return soroi_desktop_mac::reveal(&path);
    }
    let folder = path.parent().unwrap_or(&path);
    Command::new("xdg-open")
        .arg(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("xdg-open: {e}"))
}

/// Puts the file itself on the clipboard, so file managers, mail and chat apps paste the file.
pub fn copy(path: &Path) -> Result<(), String> {
    let path = path.canonicalize().map_err(|e| format!("Cannot copy {}: {e}", path.display()))?;
    if cfg!(target_os = "macos") {
        return soroi_desktop_mac::copy_file(&path);
    }
    // wl-copy leaves a helper behind that keeps the clipboard after the app closes.
    let mut child = Command::new("wl-copy")
        .args(["-t", "text/uri-list"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Install wl-clipboard to copy files.".to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(format!("{}\r\n", uri(&path)).as_bytes()).map_err(|e| format!("wl-copy: {e}"))?;
    }
    let status = child.wait().map_err(|e| format!("wl-copy: {e}"))?;
    if status.success() { Ok(()) } else { Err("Cannot reach the clipboard.".into()) }
}

/// Copies `bytes` as a file called `name`. The file stays in the cache of `app` until its next copy,
/// because the other app reads it only when you paste.
pub fn copy_bytes(app: &str, name: &str, bytes: &[u8]) -> Result<(), String> {
    let dir = dirs::cache_dir().ok_or("No cache folder.")?.join(app).join("copied");
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join(name);
    std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, bytes)).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
    copy(&path)
}

/// Saves `bytes` in `dir` as `name`, and never over another file: "Offer (2).pdf" when "Offer.pdf" is
/// taken. A file that already holds the same bytes is used again.
pub fn save_in(dir: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, ""));
    let mut n = 1;
    loop {
        let path = dir.join(if n == 1 { name.to_string() } else { format!("{stem} ({n}).{ext}") });
        if !path.exists() {
            std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&path, bytes)).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
            return Ok(path);
        }
        if std::fs::read(&path).is_ok_and(|old| old == bytes) {
            return Ok(path);
        }
        n += 1;
    }
}

fn uri(path: &Path) -> String {
    let mut out = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) {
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
    fn never_saves_over_another_file() {
        let dir = std::env::temp_dir().join(format!("soroi-files-test-{}", std::process::id()));
        let first = save_in(&dir, "Offer v1.pdf", b"one").unwrap();
        assert_eq!(first, dir.join("Offer v1.pdf"));
        assert_eq!(save_in(&dir, "Offer v1.pdf", b"one").unwrap(), first);
        assert_eq!(save_in(&dir, "Offer v1.pdf", b"two").unwrap(), dir.join("Offer v1 (2).pdf"));
        assert_eq!(std::fs::read(&first).unwrap(), b"one");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn escapes_file_links() {
        assert_eq!(uri(Path::new("/tmp/Üür 100%.pdf")), "file:///tmp/%C3%9C%C3%BCr%20100%25.pdf");
    }
}
