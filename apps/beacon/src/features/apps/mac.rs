//! macOS apps: every `.app` bundle in the Applications folders. Icons come from the bundle's `.icns`,
//! which `sips` turns into a PNG once and Beacon keeps in its cache folder.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::path::{Path, PathBuf};

use super::Entry;

/// Quotes a path for an Exec value. Inside double quotes `"`, `` ` ``, `$` and `\` need a backslash.
pub fn exec_quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
    out
}

pub fn entry(bundle: &Path) -> Option<Entry> {
    let name = bundle.file_stem()?.to_string_lossy().into_owned();
    let path = bundle.to_string_lossy().into_owned();
    Some(Entry {
        id: name.to_lowercase().replace(' ', "-"),
        path: bundle.to_path_buf(),
        exec: format!("open -a {}", exec_quote(&path)),
        icon: path,
        name,
        ..Default::default()
    })
}

#[cfg(target_os = "macos")]
pub fn scan() -> Vec<Entry> {
    let mut v: Vec<Entry> = soroi_desktop_mac::app_bundles().iter().filter_map(|b| entry(b)).collect();
    v.sort_by_key(|e| e.name.to_lowercase());
    v.dedup_by(|a, b| a.name == b.name);
    v
}

/// The `.icns` file Info.plist names, or the usual AppIcon.icns.
fn icns(bundle: &Path) -> Option<PathBuf> {
    let res = bundle.join("Contents/Resources");
    let named = soroi_desktop_mac::defaults_read(&bundle.join("Contents/Info").to_string_lossy(), "CFBundleIconFile")
        .map(|n| if n.ends_with(".icns") { n } else { format!("{n}.icns") });
    named.into_iter().chain(["AppIcon.icns".to_string()]).map(|n| res.join(n)).find(|p| p.is_file())
}

/// A PNG of the app icon, `px` wide. None for apps that keep their icon only in an asset catalog.
pub fn icon_png(bundle: &Path, px: u32) -> Option<PathBuf> {
    let src = icns(bundle)?;
    let dir = dirs::cache_dir()?.join("beacon/icons");
    std::fs::create_dir_all(&dir).ok()?;
    let stem = bundle.file_stem()?.to_string_lossy().replace(['/', ' '], "_");
    let out = dir.join(format!("{stem}-{px}.png"));
    let fresh = |o: &Path| Some(o.metadata().ok()?.modified().ok()? >= src.metadata().ok()?.modified().ok()?);
    if fresh(&out) != Some(true) {
        let px = px.to_string();
        soroi_desktop_mac::run(
            "sips",
            &["-s", "format", "png", "-Z", &px, &src.to_string_lossy(), "--out", &out.to_string_lossy()],
        )
        .ok()?;
    }
    out.is_file().then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_paths() {
        assert_eq!(exec_quote("/Applications/A \"B\".app"), "\"/Applications/A \\\"B\\\".app\"");
        let e = entry(Path::new("/Applications/Visual Studio Code.app")).unwrap();
        assert_eq!(e.name, "Visual Studio Code");
        assert_eq!(
            super::super::exec::argv(&e.exec, &e.name, "", ""),
            ["open", "-a", "/Applications/Visual Studio Code.app"]
        );
    }
}
