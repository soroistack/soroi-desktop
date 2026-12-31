//! Playlists and other lists that the person keeps in the sidebar, like Discover Weekly from a pasted link.
//! Spotify does not tell other apps about them, so they live on this computer.

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::model::{Art, Collection};

fn path() -> Option<PathBuf> {
    Some(dirs::data_local_dir()?.join("jukebox").join("kept.json"))
}

pub fn load() -> Vec<Collection> {
    let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let v: Value = serde_json::from_str(&text).unwrap_or_default();
    let word = |v: &Value| v.as_str().unwrap_or("").to_string();
    let one = |v: &Value| {
        let art = word(&v["art"]);
        Some(Collection {
            uri: v["uri"].as_str()?.into(),
            name: word(&v["name"]),
            by: word(&v["by"]),
            art: Art { small: art.clone(), mid: art.clone(), large: art },
            ..Default::default()
        })
    };
    v.as_array().map_or(Vec::new(), |a| a.iter().filter_map(one).collect())
}

pub fn save(all: &[Collection]) {
    let one = |c: &Collection| json!({ "uri": c.uri, "name": c.name, "by": c.by, "art": c.art.mid });
    let write = || -> std::io::Result<()> {
        let p = path().ok_or(std::io::ErrorKind::NotFound)?;
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(p, json!(all.iter().map(one).collect::<Vec<_>>()).to_string())
    };
    if let Err(e) = write() {
        eprintln!("jukebox: cannot save the kept lists: {e}");
        soroi_desktop_report::capture(&e);
    }
}
