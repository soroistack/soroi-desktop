//! Playlists that lose the songs the person keeps skipping. Unlike a mix, this changes the playlist on Spotify. So it is off
//! until the person turns it on for a playlist, and each song that left can go back.

use std::collections::HashSet;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::mixes::{pack, unpack};
use crate::model::Track;

const KEY: &str = "removed:";

/// A song that left, and the place it had.
#[derive(Clone, Debug, PartialEq)]
pub struct Gone {
    pub list: String,
    pub track: Track,
    pub at: usize,
}

#[derive(Default)]
pub struct Drops {
    /// The playlists that lose songs, by URI.
    on: HashSet<String>,
    /// The songs that left, the last one first.
    gone: Vec<Gone>,
    /// The sign-in may change playlists. Jukebox asks for that only when the person turns this on.
    pub allowed: bool,
    /// False for the demo, which writes no files.
    pub keep: bool,
}

/// The key of the songs that left a playlist, among the lists.
pub fn key(list: &str) -> String {
    format!("{KEY}{list}")
}

/// The playlist of such a key.
pub fn list(key: &str) -> Option<&str> {
    key.strip_prefix(KEY)
}

fn path() -> Option<PathBuf> {
    Some(dirs::data_local_dir()?.join("jukebox").join("removed.json"))
}

impl Drops {
    pub fn load() -> Drops {
        let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        Drops { keep: true, ..read(&serde_json::from_str(&text).unwrap_or_default()) }
    }

    pub fn save(&self) {
        let Some(p) = path().filter(|_| self.keep) else { return };
        if let Err(e) = std::fs::write(&p, write(self).to_string()) {
            eprintln!("jukebox: cannot save {}: {e}", p.display());
        }
    }

    pub fn is_on(&self, list: &str) -> bool {
        self.allowed && self.on.contains(list)
    }

    pub fn any(&self) -> bool {
        !self.on.is_empty()
    }

    pub fn turn(&mut self, list: &str, on: bool) {
        if on {
            self.on.insert(list.into());
        } else {
            self.on.remove(list);
        }
        self.save();
    }

    /// Turns it off everywhere. The songs that left stay known, so that they can still go back.
    pub fn stop(&mut self) {
        (self.allowed, self.on) = (false, HashSet::new());
        self.save();
    }

    pub fn add(&mut self, g: Gone) {
        self.gone.insert(0, g);
        self.save();
    }

    pub fn back(&mut self, list: &str, uri: &str) {
        self.gone.retain(|g| g.list != list || g.track.uri != uri);
        self.save();
    }

    pub fn from<'a>(&'a self, list: &'a str) -> impl Iterator<Item = &'a Gone> {
        self.gone.iter().filter(move |g| g.list == list)
    }
}

fn write(d: &Drops) -> Value {
    let one = |g: &Gone| {
        let mut v = pack(&g.track);
        (v["list"], v["at"]) = (json!(g.list), json!(g.at));
        v
    };
    json!({ "allowed": d.allowed, "on": d.on, "gone": d.gone.iter().map(one).collect::<Vec<_>>() })
}

fn read(v: &Value) -> Drops {
    let one = |v: &Value| {
        Some(Gone { list: v["list"].as_str()?.into(), track: unpack(v)?, at: v["at"].as_u64().unwrap_or(0) as usize })
    };
    let all = |v: &Value| v.as_array().cloned().unwrap_or_default().into_iter();
    Drops {
        on: all(&v["on"]).filter_map(|x| Some(x.as_str()?.to_string())).collect(),
        gone: all(&v["gone"]).filter_map(|x| one(&x)).collect(),
        allowed: v["allowed"] == true,
        ..Default::default()
    }
}
