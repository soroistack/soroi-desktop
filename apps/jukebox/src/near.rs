//! What fits together. Artists are near each other when they share a playlist of the person, or a radio: the songs that
//! Spotify's player picks after a song. Jukebox remembers those names on this computer and sends them nowhere.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;

use serde_json::json;

use crate::model::Track;

/// Groups join while their artists are at least this alike on average.
const ALIKE: f32 = 0.25;
/// A small group, or a new song, joins the best mix from here on.
const FITS: f32 = 0.05;
/// A group with fewer songs is no mix of its own.
const SMALL: usize = 8;
/// A playlist with more artists is a pile of everything, and says nothing about them.
const WIDE: usize = 150;

/// The artists of each playlist and radio, by its URI. The URI of a radio starts with "radio:".
pub type Sets = HashMap<String, Vec<String>>;
/// The artists near an artist, with how much. The artist itself comes first.
pub type Near = Vec<(String, u32)>;

fn path() -> Option<PathBuf> {
    Some(dirs::data_local_dir()?.join("jukebox").join("together.json"))
}

pub fn forget() {
    if let Some(p) = path() {
        let _ = std::fs::remove_file(p);
    }
}

pub fn load() -> Sets {
    let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .and_then(|v| {
            let names = |v: &serde_json::Value| {
                v.as_array().map_or(Vec::new(), |a| a.iter().filter_map(|n| Some(n.as_str()?.to_string())).collect())
            };
            Some(v.as_object()?.iter().map(|(k, v)| (k.clone(), names(v))).collect())
        })
        .unwrap_or_default()
}

/// The artists of these songs, each once.
pub fn artists<'a>(songs: impl Iterator<Item = &'a Track>) -> Vec<String> {
    let mut seen = HashSet::new();
    songs.filter(|t| !t.artist.is_empty() && seen.insert(&t.artist)).map(|t| t.artist.clone()).collect()
}

/// Adds playlists and radios to the file, and returns all of them.
pub fn remember(new: Sets) -> Sets {
    // The window adds radios while a sort adds playlists.
    static FILE: Mutex<()> = Mutex::new(());
    let _one = FILE.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = load();
    all.extend(new);
    if let Some(p) = path() {
        if let Err(e) = std::fs::write(&p, json!(all).to_string()) {
            eprintln!("jukebox: cannot save {}: {e}", p.display());
        }
        // Version 0.1 kept answers from ListenBrainz here.
        let _ = std::fs::remove_file(p.with_file_name("near.json"));
    }
    all
}

/// How near the artists are to each other. A short list says more than a long one.
pub fn near(sets: &Sets) -> HashMap<String, Near> {
    let mut by: HashMap<&str, HashMap<&str, u32>> = HashMap::new();
    for names in sets.values().filter(|n| n.len() > 1 && n.len() <= WIDE) {
        let weight = (1000 / names.len()) as u32;
        for a in names {
            let row = by.entry(a).or_default();
            names.iter().filter(|b| *b != a).for_each(|b| *row.entry(b).or_default() += weight);
        }
    }
    let one = |(name, row): (&str, HashMap<&str, u32>)| {
        let top = row.values().max().copied().unwrap_or(1);
        let near = std::iter::once((name, top)).chain(row).map(|(n, w)| (n.to_string(), w));
        (name.to_string(), near.collect())
    };
    by.into_iter().map(one).collect()
}

/// How alike each two artists are, from 0 to 1, as rows of one table. Artists are alike when the same others play
/// next to them. A neighbour that everybody has counts little.
fn table(near: &[&Near]) -> Vec<Vec<f32>> {
    let n = near.len();
    let mut by: HashMap<&str, Vec<(usize, f32)>> = HashMap::new();
    for (i, a) in near.iter().enumerate() {
        let top = (1.0 + a.iter().map(|x| x.1).max().unwrap_or(1) as f32).ln();
        for (id, score) in a.iter() {
            by.entry(id).or_default().push((i, (1.0 + *score as f32).ln() / top));
        }
    }
    let mut size = vec![0.0f32; n];
    for has in by.values_mut() {
        let rare = ((1.0 + n as f32) / has.len() as f32).ln();
        for (i, w) in has {
            *w *= rare;
            size[*i] += *w * *w;
        }
    }
    let mut out = vec![vec![0.0f32; n]; n];
    for has in by.values() {
        for (i, a) in has {
            for (j, b) in has {
                out[*i][*j] += a * b / (size[*i] * size[*j]).sqrt().max(f32::MIN_POSITIVE);
            }
        }
    }
    out
}

/// Puts the songs into groups that fit together, the biggest first. Returns the groups and the songs without one.
/// The songs of one artist stay together.
pub fn group(songs: Vec<Track>, near: &HashMap<String, Near>) -> (Vec<Vec<Track>>, Vec<Track>) {
    // No mix takes more songs than this, so a big library gets more mixes and not longer ones.
    let most = (songs.len() / 12).max(60);
    let mut by: Vec<(String, Vec<Track>)> = Vec::new();
    let mut at: HashMap<String, usize> = HashMap::new();
    for t in songs {
        let i = *at.entry(t.artist.clone()).or_insert_with(|| {
            by.push((t.artist.clone(), Vec::new()));
            by.len() - 1
        });
        by[i].1.push(t);
    }
    let none = Near::new();
    let nears: Vec<&Near> = by.iter().map(|(a, _)| near.get(a).unwrap_or(&none)).collect();
    let mut like = table(&nears);
    let mut groups: Vec<Vec<usize>> = (0..by.len()).map(|i| vec![i]).collect();
    let mut count: Vec<usize> = by.iter().map(|(_, s)| s.len()).collect();
    // Joins the two groups that are most alike, again and again.
    loop {
        let mut best = (ALIKE, None);
        for x in 0..groups.len() {
            for y in x + 1..groups.len() {
                if like[x][y] > best.0 && count[x] + count[y] <= most {
                    best = (like[x][y], Some((x, y)));
                }
            }
        }
        let Some((x, y)) = best.1 else { break };
        join(&mut like, &mut groups, &mut count, x, y);
    }
    // The small ones go to the big one they fit best.
    while let Some(y) = (0..groups.len()).find(|&i| count[i] < SMALL && best_big(&like, &count, i).is_some()) {
        let x = best_big(&like, &count, y).unwrap_or(0);
        join(&mut like, &mut groups, &mut count, x, y);
    }
    // Songs of one artist nobody knows are no mix of their own.
    let is_mix = |g: &Vec<usize>, n: usize| n >= SMALL && g.iter().any(|&a| nears[a].len() > 1);
    let mix: Vec<bool> = groups.iter().zip(&count).map(|(g, n)| is_mix(g, *n)).collect();
    let mut songs: Vec<Vec<Track>> = by.into_iter().map(|(_, s)| s).collect();
    let (mut out, mut rest) = (Vec::new(), Vec::new());
    for (g, mix) in groups.iter().zip(mix) {
        let mine: Vec<Track> = g.iter().flat_map(|&a| std::mem::take(&mut songs[a])).collect();
        if mix { out.push(mine) } else { rest.extend(mine) }
    }
    out.sort_by_key(|g| std::cmp::Reverse(g.len()));
    (out, rest)
}

fn best_big(like: &[Vec<f32>], count: &[usize], i: usize) -> Option<usize> {
    let big = (0..count.len()).filter(|&g| g != i && count[g] >= SMALL && like[i][g] > FITS);
    big.max_by(|&a, &b| like[i][a].total_cmp(&like[i][b]))
}

/// Joins group `y` into `x`, and keeps the averages right.
fn join(like: &mut Vec<Vec<f32>>, groups: &mut Vec<Vec<usize>>, count: &mut Vec<usize>, x: usize, y: usize) {
    let (a, b) = (groups[x].len() as f32, groups[y].len() as f32);
    let mean: Vec<f32> = like[x].iter().zip(&like[y]).map(|(p, q)| (p * a + q * b) / (a + b)).collect();
    like.iter_mut().zip(&mean).for_each(|(row, m)| row[x] = *m);
    like[x] = mean;
    let gone = groups.swap_remove(y);
    // When `x` was the last one, it now has the number of `y`. `x` is smaller in the first loop, but not in the second.
    let x = if x == groups.len() { y } else { x };
    groups[x].extend(gone);
    let more = count.swap_remove(y);
    count[x] += more;
    like.swap_remove(y);
    like.iter_mut().for_each(|r| {
        r.swap_remove(y);
    });
}

/// The mix each song fits best. `mixes` has the artist of every song in every mix.
pub fn place(songs: &[Track], mixes: &[Vec<String>], near: &HashMap<String, Near>) -> Vec<Option<usize>> {
    let mut names: Vec<&str> = songs.iter().map(|t| t.artist.as_str()).collect();
    names.extend(mixes.iter().flatten().map(String::as_str));
    names.sort();
    names.dedup();
    let none = Near::new();
    let nears: Vec<&Near> = names.iter().map(|a| near.get(*a).unwrap_or(&none)).collect();
    let like = table(&nears);
    let at = |name: &str| names.binary_search(&name).unwrap_or(0);
    let best = |t: &Track| {
        let home = |m: &Vec<String>| m.iter().filter(|a| **a == t.artist).count();
        // An artist that is in a mix already goes there again.
        if let Some(i) = (0..mixes.len()).max_by_key(|&i| home(&mixes[i])).filter(|&i| home(&mixes[i]) > 0) {
            return Some(i);
        }
        let me = at(&t.artist);
        let fit = |m: &Vec<String>| m.iter().map(|a| like[me][at(a)]).sum::<f32>() / m.len().max(1) as f32;
        let fits = mixes.iter().map(fit).enumerate().filter(|(_, f)| *f > FITS);
        fits.max_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
    };
    songs.iter().map(best).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn songs(artist: &str, n: usize) -> Vec<Track> {
        let song = |i| Track { uri: format!("{artist}{i}"), artist: artist.into(), ..Default::default() };
        (0..n).map(song).collect()
    }

    /// Two scenes with shared neighbours, one artist that fits the first a little, and one nobody knows.
    fn scenes() -> HashMap<String, Near> {
        let near = |own: &str, ids: &[&str]| {
            let mut n: Near = vec![(own.into(), 900)];
            n.extend(ids.iter().map(|i| (i.to_string(), 500)));
            n
        };
        HashMap::from([
            ("Kiln".into(), near("k", &["a", "b", "c", "o"])),
            ("Orbit".into(), near("o", &["a", "b", "c", "k"])),
            ("Marta".into(), near("m", &["x", "y", "z", "f"])),
            ("Fern".into(), near("f", &["x", "y", "z", "m"])),
            ("Juno".into(), near("j", &["a", "q", "r", "s"])),
            ("Nobody".into(), Near::new()),
        ])
    }

    #[test]
    fn songs_that_fit_together_share_a_group() {
        let all = [songs("Kiln", 6), songs("Marta", 5), songs("Orbit", 7), songs("Fern", 5)];
        let all = all.into_iter().chain([songs("Juno", 2), songs("Nobody", 9)]).flatten().collect();
        let (groups, rest) = group(all, &scenes());
        let who = |g: &[Track]| {
            let mut a: Vec<String> = g.iter().map(|t| t.artist.clone()).collect();
            a.sort();
            a.dedup();
            a.join(" ")
        };
        assert_eq!(groups.iter().map(|g| who(g)).collect::<Vec<_>>(), ["Juno Kiln Orbit", "Fern Marta"]);
        assert_eq!((who(&rest).as_str(), rest.len()), ("Nobody", 9));
    }

    #[test]
    fn a_new_song_goes_to_the_mix_it_fits() {
        let mixes = [vec!["Marta".to_string()], vec!["Kiln".to_string(), "Kiln".to_string()]];
        let new = [songs("Fern", 1), songs("Orbit", 1), songs("Kiln", 1), songs("Nobody", 1)].concat();
        assert_eq!(place(&new, &mixes, &scenes()), [Some(0), Some(1), Some(1), None]);
    }

    #[test]
    fn artists_of_one_playlist_or_radio_are_near() {
        let list = |a: &[&str]| a.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        let sets = Sets::from([
            ("spotify:playlist:night".into(), list(&["Kiln", "Orbit"])),
            ("radio:spotify:track:1".into(), list(&["Kiln", "Orbit", "Fern"])),
            // Everything the person ever liked says nothing about what fits together.
            ("spotify:playlist:all".into(), (0..WIDE + 1).map(|i| i.to_string()).collect()),
        ]);
        let near = near(&sets);
        let score = |a: &str, b: &str| near[a].iter().find(|n| n.0 == b).map_or(0, |n| n.1);
        assert!(score("Kiln", "Orbit") > score("Kiln", "Fern") && score("Kiln", "Fern") > 0);
        assert_eq!((near["Kiln"][0].0.as_str(), near.contains_key("7")), ("Kiln", false));
    }
}
