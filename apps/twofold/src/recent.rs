//! The reviews that were open before, for the start page.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::review::Review;

const MOST: usize = 30;

pub struct Recent {
    pub file: PathBuf,
    pub title: String,
    pub changes: usize,
}

fn path() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("twofold").join("recent.json"))
}

/// The newest first. Reviews whose file is gone are left out.
pub fn load() -> Vec<Recent> {
    let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let all: Vec<Value> = serde_json::from_str(&text).unwrap_or_default();
    let read = |json: &Value| {
        let file = PathBuf::from(json["file"].as_str()?);
        let title = json["title"].as_str()?.into();
        file.is_file().then(|| Recent { file, title, changes: json["changes"].as_u64().unwrap_or_default() as usize })
    };
    all.iter().filter_map(read).collect()
}

/// Puts the review on top of the list.
pub fn add(review: &Review) {
    // Two pictures from the command line have no file that could open again.
    let Some(path) = path().filter(|_| review.file.is_file()) else { return };
    let row = |file: &Path, title: &str, changes: usize| json!({ "file": file, "title": title, "changes": changes });
    let old = load();
    let mut all = vec![row(&review.file, &review.title, review.changes.len())];
    all.extend(old.iter().filter(|r| r.file != review.file).map(|r| row(&r.file, &r.title, r.changes)));
    all.truncate(MOST);
    let folder = path.parent().map_or(Ok(()), std::fs::create_dir_all);
    if let Err(e) = folder.and_then(|()| std::fs::write(&path, Value::from(all).to_string())) {
        eprintln!("twofold: cannot save {}: {e}", path.display());
    }
}
