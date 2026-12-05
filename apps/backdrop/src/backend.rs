//! Shows a wallpaper. On Linux it asks `backdrop --daemon`, which draws it (see `wall`). On macOS
//! it sets the desktop picture through System Events.

use std::path::{Path, PathBuf};

/// How the screen moves to a new picture. macOS has no effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Grow,
    Wave,
    Wipe,
    Fade,
    None,
}

impl Effect {
    pub const ALL: [Effect; 5] = [
        Effect::Grow,
        Effect::Wave,
        Effect::Wipe,
        Effect::Fade,
        Effect::None,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Effect::Grow => "grow",
            Effect::Wave => "wave",
            Effect::Wipe => "wipe",
            Effect::Fade => "fade",
            Effect::None => "none",
        }
    }

    pub fn from_key(k: &str) -> Option<Effect> {
        Effect::ALL.into_iter().find(|e| e.key() == k)
    }

    pub fn label(self) -> &'static str {
        match self {
            Effect::Grow => "Grow",
            Effect::Wave => "Wave",
            Effect::Wipe => "Wipe",
            Effect::Fade => "Fade",
            Effect::None => "None",
        }
    }
}

#[cfg(target_os = "macos")]
pub fn apply(image: &Path, link: Option<&Path>, _effect: Effect) -> Result<(), String> {
    crate::builtin::ensure(image)?;
    soroi_desktop_mac::set_wallpaper(image)
        .map_err(|e| format!("cannot set the desktop picture: {e}"))?;
    if let Some(link) = link {
        relink(link, image).map_err(|e| format!("cannot update {}: {e}", link.display()))?;
    }
    Ok(())
}

/// Shows `image` on every output and points `link` at it.
/// Asks `backdrop --daemon` to show `image` with `effect`. Starts the daemon when it does not run.
/// The daemon also points the lock screen link at the image.
#[cfg(not(target_os = "macos"))]
pub fn apply(image: &Path, _link: Option<&Path>, effect: Effect) -> Result<(), String> {
    crate::builtin::ensure(image)?;
    if !running() {
        crate::rotation::spawn_daemon()
            .map_err(|e| format!("cannot start backdrop --daemon: {e}"))?;
        for _ in 0..50 {
            if running() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    crate::ipc::show(image, effect)
}

/// Replaces the symlink in one step, so a lock screen never sees it missing.
pub fn relink(link: &Path, target: &Path) -> std::io::Result<()> {
    if link.exists() && !link.symlink_metadata()?.file_type().is_symlink() {
        return Err(std::io::Error::other("it is a real file, not a symlink"));
    }
    let tmp = link.with_extension("backdrop-tmp");
    let _ = std::fs::remove_file(&tmp);
    std::os::unix::fs::symlink(target, &tmp)?;
    std::fs::rename(tmp, link)
}

/// The picture each screen shows now. System Events gives them as one comma-separated line.
#[cfg(target_os = "macos")]
pub fn query() -> Vec<PathBuf> {
    let script = "tell application \"System Events\" to get picture of every desktop";
    let Ok(text) = soroi_desktop_mac::osascript(script) else {
        return Vec::new();
    };
    text.split(", ")
        .map(str::trim)
        .filter(|p| p.starts_with('/'))
        .map(PathBuf::from)
        .collect()
}

/// macOS always draws the desktop picture itself.
#[cfg(target_os = "macos")]
pub fn running() -> bool {
    true
}

/// The image each screen shows now.
#[cfg(not(target_os = "macos"))]
pub fn query() -> Vec<PathBuf> {
    crate::ipc::query().into_iter().map(|(_, p)| p).collect()
}

/// True when `backdrop --daemon` answers.
#[cfg(not(target_os = "macos"))]
pub fn running() -> bool {
    crate::ipc::running()
}
