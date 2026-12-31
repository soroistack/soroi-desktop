//! Mixes: the liked songs and the songs of the person's playlists, in groups that fit together. Each song has a score that lives on this computer.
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
    pub liked: bool,
    /// It is in a playlist of the person, so it stays when it is no longer liked.
    listed: bool,
}

/// Where the songs of a sort come from.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    /// The titles of the liked songs, and of the songs in the playlists.
    pub liked: HashSet<String>,
    pub listed: HashSet<String>,
    /// The version of each playlist, by its URI. A playlist with the same version needs no second look.
    pub lists: HashMap<String, String>,
}

impl Song {
    fn new(track: Track, seen: &Seen) -> Song {
        let mut s = Song { track, score: START, heard: now(), liked: false, listed: false };
        s.mark(seen);
        s
    }

    fn mark(&mut self, seen: &Seen) {
        let title = self.track.title();
        self.liked |= seen.liked.contains(&title);
        self.listed |= seen.listed.contains(&title);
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
    /// The version of each playlist at the last sort.
    pub lists: HashMap<String, String>,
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
        let v: Value = serde_json::from_str(&text).unwrap_or_default();
        let lists = v["lists"].as_object().into_iter().flatten();
        let lists = lists.filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect();
        Mixes { list: read(&v), lists, keep: true }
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
            std::fs::write(&new, write(&self.list, &self.lists).to_string())?;
            std::fs::rename(new, p)
        };
        if let Err(e) = write() {
            eprintln!("jukebox: cannot save the mixes: {e}");
            soroi_desktop_report::capture(&e);
        }
    }

    pub fn forget(&mut self) {
        self.list.clear();
        self.lists.clear();
        if let Some(p) = path().filter(|_| self.keep) {
            let _ = std::fs::remove_file(p);
        }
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

    /// How much the person likes each artist: more songs and higher scores count more, resting songs not at all.
    pub fn taste(&self) -> HashMap<String, f32> {
        let mut sum: HashMap<String, f32> = HashMap::new();
        for s in self.list.iter().flat_map(|m| &m.songs).filter(|s| !s.rests() && !s.track.artist.is_empty()) {
            *sum.entry(s.track.artist.clone()).or_default() += s.score() as f32 / START as f32;
        }
        sum.values_mut().for_each(|v| *v = v.sqrt());
        sum
    }

    /// Takes new groups. The songs keep their scores, and a mix that stays much the same keeps its name.
    pub fn regroup(&mut self, groups: Vec<Vec<Track>>, rest: Vec<Track>, seen: Seen) {
        let old = std::mem::take(&mut self.list);
        let songs: HashMap<String, &Song> = old.iter().flat_map(|m| &m.songs).map(|s| (s.track.title(), s)).collect();
        let fill = |tracks: Vec<Track>| -> Vec<Song> {
            let keep = |t: Track| {
                let old = songs.get(&t.title());
                let new = Song::new(t, &seen);
                old.map_or(new.clone(), |s| Song { score: s.score, heard: s.heard, ..new })
            };
            tracks.into_iter().map(keep).collect()
        };
        for g in groups {
            let has: HashSet<String> = g.iter().map(Track::title).collect();
            let same = |m: &&Mix| m.songs.iter().filter(|s| has.contains(&s.track.title())).count() * 2 > g.len();
            let name = old.iter().filter(|m| !m.loose).find(same).map_or_else(|| name(&g), |m| m.name.clone());
            self.list.push(Mix { name, songs: fill(g), loose: false });
        }
        if !rest.is_empty() {
            self.list.push(Mix { name: "Fits no mix yet".into(), songs: fill(rest), loose: true });
        }
        self.lists = seen.lists;
        self.save();
    }

    /// The songs that wait for a mix.
    pub fn loose(&self) -> Vec<Track> {
        self.list.iter().filter(|m| m.loose).flat_map(|m| &m.songs).map(|s| s.track.clone()).collect()
    }

    /// Adds new songs, each to its mix. A song that waited for a mix moves there with its score.
    /// Returns the name of the mix the last one went to.
    pub fn add(&mut self, songs: Vec<(Option<usize>, Track)>, seen: Seen) -> String {
        self.list.iter_mut().flat_map(|m| &mut m.songs).for_each(|s| s.mark(&seen));
        let known = self.known();
        let mut to = 0;
        for (i, t) in songs {
            let loose = self.list.iter().position(|m| m.loose);
            if known.contains(&t.title()) {
                if let Some((i, l)) = i.filter(|i| *i < self.list.len()).zip(loose).filter(|(i, l)| i != l)
                    && let Some(at) = self.list[l].songs.iter().position(|s| s.track.title() == t.title())
                {
                    let song = self.list[l].songs.remove(at);
                    self.list[i].songs.push(song);
                    to = i;
                }
                continue;
            }
            to = i.filter(|i| *i < self.list.len()).or(loose).unwrap_or_else(|| {
                self.list.push(Mix { name: "Fits no mix yet".into(), songs: Vec::new(), loose: true });
                self.list.len() - 1
            });
            self.list[to].songs.push(Song::new(t, &seen));
        }
        let name = self.list.get(to).map_or(String::new(), |m| m.name.clone());
        // The loose songs are always the last mix, so the numbers of the others stay.
        self.list.retain(|m| !m.loose || !m.songs.is_empty());
        self.lists = seen.lists;
        self.save();
        name
    }

    /// The song is liked now, or no longer. Without a like it stays only when a playlist has it.
    /// Returns whether that changed a mix.
    pub fn like(&mut self, uri: &str, on: bool) -> bool {
        let mut songs = self.list.iter_mut().flat_map(|m| &mut m.songs);
        let Some(s) = songs.find(|s| s.track.uri == uri).filter(|s| s.liked != on) else { return false };
        s.liked = on;
        self.list.iter_mut().for_each(|m| m.songs.retain(|s| s.liked || s.listed));
        self.save();
        true
    }

    /// The song of a mix, also when another release of it plays.
    fn song(&mut self, t: &Track) -> Option<&mut Song> {
        let title = t.title();
        self.list.iter_mut().flat_map(|m| &mut m.songs).find(|s| s.track.uri == t.uri || s.track.title() == title)
    }

    /// The song played to the end.
    pub fn played(&mut self, t: &Track) {
        if let Some(s) = self.song(t) {
            (s.score, s.heard) = ((s.score().max(RESTS) + PLAYED).min(100), now());
            self.save();
        }
    }

    /// The person pressed Next at `ms`. Returns whether the song goes to rest because of it.
    pub fn skipped(&mut self, t: &Track, ms: u64) -> bool {
        let Some(s) = self.song(t) else { return false };
        let awake = !s.rests();
        s.score = (s.score + if ms < EARLY_MS { SKIPPED_EARLY } else { SKIPPED_LATE }).max(0);
        let out = awake && s.rests();
        self.save();
        out
    }

    /// Whether skips alone brought the song so low. Time does not count, because the person may hear it on another device.
    pub fn tired(&mut self, t: &Track) -> bool {
        self.song(t).is_some_and(|s| s.score < RESTS)
    }

    /// Gives a song the score of a new one.
    pub fn wake(&mut self, t: &Track) {
        if let Some(s) = self.song(t) {
            (s.score, s.heard) = (START, now());
            self.save();
        }
    }

    /// Takes a song out of the mix, or brings a resting one back. Returns whether it rests now.
    pub fn toggle_rest(&mut self, t: &Track) -> bool {
        let Some(s) = self.song(t) else { return false };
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

/// A song for a file.
pub fn pack(t: &Track) -> Value {
    json!({
        "uri": t.uri, "name": t.name, "artists": t.artists, "artist": t.artist, "album": t.album, "ms": t.ms,
        "art": [t.art.small, t.art.mid, t.art.large], "artist_uri": t.artist_uri, "album_uri": t.album_uri
    })
}

pub fn unpack(v: &Value) -> Option<Track> {
    let text = |v: &Value| v.as_str().unwrap_or("").to_string();
    let art = &v["art"];
    Some(Track {
        uri: v["uri"].as_str()?.into(),
        name: text(&v["name"]),
        artists: text(&v["artists"]),
        artist: text(&v["artist"]),
        album: text(&v["album"]),
        art: Art { small: text(&art[0]), mid: text(&art[1]), large: text(&art[2]) },
        ms: v["ms"].as_u64().unwrap_or(0),
        artist_uri: text(&v["artist_uri"]),
        album_uri: text(&v["album_uri"]),
    })
}

fn write(list: &[Mix], lists: &HashMap<String, String>) -> Value {
    let song = |s: &Song| {
        let mut v = pack(&s.track);
        (v["score"], v["heard"], v["liked"], v["listed"]) =
            (json!(s.score), json!(s.heard), json!(s.liked), json!(s.listed));
        v
    };
    let mix =
        |m: &Mix| json!({ "name": m.name, "loose": m.loose, "songs": m.songs.iter().map(song).collect::<Vec<_>>() });
    json!({ "mixes": list.iter().map(mix).collect::<Vec<_>>(), "lists": lists })
}

fn read(v: &Value) -> Vec<Mix> {
    let song = |v: &Value| {
        Some(Song {
            track: unpack(v)?,
            score: v["score"].as_i64().unwrap_or(START as i64) as i32,
            heard: v["heard"].as_u64().unwrap_or(0),
            // The first version had only liked songs, and did not write this down.
            liked: v["liked"] != false,
            listed: v["listed"] == true,
        })
    };
    let mix = |v: &Value| Mix {
        name: v["name"].as_str().unwrap_or("").into(),
        loose: v["loose"] == true,
        songs: v["songs"].as_array().map_or(Vec::new(), |a| a.iter().filter_map(song).collect()),
    };
    v["mixes"].as_array().map_or(Vec::new(), |a| a.iter().map(mix).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(uri: &str, artist: &str) -> Track {
        Track { uri: uri.into(), name: uri.into(), artist: artist.into(), ms: 200_000, ..Default::default() }
    }

    fn liked(songs: &[Track]) -> Seen {
        Seen { liked: songs.iter().map(Track::title).collect(), ..Default::default() }
    }

    fn mixes() -> Mixes {
        let mut m = Mixes::default();
        let (group, rest) = (vec![song("a", "Kiln"), song("b", "Kiln"), song("c", "Orbit")], vec![song("d", "Fern")]);
        let seen = liked(&[group.clone(), rest.clone()].concat());
        m.regroup(vec![group], rest, seen);
        m
    }

    #[test]
    fn three_early_skips_send_a_song_to_rest_and_it_can_come_back() {
        let (mut m, a) = (mixes(), song("a", "Kiln"));
        assert_eq!(m.list[0].name, "Kiln & Orbit");
        assert!(!m.skipped(&a, 5_000) && !m.skipped(&a, 5_000));
        assert!(!m.tired(&a) && m.skipped(&a, 5_000) && m.tired(&a));
        assert_eq!((m.list[0].resting(), m.list[0].songs[2].track.uri.as_str()), (1, "a"));
        assert!(m.list[0].order().iter().all(|t| t.uri != "a"));
        assert!(!m.toggle_rest(&a));
        assert_eq!(m.list[0].order().len(), 3);
    }

    #[test]
    fn time_lowers_a_score_and_a_listen_stops_that() {
        let (mut m, b) = (mixes(), song("b", "Kiln"));
        m.played(&b);
        assert_eq!(m.list[0].songs[0].score(), 60);
        let s = m.song(&b).unwrap();
        s.heard -= 29 * DAY;
        assert_eq!(s.score(), 60);
        s.heard -= 200 * DAY;
        assert!(s.rests());
        // It rests in the mix, but nobody skipped it. So no playlist loses it.
        assert!(!m.tired(&b));
        m.played(&b);
        assert_eq!(m.song(&b).unwrap().score(), 30);
    }

    #[test]
    fn a_new_sort_keeps_scores_and_names_and_the_file_keeps_all() {
        let mut m = mixes();
        m.list[0].name = "Evenings".into();
        m.played(&song("a", "Kiln"));
        // Another release of the song has another URI.
        let again = Track { uri: "a2".into(), ..song("a", "Kiln") };
        let group = vec![again, song("b", "Kiln"), song("d", "Fern")];
        let seen = liked(&group);
        m.regroup(vec![group], vec![], seen);
        assert_eq!((m.list.len(), m.list[0].name.as_str(), m.list[0].songs[0].score()), (1, "Evenings", 60));
        let new = vec![(Some(0), song("e", "Kiln")), (None, song("f", "New")), (Some(0), song("a", "Kiln"))];
        assert_eq!(m.add(new, Seen::default()), "Fits no mix yet");
        assert_eq!(m.list[0].songs.len(), 4);
        // Later it is clear where the waiting song goes. Then nothing waits any more.
        m.played(&song("f", "New"));
        assert_eq!(m.add(vec![(Some(0), song("f", "New"))], Seen::default()), "Evenings");
        assert_eq!((m.list.len(), m.list[0].songs.len(), m.list[0].songs[1].score()), (1, 5, 60));
        assert_eq!(read(&write(&m.list, &m.lists)), m.list);
    }

    #[test]
    fn a_song_from_a_playlist_stays_without_a_like() {
        let mut m = mixes();
        let listed = HashSet::from([song("a", "Kiln").title(), song("p", "Kiln").title()]);
        m.add(vec![(Some(0), song("p", "Kiln"))], Seen { listed, ..Default::default() });
        assert!(m.like("a", false) && m.like("b", false));
        // Spotify says that a playlist song is not liked each time it plays. That is no news.
        assert!(!m.like("p", false));
        let left: HashSet<&str> = m.list[0].songs.iter().map(|s| s.track.uri.as_str()).collect();
        assert_eq!(left, HashSet::from(["a", "c", "p"]));
    }
}
