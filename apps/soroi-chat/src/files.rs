//! Files from chats: the cache on disk, opening them with other apps and picking files to send.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Files that could run code when another app opens them. They are saved to Downloads instead.
const RISKY: [&str; 24] = [
    "desktop",
    "sh",
    "bash",
    "zsh",
    "fish",
    "run",
    "appimage",
    "exe",
    "msi",
    "bat",
    "cmd",
    "com",
    "ps1",
    "jar",
    "py",
    "pl",
    "rb",
    "js",
    "command",
    "app",
    "pkg",
    "deb",
    "rpm",
    "flatpakref",
];

pub fn cache_dir() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join("soroi-chat"))
}

/// The cache path of a server path like `/api/files/<id>`. Its files never change on the server.
fn cached(path: &str) -> Option<PathBuf> {
    let clean: String = path
        .trim_start_matches('/')
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || "-.".contains(c) { c } else { '_' })
        .collect();
    Some(cache_dir()?.join("files").join(clean))
}

pub fn read_cached(path: &str) -> Option<Vec<u8>> {
    std::fs::read(cached(path)?).ok()
}

pub fn write_cached(path: &str, bytes: &[u8]) {
    if let Some(p) = cached(path) {
        let _ = write_private(&p, bytes);
    }
}

/// Writes a file that only this user can read, in a folder that only this user can open.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
    }
    std::fs::write(path, bytes)
}

/// Removes every cached picture and file, after the person disconnects.
pub fn clear_cache() {
    if let Some(dir) = cache_dir() {
        let _ = std::fs::remove_dir_all(dir);
    }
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

pub fn is_risky(name: &str) -> bool {
    RISKY.contains(&extension(name).as_str())
}

/// Opens the file with the app this computer uses for it.
pub fn open(id: &str, name: &str, bytes: &[u8]) -> Result<(), String> {
    let dir = cache_dir().ok_or("No cache folder.")?.join("open").join(safe_name(id));
    let path = dir.join(safe_name(name));
    write_private(&path, bytes).map_err(|e| e.to_string())?;
    let cmd = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let mut child = Command::new(cmd).arg(&path).spawn().map_err(|e| format!("Cannot run {cmd}: {e}"))?;
    std::thread::spawn(move || child.wait());
    Ok(())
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
        assert!(is_risky("Invoice.pdf.desktop") && is_risky("x.SH") && !is_risky("plan.pdf"));
    }
}
