//! Mixes: the liked songs in groups that fit together. Each song has a score that lives on this computer.
//! A song that plays to the end rises, a skipped one falls, and one with a low score rests until the person wants it back.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, RandomState};
use std::path::PathBuf;
use std::time::SystemTime;

use serde_json::{Value, json};

use crate::model::{Art, Track};

const START: i32 = 50;
const PLAYED: i32 = 10;
/// Next in the first 30 seconds says more than Next in the middle.
const SKIPPED_EARLY: i32 = -15;
const SKIPPED_LATE: i32 = -5;
const EARLY_MS: u64 = 30_000;
/// A song rests below this score. From the start that takes 3 early skips.
const RESTS: i32 = 20;
/// Days without a listen until the score falls, and the days one point lasts then.
const FRESH_DAYS: u64 = 30;
const FADE_DAYS: u64 = 4;
const DAY: u64 = 24 * 3600;

#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub track: Track,
    score: i32,
    /// When it last played to the end, or came into the mix. Unix seconds.
    heard: u64,
}

impl Song {
    fn new(track: Track) -> Song {
        Song { track, score: START, heard: now() }
    }

    fn days(&self) -> u64 {
        now().saturating_sub(self.heard) / DAY
    }

    /// From 0 to 100. It falls slowly while nobody listens to the song.
    pub fn score(&self) -> i32 {
        let faded = self.days().saturating_sub(FRESH_DAYS) / FADE_DAYS;
        (self.score - faded as i32).clamp(0, 100)
    }

    pub fn rests(&self) -> bool {
        self.score() < RESTS
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mix {
    pub name: String,
    /// The best score first, and the resting songs last.
    pub songs: Vec<Song>,
    /// Holds the songs that fit no mix.
    pub loose: bool,
}

impl Mix {
    /// The songs to play, without the resting ones. A high score comes early, and so does a song that waited long.
    /// Chance changes the order every time.
    pub fn order(&self) -> Vec<Track> {
        let chance = RandomState::new();
        let due = |s: &Song| s.score() + s.days().min(30) as i32 + (chance.hash_one(&s.track.uri) % 40) as i32;
        let mut all: Vec<(i32, &Song)> = self.songs.iter().filter(|s| !s.rests()).map(|s| (due(s), s)).collect();
        all.sort_by_key(|(d, _)| std::cmp::Reverse(*d));
        all.into_iter().map(|(_, s)| s.track.clone()).collect()
    }

    pub fn resting(&self) -> usize {
        self.songs.iter().filter(|s| s.rests()).count()
    }
}

#[derive(Default)]
pub struct Mixes {
    pub list: Vec<Mix>,
    /// False for the demo, which writes no files.
    pub keep: bool,
}

/// The key of a mix among the lists.
pub fn key(i: usize) -> String {
    format!("mix:{i}")
}

/// The number of the mix with this key.
pub fn number(key: &str) -> Option<usize> {
    key.strip_prefix("mix:")?.parse().ok()
}

fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn path() -> Option<PathBuf> {
    Some(dirs::data_local_dir()?.join("jukebox").join("mixes.json"))
}

/// The two artists with the most songs.
fn name(songs: &[Track]) -> String {
    let mut count: Vec<(&str, usize)> = Vec::new();
    for t in songs {
        match count.iter_mut().find(|c| c.0 == t.artist) {
            Some(c) => c.1 += 1,
            None => count.push((&t.artist, 1)),
        }
    }
    count.sort_by_key(|c| std::cmp::Reverse(c.1));
    count.iter().take(2).map(|c| c.0).collect::<Vec<_>>().join(" & ")
}

impl Mixes {
    pub fn load() -> Mixes {
        let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        let v = serde_json::from_str(&text).unwrap_or_default();
        Mixes { list: read(&v), keep: true }
    }

    pub fn save(&mut self) {
        for m in &mut self.list {
            m.songs.sort_by_key(|s| (s.rests(), -s.score()));
        }
        if !self.keep {
            return;
        }
        let write = || -> std::io::Result<()> {
            let p = path().ok_or(std::io::ErrorKind::NotFound)?;
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            // Scores take months to grow, so a crash in the middle must not lose them.
            let new = p.with_extension("new");
            std::fs::write(&new, write(&self.list).to_string())?;
            std::fs::rename(new, p)
        };
        if let Err(e) = write() {
            eprintln!("jukebox: cannot save the mixes: {e}");
            soroi_desktop_report::capture(&e);
        }
    }

    pub fn forget(&mut self) {
        self.list.clear();
        if let Some(p) = path().filter(|_| self.keep) {
            let _ = std::fs::remove_file(p);
        }
    }

    pub fn uris(&self) -> HashSet<String> {
        self.list.iter().flat_map(|m| &m.songs).map(|s| s.track.uri.clone()).collect()
    }

    /// The URIs and titles, so that no other release of a song counts as new either.
    pub fn known(&self) -> HashSet<String> {
        let songs = self.list.iter().flat_map(|m| &m.songs);
        songs.flat_map(|s| [s.track.uri.clone(), s.track.title()]).collect()
    }

    /// The artist of every song in every mix.
    pub fn artists(&self) -> Vec<Vec<String>> {
        let of = |m: &Mix| match m.loose {
            true => Vec::new(),
            false => m.songs.iter().map(|s| s.track.artist.clone()).collect(),
        };
        self.list.iter().map(of).collect()
    }

    /// Takes new groups. The songs keep their scores, and a mix that stays much the same keeps its name.
    pub fn regroup(&mut self, groups: Vec<Vec<Track>>, rest: Vec<Track>) {
        let old = std::mem::take(&mut self.list);
        let songs: HashMap<&str, &Song> =
            old.iter().flat_map(|m| &m.songs).map(|s| (s.track.uri.as_str(), s)).collect();
        let fill = |tracks: Vec<Track>| -> Vec<Song> {
            let keep = |t: Track| match songs.get(t.uri.as_str()) {
                Some(s) => Song { track: t, ..(*s).clone() },
                None => Song::new(t),
            };
            tracks.into_iter().map(keep).collect()
        };
        for g in groups {
            let has: HashSet<&str> = g.iter().map(|t| t.uri.as_str()).collect();
            let same = |m: &&Mix| m.songs.iter().filter(|s| has.contains(s.track.uri.as_str())).count() * 2 > g.len();
            let name = old.iter().filter(|m| !m.loose).find(same).map_or_else(|| name(&g), |m| m.name.clone());
            self.list.push(Mix { name, songs: fill(g), loose: false });
        }
        if !rest.is_empty() {
            self.list.push(Mix { name: "Fits no mix yet".into(), songs: fill(rest), loose: true });
        }
        self.save();
    }

    /// Adds new songs, each to its mix. Returns the name of the mix the last one went to.
    pub fn add(&mut self, songs: Vec<(Option<usize>, Track)>) -> String {
        let known = self.uris();
        let mut to = 0;
        for (i, t) in songs.into_iter().filter(|(_, t)| !known.contains(&t.uri)) {
            let loose = self.list.iter().position(|m| m.loose);
            to = i.filter(|i| *i < self.list.len()).or(loose).unwrap_or_else(|| {
                self.list.push(Mix { name: "Fits no mix yet".into(), songs: Vec::new(), loose: true });
                self.list.len() - 1
            });
            self.list[to].songs.push(Song::new(t));
        }
        self.save();
        self.list.get(to).map_or(String::new(), |m| m.name.clone())
    }

    /// Returns whether the song was there.
    pub fn remove(&mut self, uri: &str) -> bool {
        let had = self.song(uri).is_some();
        if had {
            self.list.iter_mut().for_each(|m| m.songs.retain(|s| s.track.uri != uri));
            self.save();
        }
        had
    }

    fn song(&mut self, uri: &str) -> Option<&mut Song> {
        self.list.iter_mut().flat_map(|m| &mut m.songs).find(|s| s.track.uri == uri)
    }

    /// The song played to the end.
    pub fn played(&mut self, uri: &str) {
        if let Some(s) = self.song(uri) {
            (s.score, s.heard) = ((s.score().max(RESTS) + PLAYED).min(100), now());
            self.save();
        }
    }

    /// The person pressed Next at `ms`. Returns whether the song goes to rest because of it.
    pub fn skipped(&mut self, uri: &str, ms: u64) -> bool {
        let Some(s) = self.song(uri) else { return false };
        let awake = !s.rests();
        s.score = (s.score + if ms < EARLY_MS { SKIPPED_EARLY } else { SKIPPED_LATE }).max(0);
        let out = awake && s.rests();
        self.save();
        out
    }

    /// Takes a song out of the mix, or brings a resting one back. Returns whether it rests now.
    pub fn toggle_rest(&mut self, uri: &str) -> bool {
        let Some(s) = self.song(uri) else { return false };
        let rest = !s.rests();
        (s.score, s.heard) = (if rest { 0 } else { START }, now());
        self.save();
        rest
    }

    /// Made-up scores for the demo.
    pub fn pretend(&mut self) {
        for (i, s) in self.list.iter_mut().flat_map(|m| &mut m.songs).enumerate() {
            s.score = [92, 71, 50, 64, 35, 83, 50, 12, 58, 27][i * 7 % 10];
        }
        self.save();
    }
}

fn write(list: &[Mix]) -> Value {
    let song = |s: &Song| {
        let t = &s.track;
        json!({
            "uri": t.uri, "name": t.name, "artists": t.artists, "artist": t.artist, "album": t.album, "ms": t.ms,
            "art": [t.art.small, t.art.mid, t.art.large], "score": s.score, "heard": s.heard
        })
    };
    let mix =
        |m: &Mix| json!({ "name": m.name, "loose": m.loose, "songs": m.songs.iter().map(song).collect::<Vec<_>>() });
    json!({ "mixes": list.iter().map(mix).collect::<Vec<_>>() })
}

fn read(v: &Value) -> Vec<Mix> {
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let song = |v: &Value| {
        let art = &v["art"];
        let art = Art { small: text(&art[0]), mid: text(&art[1]), large: text(&art[2]) };
        Some(Song {
            track: Track {
                uri: v["uri"].as_str()?.into(),
                name: text(&v["name"]),
                artists: text(&v["artists"]),
                artist: text(&v["artist"]),
                album: text(&v["album"]),
                art,
                ms: v["ms"].as_u64().unwrap_or(0),
            },
            score: v["score"].as_i64().unwrap_or(START as i64) as i32,
            heard: v["heard"].as_u64().unwrap_or(0),
        })
    };
    let mix = |v: &Value| Mix {
        name: text(&v["name"]),
        loose: v["loose"] == true,
        songs: v["songs"].as_array().map_or(Vec::new(), |a| a.iter().filter_map(song).collect()),
    };
    v["mixes"].as_array().map_or(Vec::new(), |a| a.iter().map(mix).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(uri: &str, artist: &str) -> Track {
        Track { uri: uri.into(), artist: artist.into(), ms: 200_000, ..Default::default() }
    }

    fn mixes() -> Mixes {
        let mut m = Mixes::default();
        m.regroup(vec![vec![song("a", "Kiln"), song("b", "Kiln"), song("c", "Orbit")]], vec![song("d", "Fern")]);
        m
    }

    #[test]
    fn three_early_skips_send_a_song_to_rest_and_it_can_come_back() {
        let mut m = mixes();
        assert_eq!(m.list[0].name, "Kiln & Orbit");
        assert!(!m.skipped("a", 5_000) && !m.skipped("a", 5_000));
        assert!(m.skipped("a", 5_000));
        assert_eq!((m.list[0].resting(), m.list[0].songs[2].track.uri.as_str()), (1, "a"));
        assert!(m.list[0].order().iter().all(|t| t.uri != "a"));
        assert!(!m.toggle_rest("a"));
        assert_eq!(m.list[0].order().len(), 3);
    }

    #[test]
    fn time_lowers_a_score_and_a_listen_stops_that() {
        let mut m = mixes();
        m.played("b");
        assert_eq!(m.list[0].songs[0].score(), 60);
        let s = m.song("b").unwrap();
        s.heard -= 29 * DAY;
        assert_eq!(s.score(), 60);
        s.heard -= 200 * DAY;
        assert!(s.rests());
        m.played("b");
        assert_eq!(m.song("b").unwrap().score(), 30);
    }

    #[test]
    fn a_new_sort_keeps_scores_and_names_and_the_file_keeps_all() {
        let mut m = mixes();
        m.list[0].name = "Evenings".into();
        m.played("a");
        m.regroup(vec![vec![song("a", "Kiln"), song("b", "Kiln"), song("d", "Fern")]], vec![]);
        assert_eq!((m.list.len(), m.list[0].name.as_str(), m.list[0].songs[0].score()), (1, "Evenings", 60));
        assert_eq!(m.add(vec![(Some(0), song("e", "Kiln")), (None, song("f", "New"))]), "Fits no mix yet");
        assert_eq!(read(&write(&m.list)), m.list);
    }
}
