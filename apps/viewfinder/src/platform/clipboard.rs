use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// Copies with wl-copy. It forks a helper that keeps the data after this process exits.
fn wl_copy(mime: &str, data: &[u8]) -> Result<(), String> {
    if super::dry() {
        eprintln!("dry: copy {mime}, {} bytes", data.len());
        return Ok(());
    }
    let mut child = Command::new("wl-copy")
        .args(["-t", mime])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("wl-copy: {e}"))?;
    child
        .stdin
        .take()
        .ok_or("wl-copy: no stdin")?
        .write_all(data)
        .map_err(|e| format!("wl-copy: {e}"))?;
    let status = child.wait().map_err(|e| format!("wl-copy: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("wl-copy failed".into())
    }
}

pub fn copy_png(png: &[u8]) -> Result<(), String> {
    if cfg!(target_os = "macos") && !super::dry() {
        return soroi_desktop_mac::copy_png(png);
    }
    wl_copy("image/png", png)
}

/// Copies a file link. Chat apps and file managers paste it as the file itself.
pub fn copy_file(path: &Path) -> Result<(), String> {
    if cfg!(target_os = "macos") && !super::dry() {
        return soroi_desktop_mac::copy_file(path);
    }
    wl_copy(
        "text/uri-list",
        format!("file://{}", path.display()).as_bytes(),
    )
}
