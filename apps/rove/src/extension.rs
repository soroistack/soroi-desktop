//! The extension that comes with Rove: it blocks, answers banners, and shows the settings and the new tab.

use std::fs;
use std::io::Result;
use std::path::Path;

use crate::{lists, settings};

/// Follows from the key in the manifest.
pub const ID: &str = "lnjlodphdpnghldmedlmeokmoebaolkd";

const FILES: [(&str, &[u8]); 21] = [
    ("manifest.json", include_bytes!("extension/manifest.json")),
    ("background.js", include_bytes!("extension/background.js")),
    ("banners.js", include_bytes!("extension/banners.js")),
    ("hide.js", include_bytes!("extension/hide.js")),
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

/// Writes the extension to the disk, where Chromium loads it from, and gives its token.
pub fn write(dir: &Path, lists_dir: &Path) -> Result<String> {
    let token = token(&dir.with_file_name("token"))?;
    for (name, content) in FILES {
        if name == "app.js" {
            let text = String::from_utf8_lossy(content).replace("APP_TOKEN", &token);
            put(&dir.join(name), text.as_bytes())?;
        } else {
            put(&dir.join(name), content)?;
        }
    }
    copy_lists(dir, lists_dir)?;
    Ok(token)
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

/// The extension proves with it that a request comes from it and not from a website.
fn token(path: &Path) -> Result<String> {
    if let Ok(token) = fs::read_to_string(path) {
        return Ok(token);
    }
    let token = settings::random_key()?;
    settings::save_secret(path, &token)?;
    Ok(token)
}
