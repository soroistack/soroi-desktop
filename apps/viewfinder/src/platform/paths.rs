use std::path::{Path, PathBuf};
use std::process::Command;

fn user_dir(kind: &str, fallback: &str) -> PathBuf {
    if super::dry() {
        return runtime().join("dry");
    }
    let from_xdg = Command::new("xdg-user-dir")
        .arg(kind)
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty());
    match from_xdg {
        Some(d) => PathBuf::from(d),
        None => dirs::home_dir().unwrap_or_default().join(fallback),
    }
}

/// Local time as `2026-11-30T14:05:09`, the same names the old grim and wf-recorder scripts wrote.
pub fn timestamp() -> String {
    // SAFETY: localtime_r only writes into `tm`.
    unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        libc::localtime_r(&now, &mut tm);
        format!(
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min,
            tm.tm_sec
        )
    }
}

pub fn new_screenshot() -> PathBuf {
    user_dir("PICTURES", "Pictures").join(format!("{}-screenshot.png", timestamp()))
}

pub fn new_recording() -> PathBuf {
    // macOS keeps videos in Movies, and screencapture writes QuickTime files.
    if cfg!(target_os = "macos") {
        return user_dir("VIDEOS", "Movies").join(format!("{}-recording.mov", timestamp()));
    }
    user_dir("VIDEOS", "Videos").join(format!("{}-recording.mp4", timestamp()))
}

/// Private scratch folder for captures that are not saved yet.
pub fn runtime() -> PathBuf {
    let base = dirs::runtime_dir().unwrap_or_else(std::env::temp_dir);
    let dir = base.join("viewfinder");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Where an edited copy of an opened file goes, so the original stays as it was.
pub fn edited_copy(original: &Path, ext: &str) -> PathBuf {
    let stem = original
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "capture".into());
    let stem = stem.strip_suffix("-edited").unwrap_or(&stem).to_string();
    original.with_file_name(format!("{stem}-edited.{ext}"))
}

pub fn tilde(p: &Path) -> String {
    let s = p.display().to_string();
    match dirs::home_dir() {
        Some(h) => match s.strip_prefix(&h.display().to_string()) {
            Some(rest) => format!("~{rest}"),
            None => s,
        },
        None => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edited_copy_keeps_one_suffix() {
        assert_eq!(
            edited_copy(Path::new("/a/shot.png"), "png"),
            PathBuf::from("/a/shot-edited.png")
        );
        assert_eq!(
            edited_copy(Path::new("/a/shot-edited.png"), "png"),
            PathBuf::from("/a/shot-edited.png")
        );
    }

    #[test]
    fn timestamp_has_the_old_format() {
        let t = timestamp();
        assert_eq!(t.len(), 19);
        assert_eq!(&t[10..11], "T");
    }
}
