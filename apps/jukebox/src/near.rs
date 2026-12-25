//! What fits together, from ListenBrainz: open data about which artists and songs people play in one sitting.
//! It gets the names of artists and songs, and nothing about the person.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};

use crate::api::agent;
use crate::model::Track;

const BASE: &str = "https://labs.api.listenbrainz.org";
const ARTISTS: &str = "session_based_days_7500_session_300_contribution_5_threshold_10_limit_100_filter_True_skip_30";
const SONGS: &str = "session_based_days_7500_session_300_contribution_5_threshold_15_limit_50_skip_30";
/// Groups join while their artists are at least this alike on average.
const ALIKE: f32 = 0.25;
/// A small group, or a new song, joins the best mix from here on.
const FITS: f32 = 0.05;
/// A group with fewer songs is no mix of its own.
const SMALL: usize = 8;

/// The artists people play next to an artist, with how often. The artist itself comes first.
pub type Near = Vec<(String, u32)>;

fn ask(path: &str, body: Value) -> Result<Vec<Value>, String> {
    for _ in 0..3 {
        let sent = agent().post(format!("{BASE}/{path}/json")).content_type("application/json").send(body.to_string());
        let mut resp = sent.map_err(|e| format!("no connection to ListenBrainz: {e}"))?;
        let status = resp.status().as_u16();
        if status == 429 {
            let wait = resp.headers().get("x-ratelimit-reset-in").and_then(|v| v.to_str().ok()?.parse::<u64>().ok());
            std::thread::sleep(Duration::from_secs(wait.unwrap_or(5).clamp(1, 30)));
            continue;
        }
        if status >= 300 {
            return Err(format!("ListenBrainz answered {status}"));
        }
        let text = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
        return serde_json::from_str(&text).map_err(|_| "ListenBrainz sent something else".into());
    }
    Err("ListenBrainz is busy".into())
}

/// The title without what Spotify adds to it, like " - Remastered 2011" and " (feat. Somebody)".
fn plain(title: &str) -> &str {
    let end = [" - ", " (feat.", " (with ", " [feat."].iter().filter_map(|s| title.find(s)).min();
    title[..end.unwrap_or(title.len())].trim()
}

/// The ids of the songs and of their artists. None for a song ListenBrainz does not know.
fn ids(songs: &[&Track]) -> Result<Vec<Option<(String, String)>>, String> {
    let mut out = vec![None; songs.len()];
    for (n, part) in songs.chunks(50).enumerate() {
        let names = part.iter().map(|t| json!({ "artist_credit_name": t.artist, "recording_name": plain(&t.name) }));
        for v in ask("acr-lookup", names.collect())? {
            let id = |v: &Value| v.as_str().map(str::to_string);
            if let Some(i) = v["index"].as_u64()
                && let Some(slot) = out.get_mut(n * 50 + i as usize)
            {
                *slot = id(&v["recording_mbid"]).zip(id(&v["artist_mbids"][0]));
            }
        }
    }
    Ok(out)
}

/// Finds a song whose title is written in another way there. It takes two requests, so only the misses use it.
fn search(t: &Track) -> Result<Option<(String, String)>, String> {
    let rows = ask("recording-search", json!([{ "query": format!("{} {}", t.artist, plain(&t.name)) }]))?;
    let by = |r: &&Value| r["artist_credit_name"].as_str().is_some_and(|a| a.to_lowercase() == t.artist.to_lowercase());
    let Some(name) = rows.iter().find(by).and_then(|r| r["recording_name"].as_str()) else { return Ok(None) };
    let known = Track { artist: t.artist.clone(), name: name.into(), ..Default::default() };
    Ok(ids(&[&known])?.remove(0))
}

fn path() -> Option<PathBuf> {
    Some(dirs::data_local_dir()?.join("jukebox").join("near.json"))
}

pub fn forget() {
    if let Some(p) = path() {
        let _ = std::fs::remove_file(p);
    }
}

fn load() -> HashMap<String, Near> {
    let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let v: Value = serde_json::from_str(&text).unwrap_or_default();
    let near = |v: &Value| -> Near {
        let pairs = v.as_array().map_or(&[][..], |a| a).iter();
        pairs.filter_map(|p| Some((p[0].as_str()?.to_string(), p[1].as_u64()? as u32))).collect()
    };
    v.as_object().map_or(HashMap::new(), |o| o.iter().map(|(k, v)| (k.clone(), near(v))).collect())
}

fn save(all: &HashMap<String, Near>) {
    if let Some(p) = path()
        && let Err(e) = std::fs::write(&p, json!(all).to_string())
    {
        eprintln!("jukebox: cannot save {}: {e}", p.display());
    }
}

/// Learns the artists of the songs. It asks once per artist, and keeps the answers on this computer.
/// `tell` gets the count of artists that are done, and of all.
pub fn learn(songs: &[Track], tell: impl Fn(usize, usize)) -> Result<HashMap<String, Near>, String> {
    let mut all = load();
    let mut new: Vec<&Track> = Vec::new();
    let mut seen: HashMap<&str, usize> = HashMap::new();
    for t in songs.iter().filter(|t| !t.artist.is_empty() && !all.contains_key(&t.artist)) {
        let n = seen.entry(&t.artist).or_default();
        *n += 1;
        // Another song helps when the first one is not known.
        if *n <= 3 {
            new.push(t);
        }
    }
    let count = seen.len();
    let mut found: HashMap<String, Option<String>> = HashMap::new();
    for (t, id) in new.iter().zip(ids(&new)?) {
        let slot = found.entry(t.artist.clone()).or_default();
        *slot = slot.take().or(id.map(|i| i.1));
    }
    for (i, (name, mut id)) in found.into_iter().enumerate() {
        tell(i, count);
        if id.is_none()
            && let Some(t) = new.iter().find(|t| t.artist == name)
        {
            id = search(t)?.map(|i| i.1);
        }
        // One artist per request: for several, the answer names each neighbour only once.
        let rows = match &id {
            Some(id) => ask("similar-artists", json!([{ "artist_mbids": [id], "algorithm": ARTISTS }]))?,
            None => Vec::new(),
        };
        let pair = |v: &Value| Some((v["artist_mbid"].as_str()?.to_string(), v["score"].as_u64()? as u32));
        let mut near: Near = rows.iter().filter_map(pair).collect();
        let top = near.iter().map(|n| n.1).max().unwrap_or(1);
        if let Some(id) = id {
            near.insert(0, (id, top));
        }
        all.insert(name, near);
        if i % 20 == 19 {
            save(&all);
        }
    }
    save(&all);
    Ok(all)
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
    let mut songs: Vec<Vec<Track>> = by.into_iter().map(|(_, s)| s).collect();
    let mut out: Vec<Vec<Track>> =
        groups.iter().map(|g| g.iter().flat_map(|&a| std::mem::take(&mut songs[a])).collect()).collect();
    out.sort_by_key(|g| std::cmp::Reverse(g.len()));
    let rest = out.iter().position(|g| g.len() < SMALL).map_or(Vec::new(), |i| out.split_off(i));
    (out, rest.into_iter().flatten().collect())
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

/// Songs people play next to these ones, the best first. Each comes as the Spotify ids it may have.
pub fn similar(seeds: &[Track]) -> Result<Vec<Vec<String>>, String> {
    let mut found = ids(&seeds.iter().collect::<Vec<_>>())?;
    if found.iter().all(Option::is_none)
        && let Some(t) = seeds.first()
    {
        found = vec![search(t)?];
    }
    let seeds: Vec<String> = found.into_iter().flatten().map(|i| i.0).collect();
    let next_to = |s: &String| ask("similar-recordings", json!([{ "recording_mbids": [s], "algorithm": SONGS }]));
    let answers: Vec<Result<Vec<Value>, String>> = std::thread::scope(|scope| {
        let all: Vec<_> = seeds.iter().map(|s| scope.spawn(move || next_to(s))).collect();
        all.into_iter().map(|t| t.join().unwrap_or(Err("the search stopped".into()))).collect()
    });
    let mut score: HashMap<String, f64> = HashMap::new();
    for rows in answers {
        let rows = rows?;
        let top = rows.iter().filter_map(|r| r["score"].as_f64()).fold(1.0, f64::max);
        for r in &rows {
            if let Some(id) = r["recording_mbid"].as_str() {
                *score.entry(id.into()).or_default() += r["score"].as_f64().unwrap_or(0.0) / top;
            }
        }
    }
    let used: HashSet<String> = seeds.into_iter().collect();
    let mut all: Vec<(String, f64)> = score.into_iter().filter(|(id, _)| !used.contains(id)).collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    all.truncate(50);
    if all.is_empty() {
        return Ok(Vec::new());
    }
    let rows = ask("spotify-id-from-mbid", all.iter().map(|(id, _)| json!({ "recording_mbid": id })).collect())?;
    let ids = |mbid: &String| -> Vec<String> {
        let row = rows.iter().find(|r| r["recording_mbid"] == **mbid);
        let ids = row.and_then(|r| r["spotify_track_ids"].as_array()).map_or(&[][..], |a| a);
        ids.iter().filter_map(|i| i.as_str().map(str::to_string)).collect()
    };
    Ok(all.iter().map(|(id, _)| ids(id)).filter(|i| !i.is_empty()).collect())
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
        let all = all.into_iter().chain([songs("Juno", 2), songs("Nobody", 3)]).flatten().collect();
        let (groups, rest) = group(all, &scenes());
        let who = |g: &[Track]| {
            let mut a: Vec<String> = g.iter().map(|t| t.artist.clone()).collect();
            a.sort();
            a.dedup();
            a.join(" ")
        };
        assert_eq!(groups.iter().map(|g| who(g)).collect::<Vec<_>>(), ["Juno Kiln Orbit", "Fern Marta"]);
        assert_eq!((who(&rest).as_str(), rest.len()), ("Nobody", 3));
    }

    #[test]
    fn a_new_song_goes_to_the_mix_it_fits() {
        let mixes = [vec!["Marta".to_string()], vec!["Kiln".to_string(), "Kiln".to_string()]];
        let new = [songs("Fern", 1), songs("Orbit", 1), songs("Kiln", 1), songs("Nobody", 1)].concat();
        assert_eq!(place(&new, &mixes, &scenes()), [Some(0), Some(1), Some(1), None]);
    }

    #[test]
    fn a_title_loses_what_spotify_adds() {
        assert_eq!(plain("Bohemian Rhapsody - Remastered 2011"), "Bohemian Rhapsody");
        assert_eq!(plain("Get Lucky (feat. Pharrell Williams)"), "Get Lucky");
        assert_eq!(plain("(I Can't Get No) Satisfaction"), "(I Can't Get No) Satisfaction");
    }
}
