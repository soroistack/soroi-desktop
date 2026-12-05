//! Talks to awww (formerly swww), the daemon that draws the wallpaper.
//! On macOS it sets the desktop picture through System Events instead.

use std::path::{Path, PathBuf};
#[cfg(not(target_os = "macos"))]
use std::process::Command;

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

    #[cfg_attr(target_os = "macos", allow(dead_code))]
    fn args(self) -> Vec<&'static str> {
        let (kind, extra, secs): (&str, &[&str], &str) = match self {
            Effect::Grow => ("grow", &["--transition-pos", "center"], "1.4"),
            Effect::Wave => (
                "wave",
                &["--transition-angle", "30", "--transition-wave", "40,24"],
                "1.6",
            ),
            Effect::Wipe => ("wipe", &["--transition-angle", "30"], "1.2"),
            Effect::Fade => ("fade", &[], "1.2"),
            Effect::None => return vec!["-t", "none"],
        };
        let mut a = vec!["-t", kind];
        a.extend_from_slice(extra);
        a.extend([
            "--transition-duration",
            secs,
            "--transition-fps",
            "60",
            "--transition-bezier",
            ".65,0,.35,1",
        ]);
        a
    }
}

#[cfg(not(target_os = "macos"))]
fn tool() -> &'static str {
    static TOOL: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    TOOL.get_or_init(|| {
        let found = |name: &str| {
            std::env::var_os("PATH")
                .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(name).is_file()))
        };
        if !found("awww") && found("swww") {
            "swww"
        } else {
            "awww"
        }
    })
}

/// Shows `image` on every screen and points `link` at it.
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
/// Paints a built-in picture first when it is not on disk yet.
#[cfg(not(target_os = "macos"))]
pub fn apply(image: &Path, link: Option<&Path>, effect: Effect) -> Result<(), String> {
    crate::builtin::ensure(image)?;
    let out = Command::new(tool())
        .arg("img")
        .args(effect.args())
        .arg(image)
        .output()
        .map_err(|e| format!("cannot run {}: {e}", tool()))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("{} img failed: {}", tool(), err.trim()));
    }
    if let Some(link) = link {
        relink(link, image).map_err(|e| format!("cannot update {}: {e}", link.display()))?;
    }
    Ok(())
}

/// Replaces the symlink in one step, so a lock screen never sees it missing.
fn relink(link: &Path, target: &Path) -> std::io::Result<()> {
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

/// The image each output shows now. Outputs that show a color are left out.
#[cfg(not(target_os = "macos"))]
pub fn query() -> Vec<PathBuf> {
    let Ok(out) = Command::new(tool()).arg("query").output() else {
        return Vec::new();
    };
    parse_query(&String::from_utf8_lossy(&out.stdout))
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
fn parse_query(text: &str) -> Vec<PathBuf> {
    text.lines()
        .filter_map(|l| l.split_once("currently displaying: image: "))
        .map(|(_, p)| PathBuf::from(p.trim()))
        .collect()
}

/// True when awww-daemon answers.
#[cfg(not(target_os = "macos"))]
pub fn running() -> bool {
    Command::new(tool())
        .arg("query")
        .output()
        .is_ok_and(|o| o.status.success())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_query_output() {
        let text = ": DP-3: 2560x1440, scale: 1, currently displaying: image: /w/lakeside/14.jpg\n\
                    : DP-1: 1920x1080, scale: 1, currently displaying: color: 000000\n";
        assert_eq!(parse_query(text), [PathBuf::from("/w/lakeside/14.jpg")]);
    }
}
