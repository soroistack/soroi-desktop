//! Talks to awww (formerly swww), the daemon that draws the wallpaper.

use std::path::{Path, PathBuf};
use std::process::Command;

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

/// Shows `image` on every output and points `link` at it.
pub fn apply(image: &Path, link: Option<&Path>) -> Result<(), String> {
    let out = Command::new(tool())
        .arg("img")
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

/// The image each output shows now. Outputs that show a color are left out.
pub fn query() -> Vec<PathBuf> {
    let Ok(out) = Command::new(tool()).arg("query").output() else {
        return Vec::new();
    };
    parse_query(&String::from_utf8_lossy(&out.stdout))
}

fn parse_query(text: &str) -> Vec<PathBuf> {
    text.lines()
        .filter_map(|l| l.split_once("currently displaying: image: "))
        .map(|(_, p)| PathBuf::from(p.trim()))
        .collect()
}

/// True when awww-daemon answers.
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
