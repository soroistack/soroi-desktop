//! The extension that comes with Rove: it blocks, answers banners, and shows the settings and the new tab.

use std::fs;
use std::io::Result;
use std::path::{Path, PathBuf};

use soroi_desktop_theme::Palette;

use crate::{lists, settings, theme};

/// Follows from the key in the manifest.
pub const ID: &str = "lnjlodphdpnghldmedlmeokmoebaolkd";

const VERSION: &str = env!("CARGO_PKG_VERSION");

const FILES: [(&str, &[u8]); 25] = [
    ("manifest.json", include_bytes!("extension/manifest.json")),
    ("background.js", include_bytes!("extension/background.js")),
    ("ads.js", include_bytes!("extension/ads.js")),
    ("ai.js", include_bytes!("extension/ai.js")),
    ("banners.js", include_bytes!("extension/banners.js")),
    ("hide.js", include_bytes!("extension/hide.js")),
    ("sponsors.js", include_bytes!("extension/sponsors.js")),
    ("titles.js", include_bytes!("extension/titles.js")),
    ("settings.html", include_bytes!("extension/settings.html")),
    ("settings.js", include_bytes!("extension/settings.js")),
    ("newtab.html", include_bytes!("extension/newtab.html")),
    ("newtab.js", include_bytes!("extension/newtab.js")),
    ("graph.js", include_bytes!("extension/graph.js")),
    ("extensions.html", include_bytes!("extension/extensions.html")),
    ("extensions.js", include_bytes!("extension/extensions.js")),
    ("history.html", include_bytes!("extension/history.html")),
    ("history.js", include_bytes!("extension/history.js")),
    ("downloads.html", include_bytes!("extension/downloads.html")),
    ("downloads.js", include_bytes!("extension/downloads.js")),
    ("page.js", include_bytes!("extension/page.js")),
    ("style.css", include_bytes!("extension/style.css")),
    ("app.js", include_bytes!("extension/app.js")),
    ("icon-32.png", include_bytes!("../assets/icons/rove-32.png")),
    ("icon-48.png", include_bytes!("../assets/icons/rove-48.png")),
    ("icon-128.png", include_bytes!("../assets/icons/rove-128.png")),
];

/// Writes the extension to the disk, where Chromium loads it from, and gives its token and its signal.
pub fn write(dir: &Path, lists_dir: &Path, palette: Option<Palette>, space: bool) -> Result<(String, String)> {
    let token = secret(&dir.with_file_name("token"))?;
    // Websites could listen to the events of the scripts, and see Rove and its AI apps, if they knew the names.
    let signal = secret(&dir.with_file_name("signal"))?;
    for (name, content) in FILES {
        let text = || String::from_utf8_lossy(content);
        match name {
            "manifest.json" => put(&dir.join(name), text().replace("ROVE_VERSION", VERSION).as_bytes())?,
            // Chromium keeps the old script after an update, unless the version and the file name are new.
            "background.js" => put(&dir.join(format!("background-{VERSION}.js")), content)?,
            "app.js" => put(&dir.join(name), text().replace("APP_TOKEN", &token).as_bytes())?,
            "ai.js" | "banners.js" => put(&dir.join(name), text().replace("ROVE_SIGNAL", &signal).as_bytes())?,
            "style.css" => put(&dir.join(name), (text() + &*palette.map(theme::css).unwrap_or_default()).as_bytes())?,
            _ => put(&dir.join(name), content)?,
        }
    }
    if let Some(palette) = palette {
        let dir = theme_dir(dir);
        fs::create_dir_all(&dir)?;
        put(&dir.join("manifest.json"), theme::manifest(palette, space).as_bytes())?;
    }
    copy_lists(dir, lists_dir)?;
    Ok((token, signal))
}

pub fn theme_dir(dir: &Path) -> PathBuf {
    dir.with_file_name("theme")
}

/// Without lists the files are empty, so the browser also starts without a network.
fn copy_lists(dir: &Path, lists_dir: &Path) -> Result<()> {
    for (name, empty) in lists::FILES.iter().zip(["[]", r#"{"hide":{},"show":{},"skip":[],"keyed":{},"rest":[]}"#]) {
        let ready = lists::are_ready(lists_dir).then(|| fs::read(lists_dir.join(name)).ok()).flatten();
        put(&dir.join(name), ready.as_deref().unwrap_or(empty.as_bytes()))?;
    }
    Ok(())
}

/// A second start of Rove must not touch the files of the running one, so the same content is not written again.
fn put(path: &Path, content: &[u8]) -> Result<()> {
    if fs::read(path).is_ok_and(|old| old == content) { Ok(()) } else { fs::write(path, content) }
}

/// With the token, the extension proves that a request comes from it and not from a website.
fn secret(path: &Path) -> Result<String> {
    if let Ok(secret) = fs::read_to_string(path) {
        return Ok(secret);
    }
    let secret = settings::random_key()?;
    settings::save_secret(path, &secret)?;
    Ok(secret)
}
