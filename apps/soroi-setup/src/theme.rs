//! Sets one theme in every app's ~/.config/<app>/settings file.

use std::path::{Path, PathBuf};

pub fn settings_path(app: &str) -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join(app).join("settings"))
}

/// The theme the app's settings name, if any.
pub fn current(path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(path).ok()?;
    text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == "theme").then(|| v.trim().to_string())
    })
}

/// `text` with its theme line set to `key`. Keeps the other lines and the `k = v` or `k=v` style.
pub fn with_theme(text: &str, key: &str) -> String {
    let mut found = false;
    let mut lines: Vec<String> = text
        .lines()
        .map(|l| match l.split_once('=') {
            Some((k, v)) if k.trim() == "theme" => {
                found = true;
                let spaced = k.ends_with(' ') || v.starts_with(' ');
                if spaced { format!("theme = {key}") } else { format!("theme={key}") }
            }
            _ => l.to_string(),
        })
        .collect();
    if !found {
        lines.push(format!("theme={key}"));
    }
    lines.join("\n") + "\n"
}

/// Writes the theme. Returns false when the file names this theme already.
/// A plain write keeps the file mode, so Dayglass settings stay readable only by the user.
pub fn set(path: &Path, key: &str) -> Result<bool, String> {
    if current(path).as_deref() == Some(key) {
        return Ok(false);
    }
    let text = std::fs::read_to_string(path).unwrap_or_default();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    std::fs::write(path, with_theme(&text, key)).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_or_adds_the_theme_line() {
        assert_eq!(with_theme("", "nord"), "theme=nord\n");
        assert_eq!(with_theme("set=day\ntheme=system\nevery=30", "nord"), "set=day\ntheme=nord\nevery=30\n");
        assert_eq!(with_theme("wallpaper = x\ntheme = rose-pine\n", "dracula"), "wallpaper = x\ntheme = dracula\n");
        assert_eq!(with_theme("calendar=a=b\n", "nord"), "calendar=a=b\ntheme=nord\n");
    }
}
