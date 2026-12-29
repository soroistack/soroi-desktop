//! New songs for the person, picked on this computer. People put songs that fit together in one playlist, and Spotify puts them
//! in one radio. So a song that stands there next to the artists the person plays a lot is a good guess.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::SystemTime;

use serde_json::{Value, json};

use crate::mixes::{pack, unpack};
use crate::model::Track;
use crate::near::{self, Sets};

/// The key of these songs among the lists.
pub const KEY: &str = "new";
pub const NAME: &str = "New for you";

/// How many songs it shows, and how many of them one artist gets.
const SHOWN: usize = 40;
const PER_ARTIST: usize = 2;
/// The best songs that stay in the file.
const MOST: usize = 1500;
/// How many artists one look asks about, and when an artist is due again.
const ARTISTS: usize = 10;
const AGAIN: u64 = 30 * DAY;
const DAY: u64 = 24 * 3600;
/// A song this tired goes away for good: 2 early skips, or 4 listens without a like.
const GONE: u64 = 4;
const EARLY_MS: u64 = 30_000;

#[derive(Clone, Debug, PartialEq)]
struct Found {
    track: Track,
    /// The playlists and radios it stands in, by their key in `sets`.
    lists: Vec<String>,
    /// Rises with every listen, so that other songs come up.
    tired: u64,
}

#[derive(Default)]
pub struct Fresh {
    songs: Vec<Found>,
    /// The artists of each playlist and radio.
    sets: Sets,
    /// The titles that must not come back, each with its artist.
    gone: HashMap<String, String>,
    /// When Jukebox last looked for playlists with an artist. Unix seconds.
    asked: HashMap<String, u64>,
    /// The songs to show, the best first, each with the reason.
    pub picks: Vec<(Track, String)>,
    /// False for the demo, which writes no files.
    pub keep: bool,
}

fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn path() -> Option<PathBuf> {
    Some(dirs::data_local_dir()?.join("jukebox").join("new.json"))
}

impl Fresh {
    pub fn load() -> Fresh {
        let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        Fresh { sets: near::load(), keep: true, ..read(&serde_json::from_str(&text).unwrap_or_default()) }
    }

    fn save(&self) {
        let Some(p) = path().filter(|_| self.keep) else { return };
        if let Err(e) = std::fs::write(&p, write(self).to_string()) {
            eprintln!("jukebox: cannot save {}: {e}", p.display());
        }
    }

    pub fn forget(&mut self) {
        if let Some(p) = path().filter(|_| self.keep) {
            let _ = std::fs::remove_file(p);
        }
        *self = Fresh { keep: self.keep, ..Default::default() };
    }

    /// The artists to look for playlists with: the ones the person likes most, and first the ones without a mix.
    pub fn due(&self, taste: &HashMap<String, f32>, loose: &HashSet<String>) -> Vec<String> {
        let worth = |a: &str| taste[a] * if loose.contains(a) { 2.0 } else { 1.0 };
        let old = |a: &&String| self.asked.get(*a).is_none_or(|t| now().saturating_sub(*t) > AGAIN);
        let mut all: Vec<&String> = taste.keys().filter(old).collect();
        all.sort_by(|a, b| worth(b).total_cmp(&worth(a)).then(a.cmp(b)));
        all.into_iter().take(ARTISTS).cloned().collect()
    }

    /// Whether the last look was today.
    pub fn is_new(&self) -> bool {
        self.asked.values().max().is_some_and(|t| now().saturating_sub(*t) < DAY)
    }

    /// Takes the playlists other people made with this artist.
    pub fn looked(&mut self, artist: &str, lists: Vec<Vec<Track>>) {
        self.asked.insert(artist.into(), now());
        for (i, songs) in lists.into_iter().enumerate() {
            self.add(format!("people:{artist}:{i}"), songs);
        }
        self.save();
    }

    /// Takes the songs of a radio.
    pub fn heard_radio(&mut self, seed: &Track, songs: Vec<Track>) {
        self.add(format!("radio:{}", seed.uri), songs);
        self.save();
    }

    fn add(&mut self, key: String, songs: Vec<Track>) {
        self.songs.iter_mut().for_each(|s| s.lists.retain(|l| *l != key));
        let set = Sets::from([(key.clone(), near::artists(songs.iter()))]);
        if self.keep {
            near::remember(set.clone());
        }
        self.sets.extend(set);
        let mut at: HashMap<String, usize> = self.songs.iter().enumerate().map(|(i, s)| (s.track.title(), i)).collect();
        for track in songs.into_iter().filter(|t| t.uri.starts_with("spotify:track:")) {
            let i = *at.entry(track.title()).or_insert(self.songs.len());
            if i == self.songs.len() {
                self.songs.push(Found { track, lists: Vec::new(), tired: 0 });
            }
            if !self.songs[i].lists.contains(&key) {
                self.songs[i].lists.push(key.clone());
            }
        }
    }

    /// Picks the songs to show. `taste` says how much the person likes each artist, and `known` has the titles they have.
    pub fn pick(&mut self, taste: &HashMap<String, f32>, known: &HashSet<String>) {
        self.songs.retain(|s| {
            let title = s.track.title();
            !s.lists.is_empty() && !known.contains(&title) && !self.gone.contains_key(&title)
        });
        let like = |a: &String| taste.get(a).copied().unwrap_or(0.0);
        // Two liked artists in a short playlist say more than two in a long one.
        let worth = |names: &Vec<String>| names.iter().map(like).sum::<f32>() / (names.len().max(1) as f32).sqrt();
        let worth: HashMap<&String, f32> = self.sets.iter().map(|(k, names)| (k, worth(names))).collect();
        let score = |s: &Found| {
            let bad = self.gone.values().filter(|a| **a == s.track.artist).count() as i32;
            let sum: f32 = s.lists.iter().filter_map(|l| worth.get(l)).sum();
            sum * 0.5f32.powi(bad) / (1 + s.tired) as f32
        };
        let mut all: Vec<(f32, Found)> = std::mem::take(&mut self.songs).into_iter().map(|s| (score(&s), s)).collect();
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        all.truncate(MOST);
        let mut count: HashMap<&str, usize> = HashMap::new();
        let few = all.iter().filter(|(score, s)| {
            let n = count.entry(&s.track.artist).or_default();
            *n += 1;
            *score > 0.0 && *n <= PER_ARTIST
        });
        self.picks = few.take(SHOWN).map(|(_, s)| (s.track.clone(), why(s, &self.sets, taste))).collect();
        self.songs = all.into_iter().map(|(_, s)| s).collect();
        self.save();
    }

    /// The song played to the end, or the person pressed Next at `skipped`.
    pub fn count(&mut self, t: &Track, skipped: Option<u64>) {
        let title = t.title();
        let Some(s) = self.songs.iter_mut().find(|s| s.track.title() == title) else { return };
        s.tired += if skipped.is_some_and(|ms| ms < EARLY_MS) { GONE / 2 } else { 1 };
        if s.tired >= GONE {
            self.gone.insert(title, t.artist.clone());
        }
        self.save();
    }

    /// The person does not want this song. Songs by its artist sink too.
    pub fn drop(&mut self, t: &Track) {
        let title = t.title();
        self.picks.retain(|(p, _)| p.title() != title);
        self.gone.insert(title, t.artist.clone());
        self.save();
    }

    pub fn why(&self, uri: &str) -> &str {
        self.picks.iter().find(|(t, _)| t.uri == uri).map_or("", |(_, why)| why)
    }
}

/// The two best liked artists it stands next to.
fn why(s: &Found, sets: &Sets, taste: &HashMap<String, f32>) -> String {
    let near = s.lists.iter().filter_map(|l| sets.get(l)).flatten().filter(|a| **a != s.track.artist);
    let mut by: HashMap<&String, f32> = HashMap::new();
    near.for_each(|a| *by.entry(a).or_default() += taste.get(a).copied().unwrap_or(0.0));
    let mut by: Vec<(&String, f32)> = by.into_iter().filter(|(_, w)| *w > 0.0).collect();
    by.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
    let names: Vec<&str> = by.iter().take(2).map(|(a, _)| a.as_str()).collect();
    if names.is_empty() { format!("More by {}", s.track.artist) } else { format!("Next to {}", names.join(" and ")) }
}

fn write(f: &Fresh) -> Value {
    let song = |s: &Found| {
        let mut v = pack(&s.track);
        (v["lists"], v["tired"]) = (json!(s.lists), json!(s.tired));
        v
    };
    json!({ "songs": f.songs.iter().map(song).collect::<Vec<_>>(), "gone": f.gone, "asked": f.asked })
}

fn read(v: &Value) -> Fresh {
    let song = |v: &Value| {
        let lists = v["lists"].as_array()?.iter().filter_map(|l| Some(l.as_str()?.to_string())).collect();
        Some(Found { track: unpack(v)?, lists, tired: v["tired"].as_u64().unwrap_or(0) })
    };
    let map = |v: &Value| v.as_object().cloned().unwrap_or_default().into_iter();
    Fresh {
        songs: v["songs"].as_array().map_or(Vec::new(), |a| a.iter().filter_map(song).collect()),
        gone: map(&v["gone"]).filter_map(|(k, v)| Some((k, v.as_str()?.to_string()))).collect(),
        asked: map(&v["asked"]).filter_map(|(k, v)| Some((k, v.as_u64()?))).collect(),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(artist: &str, name: &str) -> Track {
        let uri = format!("spotify:track:{name}");
        Track { uri, name: name.into(), artist: artist.into(), ..Default::default() }
    }

    fn names(f: &Fresh) -> Vec<&str> {
        f.picks.iter().map(|(t, _)| t.name.as_str()).collect()
    }

    #[test]
    fn songs_next_to_the_best_liked_artists_come_first() {
        let taste = HashMap::from([("Kiln".to_string(), 3.0), ("Fern".to_string(), 1.0)]);
        let known = HashSet::from([song("Kiln", "k").title()]);
        let mut f = Fresh::default();
        let kiln = [song("Kiln", "k"), song("New", "n1"), song("New", "n2"), song("New", "n3"), song("Kiln", "k2")];
        f.looked("Kiln", vec![kiln.to_vec()]);
        f.looked("Fern", vec![vec![song("Fern", "f"), song("Other", "o")]]);
        f.pick(&taste, &known);
        // The song they have is out, and one artist gets 2 places.
        assert_eq!(names(&f), ["n1", "n2", "k2", "f", "o"]);
        assert_eq!((f.why("spotify:track:n1"), f.why("spotify:track:k2")), ("Next to Kiln", "More by Kiln"));
        f.drop(&song("New", "n1"));
        f.count(&song("Kiln", "k2"), Some(4_000));
        f.count(&song("Kiln", "k2"), Some(4_000));
        f.pick(&taste, &known);
        assert_eq!(names(&f), ["n2", "n3", "f", "o"]);
        assert_eq!(f.due(&taste, &HashSet::new()), Vec::<String>::new());
        let back = read(&write(&f));
        assert_eq!((back.songs, back.gone, back.asked), (f.songs, f.gone, f.asked));
    }
}
