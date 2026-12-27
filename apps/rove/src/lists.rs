//! Downloads the block lists and keeps the converted files.

use std::fs;
use std::path::Path;
use std::time::Duration;

use crate::rules;

const LISTS: [(&str, &str); 4] = [
    ("easylist.txt", "https://easylist.to/easylist/easylist.txt"),
    ("easyprivacy.txt", "https://easylist.to/easylist/easyprivacy.txt"),
    ("cookies.txt", "https://secure.fanboy.co.nz/fanboy-cookiemonster.txt"),
    ("cookie-buttons.txt", "https://ublockorigin.github.io/uAssets/filters/annoyances-cookies.txt"),
];

/// Google's pages about cookies report an error when their log is blocked, and ask again.
const OWN_RULES: &str = "@@||play.google.com/log$domain=consent.google.com|consent.youtube.com";

const MAX_AGE: Duration = Duration::from_secs(4 * 24 * 3600);

/// The converted files. The extension has them under the same names.
pub const FILES: [&str; 2] = ["rules.json", "sites.json"];

/// Written last. Files from another version of Rove, or from half a run, have no matching stamp.
const STAMP: &str = "converted";

pub fn are_ready(dir: &Path) -> bool {
    fs::read_to_string(dir.join(STAMP)).is_ok_and(|v| v == env!("CARGO_PKG_VERSION"))
}

/// Downloads lists that are out of date and converts them.
pub fn update(dir: &Path) -> Result<(), String> {
    let fresh = LISTS.iter().all(|(name, _)| is_fresh(&dir.join(name)));
    if fresh && are_ready(dir) {
        return Ok(());
    }
    let mut texts = LISTS.iter().map(|(name, url)| list_text(&dir.join(name), url)).collect::<Result<Vec<_>, _>>()?;
    texts.push(OWN_RULES.into());
    let files = rules::convert(&texts);
    let _ = fs::remove_file(dir.join(STAMP));
    for (name, text) in FILES.iter().zip([files.rules, files.sites]) {
        fs::write(dir.join(name), text).map_err(|e| e.to_string())?;
    }
    fs::write(dir.join(STAMP), env!("CARGO_PKG_VERSION")).map_err(|e| e.to_string())
}

fn is_fresh(path: &Path) -> bool {
    let changed = fs::metadata(path).and_then(|m| m.modified());
    changed.is_ok_and(|t| t.elapsed().is_ok_and(|age| age < MAX_AGE))
}

/// Without a network it uses the copy of the last run.
fn list_text(path: &Path, url: &str) -> Result<String, String> {
    let saved = || fs::read_to_string(path).map_err(|e| e.to_string());
    if is_fresh(path) {
        return saved();
    }
    let download = || -> Result<String, ureq::Error> {
        let agent: ureq::Agent =
            ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(60))).build().into();
        agent.get(url).call()?.body_mut().with_config().limit(50_000_000).read_to_string()
    };
    match download() {
        Ok(text) if text.starts_with("[Adblock") || text.starts_with("! Title") => {
            fs::write(path, &text).map_err(|e| e.to_string())?;
            Ok(text)
        }
        Ok(_) => Err(format!("{url} is not a block list")),
        Err(e) => saved().map_err(|_| format!("{url}: {e}")),
    }
}
