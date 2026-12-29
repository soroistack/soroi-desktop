//! Made-up music for `--demo`: a player that answers every command like Spotify does, without a network or a sound.

use std::collections::HashSet;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, ColorImage};

use crate::drops::{Drops, Gone};
use crate::fresh::Fresh;
use crate::mixes::{Mixes, Seen};
use crate::model::{Art, Cmd, Collection, Device, Event, LIKED, Now, Queue, Repeat, Shelf, Source, Start, Track};

/// Artist, album, songs with their length in seconds.
type Record = (&'static str, &'static str, [(&'static str, u64); 5]);

const RECORDS: [Record; 10] = [
    (
        "Marta Linde",
        "Harbour Lights",
        [
            ("Last Ferry Out", 224),
            ("Salt on the Railing", 198),
            ("Harbour Lights", 251),
            ("Two Coats in October", 207),
            ("Signal Hill", 186),
        ],
    ),
    (
        "Orbit Club",
        "Paper Planets",
        [
            ("Paper Planets", 212),
            ("Launch Window", 178),
            ("Gravity Is a Habit", 243),
            ("Soft Landing", 201),
            ("Everyone Waves at Satellites", 266),
        ],
    ),
    (
        "Kiln",
        "Slow Machinery",
        [
            ("Belt Drive", 334),
            ("Slow Machinery", 402),
            ("Clay", 289),
            ("Night Shift, Part Two", 371),
            ("Cooling Down", 305),
        ],
    ),
    (
        "Aino Vesk",
        "North Window",
        [
            ("North Window", 172),
            ("Letters I Kept", 195),
            ("Snow on the Piano", 164),
            ("Upstairs Neighbour", 188),
            ("A Room With Good Light", 221),
        ],
    ),
    (
        "Night Depot",
        "Tram 4",
        [("Tram 4", 236), ("Copper Wire", 215), ("Doors Closing", 193), ("End of the Line", 278), ("Empty Seats", 204)],
    ),
    (
        "The Quiet Engine",
        "Low Tide",
        [
            ("Low Tide", 257),
            ("Driftwood Choir", 231),
            ("Counting Boats", 209),
            ("Warm Current", 246),
            ("What the Sea Left Here", 298),
        ],
    ),
    (
        "Odessa Ray",
        "Velvet Static",
        [
            ("Velvet Static", 199),
            ("Channel Zero", 183),
            ("Say It in Neon", 217),
            ("Rewind Me", 191),
            ("Late Show", 226),
        ],
    ),
    (
        "Fern & Follow",
        "Green Rooms",
        [
            ("Moss", 158),
            ("Green Rooms", 203),
            ("Watering Day", 176),
            ("The Tallest One", 189),
            ("Leaves, Then Light", 234),
        ],
    ),
    (
        "Halden Trio",
        "Long Division",
        [
            ("Long Division", 318),
            ("Remainder One", 287),
            ("Carry the Two", 264),
            ("Even Numbers", 299),
            ("Blue Chalk", 341),
        ],
    ),
    (
        "Juno Park",
        "Small Hours",
        [
            ("Small Hours", 242),
            ("Fridge Light", 168),
            ("Half Asleep on the Phone", 213),
            ("Someone Else's Jumper", 197),
            ("Birds Already", 229),
        ],
    ),
];

/// Name, and how it picks its songs: the first one, the step to the next, and the count.
const PLAYLISTS: [(&str, usize, usize, usize); 8] = [
    ("Deep work", 10, 7, 34),
    ("Friday, office speakers", 5, 3, 42),
    ("Slow mornings", 15, 11, 26),
    ("Night drive to Haapsalu", 20, 9, 31),
    ("Rainy tram", 46, 13, 18),
    ("Kitchen, loud", 30, 3, 29),
    ("Summer cabin", 35, 17, 38),
    ("Songs to finish things to", 40, 19, 22),
];

fn art(n: usize) -> Art {
    Art { small: format!("demo:{n}:80"), mid: format!("demo:{n}:320"), large: format!("demo:{n}:640") }
}

fn song(i: usize) -> Track {
    let i = i % 50;
    let (artist, album, songs) = &RECORDS[i / 5];
    let (name, secs) = songs[i % 5];
    Track {
        uri: format!("spotify:track:demo{i}"),
        name: name.into(),
        artists: artist.to_string(),
        artist: artist.to_string(),
        album: album.to_string(),
        art: art(i / 5),
        ms: secs * 1000,
        artist_uri: format!("spotify:artist:demo{}", i / 5),
        album_uri: format!("spotify:album:demo{}", i / 5),
    }
}

fn artist(n: usize) -> Collection {
    Collection {
        uri: format!("spotify:artist:demo{n}"),
        name: RECORDS[n].0.into(),
        art: art(n + RECORDS.len()),
        ..Default::default()
    }
}

/// Playlists that others made. Their songs load only when they play, like the ones by Spotify do.
fn foreign() -> Vec<Collection> {
    let names = ["Fresh this Friday", "Quiet focus", "Back to the 90s", "Rain and piano", "Run faster", "Nordic indie"];
    let one = |(i, name): (usize, &&str)| Collection {
        uri: format!("spotify:playlist:by{i}"),
        name: name.to_string(),
        by: "Spotify".into(),
        art: art([6, 2, 1, 3, 4, 8][i]),
        ..Default::default()
    };
    names.iter().enumerate().map(one).collect()
}

fn shows() -> Vec<Collection> {
    let show = |(i, name, by, count): (usize, &str, &str, usize)| Collection {
        uri: format!("spotify:show:demo{i}"),
        name: name.into(),
        by: by.into(),
        count,
        art: art(i),
    };
    [(8, "Long Division, the Podcast", "Halden Trio", 41), (4, "Night Trams of Europe", "Mari Kask", 18)]
        .map(show)
        .to_vec()
}

fn albums() -> Vec<Collection> {
    let album = |(n, (artist, album, _)): (usize, &Record)| Collection {
        uri: format!("spotify:album:demo{n}"),
        name: album.to_string(),
        by: artist.to_string(),
        count: 5,
        art: art(n),
    };
    RECORDS.iter().enumerate().map(album).collect()
}

fn playlists() -> Vec<Collection> {
    let list = |(n, (name, first, _, count)): (usize, &(&str, usize, usize, usize))| Collection {
        uri: format!("spotify:playlist:demo{n}"),
        name: name.to_string(),
        by: "You".into(),
        count: *count,
        art: art(first / 5),
    };
    PLAYLISTS.iter().enumerate().map(list).collect()
}

fn home() -> Vec<Shelf> {
    let (albums, lists) = (albums(), playlists());
    let from = |c: &Collection| (c.uri.clone(), albums[0].clone());
    let recent = [&lists[3], &albums[9], &lists[1], &albums[2], &albums[6], &lists[4], &albums[1], &lists[0]];
    let mut recent: Vec<_> = recent
        .into_iter()
        .map(|c| if c.uri.contains("album") { (String::new(), c.clone()) } else { from(c) })
        .collect();
    recent.insert(2, (LIKED.into(), albums[0].clone()));
    let pick = |at: &[usize]| at.iter().map(|&n| albums[n].clone()).collect::<Vec<_>>();
    vec![
        Shelf::Recent(recent),
        Shelf::Songs((0..20).map(|i| song(i * 17 + 3)).collect()),
        Shelf::Artists([5, 0, 8, 3, 9, 2, 6, 4, 1, 7].map(artist).to_vec()),
        Shelf::Latest(pick(&[5, 3, 8, 0, 4, 7, 9, 2])),
        Shelf::New(pick(&[7, 4, 1, 6, 0, 3, 5, 8])),
        Shelf::Spotify(foreign()),
    ]
}

fn devices() -> Vec<Device> {
    [("Desk laptop", "Computer"), ("Office speakers", "Speaker"), ("Phone", "Smartphone"), ("Living room TV", "TV")]
        .iter()
        .enumerate()
        .map(|(i, (name, kind))| Device {
            id: i.to_string(),
            name: name.to_string(),
            kind: kind.to_string(),
            active: i == 1,
        })
        .collect()
}

/// The records whose songs fit together. The last one stands alone.
const SCENES: [&[usize]; 5] = [&[0, 3, 7, 9], &[1, 6], &[2, 4], &[5], &[8]];

fn record(t: &Track) -> usize {
    t.uri.trim_start_matches("spotify:track:demo").parse::<usize>().unwrap_or(0) / 5
}

/// The songs in groups that fit together, and the ones without a group.
fn sorted(songs: &[Track]) -> (Vec<Vec<Track>>, Vec<Track>) {
    let of = |s: &&[usize]| songs.iter().filter(|t| s.contains(&record(t))).cloned().collect::<Vec<Track>>();
    let mut groups: Vec<Vec<Track>> = SCENES.iter().map(of).collect();
    let rest = groups.pop().unwrap_or_default();
    (groups, rest)
}

fn liked() -> Vec<Track> {
    (0..37).map(|i| song(i * 13 + 2)).collect()
}

fn listed(n: usize) -> Vec<Track> {
    let (_, first, step, count) = PLAYLISTS[n % PLAYLISTS.len()];
    (0..count).map(|i| song(first + i * step)).collect()
}

/// What the mixes come from: the liked songs and a part of one playlist, so that some songs are left to find.
fn library(liked: &[Track]) -> (Vec<Track>, Seen) {
    let list = listed(4)[..6].to_vec();
    let lists = playlists().into_iter().map(|p| (p.uri, "1".into())).collect();
    let titles = |songs: &[Track]| songs.iter().map(Track::title).collect::<HashSet<String>>();
    let seen = Seen { liked: titles(liked), listed: titles(&list), lists };
    let more = list.into_iter().filter(|t| !seen.liked.contains(&t.title()));
    (liked.iter().cloned().chain(more).collect(), seen)
}

/// The mixes the demo opens with.
pub fn mixes() -> Mixes {
    let mut m = Mixes::default();
    let (songs, seen) = library(&liked());
    let (groups, rest) = sorted(&songs);
    m.regroup(groups, rest, seen);
    m.pretend();
    m
}

/// A made-up playlist of other people: every song of the records that go with the artist.
fn people(artist: &str) -> Vec<Vec<Track>> {
    let scene = SCENES.iter().find(|s| s.iter().any(|&r| RECORDS[r].0 == artist));
    scene.map(|s| (0..50).map(song).filter(|t| s.contains(&record(t))).collect()).into_iter().collect()
}

/// What Jukebox knows about new songs when the demo opens.
pub fn fresh() -> Fresh {
    let mut f = Fresh::default();
    RECORDS.iter().take(8).for_each(|r| f.looked(r.0, people(r.0)));
    f
}

/// One playlist loses the songs that the person skips, and has lost 2.
pub fn drops() -> Drops {
    let list = "spotify:playlist:demo3";
    let mut d = Drops::default();
    d.allowed = true;
    d.turn(list, true);
    [(12, 4), (44, 9)].into_iter().for_each(|(i, at)| d.add(Gone { list: list.into(), track: song(i), at }));
    d
}

struct Demo {
    ctx: egui::Context,
    tx: Sender<Event>,
    now: Now,
    /// Songs the person queued. They play before `rest`.
    queued: Vec<Track>,
    /// What is left of the playlist, and what already played.
    rest: Vec<Track>,
    /// `rest` comes from a radio.
    radio: bool,
    past: Vec<Track>,
    liked: Vec<Track>,
    devices: Vec<Device>,
}

pub fn spawn(ctx: egui::Context, tx: Sender<Event>) -> Sender<Cmd> {
    let (cmd, rx) = channel();
    let mut d = Demo {
        ctx,
        tx,
        now: Now::default(),
        queued: Vec::new(),
        rest: Vec::new(),
        radio: false,
        past: Vec::new(),
        liked: liked(),
        devices: devices(),
    };
    std::thread::spawn(move || {
        d.first();
        d.run(rx);
    });
    cmd
}

impl Demo {
    fn send(&self, e: Event) {
        let _ = self.tx.send(e);
        self.ctx.request_repaint();
    }

    /// The state the window opens with: a song in the middle of a playlist.
    fn first(&mut self) {
        let list = self.songs("spotify:playlist:demo3");
        self.now.context = "spotify:playlist:demo3".into();
        self.now.volume = Some(62);
        self.now.device = Some(self.devices[1].clone());
        self.past = list[..2].to_vec();
        self.rest = list[3..].to_vec();
        self.start(list[2].clone());
        self.now.ms = 83_000;
        self.send(Event::Name("Demo".into()));
        self.send(Event::Playlists(playlists()));
        self.tell();
    }

    fn run(&mut self, rx: Receiver<Cmd>) {
        loop {
            let left = self.now.track.as_ref().map_or(0, |t| t.ms.saturating_sub(self.now.position()));
            let wait = if self.now.playing { Duration::from_millis(left) } else { Duration::from_secs(3600) };
            match rx.recv_timeout(wait) {
                Ok(c) => self.command(c),
                Err(RecvTimeoutError::Timeout) if self.now.playing => {
                    if self.now.repeat == Repeat::One {
                        self.command(Cmd::Seek(0));
                    } else {
                        self.command(Cmd::Next);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn songs(&self, key: &str) -> Vec<Track> {
        let n = key.trim_start_matches(|c: char| !c.is_ascii_digit()).parse::<usize>().unwrap_or(0);
        if key == LIKED {
            self.liked.clone()
        } else if !key.starts_with("spotify:playlist:") {
            (n * 5..n * 5 + 5).map(song).collect()
        } else {
            listed(n)
        }
    }

    fn start(&mut self, t: Track) {
        self.now.track = Some(t);
        (self.now.ms, self.now.at, self.now.playing) = (0, Instant::now(), true);
    }

    fn next(&mut self) {
        if self.queued.is_empty() && self.rest.is_empty() {
            self.rest = std::mem::take(&mut self.past);
            self.rest.extend(self.now.track.take());
        }
        self.past.extend(self.now.track.take());
        let from = if self.queued.is_empty() { &mut self.rest } else { &mut self.queued };
        let t = from.remove(0);
        self.start(t);
    }

    fn command(&mut self, c: Cmd) {
        self.now.apply(&c);
        match c {
            Cmd::Next => self.next(),
            Cmd::Skip(n) => (0..n).for_each(|_| self.next()),
            Cmd::Prev => {
                // Like Spotify: the first press goes to the start of the song.
                match self.past.pop() {
                    Some(t) if self.now.position() < 3000 => {
                        self.rest.splice(0..0, self.now.track.take());
                        self.start(t);
                    }
                    t => {
                        self.past.extend(t);
                        (self.now.ms, self.now.at) = (0, Instant::now());
                    }
                }
            }
            Cmd::Shuffle(on) => {
                let list = self.songs(&self.now.context);
                let here = list.iter().position(|t| Some(t) == self.now.track.as_ref());
                if on {
                    (1..self.rest.len()).for_each(|i| self.rest.swap(i, i * 7919 % (i + 1)));
                } else if let Some(i) = here {
                    self.rest = list[i + 1..].to_vec();
                }
            }
            Cmd::Device(id) => {
                self.devices.iter_mut().for_each(|d| d.active = d.id == id);
                self.now.device = self.devices.iter().find(|d| d.active).cloned();
                self.send(Event::Devices(self.devices.clone()));
            }
            Cmd::Start(Start { context, uris, at, .. }) => {
                let mut list: Vec<Track> = match &context {
                    Some(c) => self.songs(c),
                    None => (0..50).map(song).filter(|t| uris.contains(&t.uri)).collect(),
                };
                if context.is_none() {
                    list.sort_by_key(|t| uris.iter().position(|u| *u == t.uri));
                }
                let i = list.iter().position(|t| Some(&t.uri) == at.as_ref()).unwrap_or(0);
                if i < list.len() {
                    self.radio = false;
                    self.rest = list.split_off(i + 1);
                    let t = list.remove(i);
                    self.past = list;
                    self.now.context = context.unwrap_or_default();
                    self.start(t);
                }
            }
            Cmd::Radio { uri, ms } => {
                let Some(seed) = (0..50).map(song).find(|t| t.uri == uri) else { return };
                let near = SCENES.iter().find(|s| s.contains(&record(&seed))).unwrap_or(&SCENES[0]);
                let picked = (0..50).map(|i| song(i * 7 + 3)).filter(|t| t.uri != uri && near.contains(&record(t)));
                (self.rest, self.radio) = (picked.collect(), true);
                self.past.extend(self.now.track.take().filter(|t| t.uri != uri));
                self.now.context = uri;
                self.start(seed);
                self.now.ms = ms;
            }
            Cmd::Enqueue(t) => {
                self.send(Event::Done { title: "In the queue".into(), detail: t.name.clone() });
                self.queued.push(t);
            }
            Cmd::Save { uri, on } => {
                self.liked.retain(|t| t.uri != uri);
                if let Some(t) = (0..50).map(song).find(|t| on && t.uri == uri) {
                    self.liked.insert(0, t);
                }
                self.send(Event::Saved { uri, on });
            }
            Cmd::LoadDevices => return self.send(Event::Devices(self.devices.clone())),
            Cmd::LoadPlaylists => return self.send(Event::Playlists(playlists())),
            Cmd::LoadHome => return home().into_iter().for_each(|s| self.send(Event::Home(s))),
            Cmd::LoadArtist(uri) => {
                let n = uri.trim_start_matches("spotify:artist:demo").parse::<usize>().unwrap_or(0);
                let dated = |(i, year): (usize, &str)| Collection { by: year.into(), ..albums()[i % 10].clone() };
                let single = |(i, year): (usize, &str)| {
                    let t = song(n * 5 + i);
                    Collection { uri: t.album_uri, name: t.name, by: year.into(), count: 1, art: art((n + 2 * i) % 10) }
                };
                return self.send(Event::Artist {
                    who: artist(n),
                    albums: vec![dated((n, "2026"))],
                    singles: [(1, "2026"), (3, "2025"), (4, "2024")].map(single).to_vec(),
                });
            }
            Cmd::Load { key, .. } if key.starts_with("spotify:playlist:by") => {
                return self.send(Event::SongsFailed { key, error: "Not found".into() });
            }
            Cmd::Link { id, uri } => {
                let to = Collection { uri, name: "A list from a link".into(), art: art(5), ..Default::default() };
                return self.send(Event::Linked { id, to });
            }
            Cmd::Load { key, offset } => {
                let all = self.songs(&key);
                let tracks = all.iter().skip(offset).take(50).cloned().collect();
                return self.send(Event::Songs { key, offset, tracks, total: all.len() });
            }
            Cmd::Sort { all: true, .. } => {
                let (tx, ctx, (songs, seen)) = (self.tx.clone(), self.ctx.clone(), library(&self.liked));
                std::thread::spawn(move || {
                    for text in (1..=8).map(|n| format!("Reading your playlists: {n} of 8")) {
                        let _ = tx.send(Event::Sorting(text));
                        ctx.request_repaint();
                        std::thread::sleep(Duration::from_millis(250));
                    }
                    let (groups, rest) = sorted(&songs);
                    let _ = tx.send(Event::Sorted { groups, rest, seen });
                    ctx.request_repaint();
                });
                return;
            }
            Cmd::Sort { known, mixes, .. } => {
                let scene = |a: &String| SCENES.iter().find(|s| s.iter().any(|&r| RECORDS[r].0 == *a));
                let home = |t: &Track| {
                    let s = SCENES.iter().position(|s| s.contains(&record(t))).filter(|s| *s < SCENES.len() - 1)?;
                    mixes.iter().position(|m| m.iter().any(|a| scene(a) == Some(&SCENES[s])))
                };
                let (mut songs, seen) = library(&self.liked);
                songs.retain(|t| !known.contains(&t.title()));
                return self.send(Event::Placed { songs: songs.into_iter().map(|t| (home(&t), t)).collect(), seen });
            }
            Cmd::Drop { list, track } => {
                if let Some(at) = self.songs(&list).iter().position(|t| t.uri == track.uri) {
                    self.send(Event::Dropped(Gone { list, track, at }));
                }
                return;
            }
            Cmd::PutBack(g) => return self.send(Event::PutBack(g)),
            Cmd::Look(artists) => {
                let looked = |artist: String| Event::Looked { lists: people(&artist), artist };
                artists.into_iter().map(looked).for_each(|e| self.send(e));
                return self.send(Event::LookEnded(None));
            }
            Cmd::Find { id, text } => {
                let words: Vec<String> = text.to_lowercase().split_whitespace().map(str::to_string).collect();
                let hit = |s: String| words.iter().all(|w| s.to_lowercase().contains(w));
                let tracks = (0..50).map(song).filter(|t| hit(format!("{} {} {}", t.name, t.artists, t.album)));
                let all = [albums(), (0..10).map(artist).collect(), [playlists(), foreign()].concat(), shows()];
                let lists =
                    all.map(|l| l.into_iter().filter(|c| hit(format!("{} {}", c.name, c.by))).take(10).collect());
                return self.send(Event::Found { id, tracks: tracks.take(10).collect(), lists });
            }
            _ => {}
        }
        self.tell();
    }

    fn tell(&self) {
        self.send(Event::Now(Box::new(self.now.clone())));
        let next: Vec<Track> = self.queued.iter().chain(&self.rest).take(30).cloned().collect();
        let of = |i: usize| match i < self.queued.len() {
            true => Source::Added,
            false if self.radio => Source::Radio,
            false => Source::List,
        };
        let from = (0..next.len()).map(of).collect();
        self.send(Event::Queue(Queue { next, from, before: self.past.iter().rev().take(20).cloned().collect() }));
        if let Some(t) = &self.now.track {
            let on = self.liked.iter().any(|l| l.uri == t.uri);
            self.send(Event::Saved { uri: t.uri.clone(), on });
        }
    }
}

/// Paints the made-up cover "<record>:<size>".
pub fn cover(name: &str) -> Option<ColorImage> {
    let (n, size) = name.split_once(':')?;
    let (n, size) = (n.parse::<usize>().ok()?, size.parse::<usize>().ok()?);
    let at = |i: usize| (i as f32 + 0.5) / size as f32;
    let px = (0..size * size).map(|i| paint(n, at(i % size), at(i / size), 1.0 / size as f32));
    Some(ColorImage::new([size, size], px.collect()))
}

fn mix(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    let k = k.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k)
}

fn rgb(v: u32) -> [f32; 3] {
    [v >> 16 & 255, v >> 8 & 255, v & 255].map(|c| c as f32)
}

/// One pixel of a cover. `x` and `y` go from 0 to 1, and `e` is the width of a pixel, for smooth edges.
fn paint(n: usize, x: f32, y: f32, e: f32) -> Color32 {
    // 1 inside a shape and 0 outside, from the signed distance to its edge.
    let inside = |d: f32| (0.5 - d / e).clamp(0.0, 1.0);
    let disc = |cx: f32, cy: f32, r: f32| inside((x - cx).hypot(y - cy) - r);
    let bar = |x0: f32, x1: f32| inside((x0 - x).max(x - x1));
    let c = match n {
        // The sun behind the sea.
        0 => {
            let sky = mix(rgb(0x1f2a52), rgb(0xe88a6a), y * 1.5);
            let c = mix(sky, rgb(0xffd9a0), disc(0.5, 0.52, 0.2));
            let mut c = mix(c, rgb(0x16254a), inside(0.6 - y));
            for i in 0..5 {
                let (w, line) = (0.17 - i as f32 * 0.028, 0.65 + i as f32 * 0.06);
                c = mix(c, rgb(0xf0a37c), inside(((x - 0.5).abs() - w).max((y - line).abs() - 0.008)));
            }
            c
        }
        // Planets cut from paper.
        1 => {
            let mut c = rgb(0xf3e6d0);
            for (cx, cy, r, v) in [
                (0.36, 0.42, 0.27, 0xd9573f),
                (0.7, 0.66, 0.17, 0x2f6f73),
                (0.74, 0.25, 0.08, 0xe9b44c),
                (0.2, 0.82, 0.06, 0x2b2d42),
            ] {
                c = mix(c, rgb(v), disc(cx, cy, r));
            }
            let (dx, dy) = (x - 0.36, y - 0.42);
            let ring = (dx * 0.94 + dy * 0.34).hypot((dy * 0.94 - dx * 0.34) * 3.6);
            let front = dy * 0.94 - dx * 0.34 > 0.0 || ring > 0.38;
            if front { mix(c, rgb(0x2b2d42), inside((ring - 0.385).abs() - 0.012)) } else { c }
        }
        // Machine stripes that grow thinner.
        2 => {
            let mut c = rgb(0x23201f);
            for i in 0..7 {
                let (t, w) = (0.1 + i as f32 * 0.12, 0.085 - i as f32 * 0.011);
                let v = if i == 3 { rgb(0xe2583e) } else { rgb(0xd8cbb8) };
                c = mix(c, v, inside((t - y).max(y - t - w).max(0.1 - x).max(x - 0.9)));
            }
            c
        }
        // An arched window.
        3 => {
            let arch = |r: f32| {
                let top = (x - 0.5).hypot(y - 0.42) - r;
                let body = ((x - 0.5).abs() - r).max(0.42 - y).max(y - 0.82 - (r - 0.24));
                inside(if y < 0.42 { top } else { body })
            };
            let c = mix(rgb(0x3d4f6b), rgb(0xe9eef2), arch(0.28));
            let c = mix(c, mix(rgb(0xb9d3e6), rgb(0xf6d9b8), (y - 0.2) * 1.6), arch(0.24));
            let cross = inside((x - 0.5).abs() - 0.012).max(inside((y - 0.5).abs() - 0.012));
            mix(c, rgb(0xe9eef2), cross * arch(0.24))
        }
        // Tram wires at night.
        4 => {
            let c = mix(rgb(0x101a2c), rgb(0x2a3f5f), y);
            let mut c = mix(c, rgb(0xf2c14e), disc(0.68, 0.66, 0.13));
            for (a, b) in [(0.15, 0.34), (0.3, 0.2), (0.52, 0.06), (0.82, -0.16)] {
                c = mix(c, rgb(0xc7d3e3), inside((y - a - b * x).abs() - 0.006));
            }
            c
        }
        // Low waves.
        5 => {
            let mut c = rgb(0xe9dcc3);
            for (i, v) in [0x9fc3bd, 0x5f9ea0, 0x34707c, 0x1d4656].into_iter().enumerate() {
                let i = i as f32;
                let top = 0.36 + i * 0.15 + (x * 7.0 + i * 1.9).sin() * 0.035;
                c = mix(c, rgb(v), inside(top - y));
            }
            mix(c, rgb(0xe27d5f), disc(0.72, 0.2, 0.08))
        }
        // Dots that swell across the cover.
        6 => {
            let (cx, cy) = ((x * 9.0).floor(), (y * 9.0).floor());
            let r = 0.008 + 0.045 * (1.0 - ((cx - 5.2).hypot(cy - 3.4) / 7.0).min(1.0));
            let c = mix(rgb(0x5b1a5e), rgb(0x1f1147), y);
            mix(c, mix(rgb(0xff6f91), rgb(0xffc15e), x), disc((cx + 0.5) / 9.0, (cy + 0.5) / 9.0, r))
        }
        // Leaves.
        7 => {
            let mut c = rgb(0xdfe8cf);
            for (cx, cy, a, v) in [
                (0.32, 0.36, 0.8f32, 0x3f7d4e),
                (0.68, 0.34, 2.3, 0x7fb069),
                (0.34, 0.7, 2.4, 0x7fb069),
                (0.68, 0.7, 0.75, 0x265c42),
            ] {
                let (s, co) = a.sin_cos();
                let (u, w) = ((x - cx) * co + (y - cy) * s, (y - cy) * co - (x - cx) * s);
                let leaf = u.hypot(w + 0.16).max(u.hypot(w - 0.16)) - 0.27;
                c = mix(c, rgb(v), inside(leaf));
                c = mix(c, rgb(0xdfe8cf), inside((w.abs() - 0.004).max(u.abs() - 0.17)));
            }
            c
        }
        // Quarter circles on a grid.
        8 => {
            let (gx, gy) = ((x * 3.0).floor(), (y * 3.0).floor());
            let k = (gx * 2.0 + gy * 3.0) as usize;
            let (u, w) = (x * 3.0 - gx, y * 3.0 - gy);
            let (u, w) = [(u, w), (1.0 - u, w), (u, 1.0 - w), (1.0 - u, 1.0 - w)][k % 4];
            let pair = [(0x20304f, 0xf4d58d), (0xbf4342, 0xf2e8cf), (0xf2e8cf, 0x20304f)][k % 3];
            mix(rgb(pair.0), rgb(pair.1), inside((u.hypot(w) - 0.92) / 3.0))
        }
        // The moon and lit windows.
        9 => {
            let c = mix(rgb(0x2d2a55), rgb(0x6a5a93), y);
            let moon = disc(0.62, 0.3, 0.15) * (1.0 - disc(0.55, 0.26, 0.14));
            let mut c = mix(c, rgb(0xf7ecd0), moon);
            for (i, top) in [0.62, 0.5, 0.7, 0.56].into_iter().enumerate() {
                let x0 = 0.06 + i as f32 * 0.22;
                c = mix(c, rgb(0x17152f), bar(x0, x0 + 0.205).min(inside(top - y)));
                let lit = bar(x0 + 0.06, x0 + 0.1).min(inside((y - top - 0.1).abs() - 0.025));
                c = mix(c, rgb(0xf5b95f), if i % 2 == 1 { lit } else { 0.0 });
            }
            c
        }
        // The artists: a head and shoulders in two colors.
        _ => {
            let (back, front) = [
                (0xe8a87c, 0x3b2f4a),
                (0x2f6f73, 0xf3e6d0),
                (0xb9b4c7, 0x2a2438),
                (0x274060, 0xf4c095),
                (0xd9573f, 0x2b1d2e),
                (0x4d7c8a, 0x14213d),
                (0x6d2e46, 0xf2c6b4),
                (0x7a9e7e, 0x1f2f28),
                (0xf4d58d, 0x20304f),
                (0x574b90, 0xf7d6e0),
            ][n % 10];
            let lean = (n % 3) as f32 * 0.05 - 0.05;
            let c = mix(rgb(back), rgb(front), (y - 0.4) * 0.35);
            let body = inside(((x - 0.5) * 0.82).hypot(y - 1.06) - 0.36);
            let head = inside(((x - 0.5 - lean) * 1.18).hypot(y - 0.42) - 0.2);
            let neck = bar(0.42 + lean * 0.5, 0.58 + lean * 0.5).min(inside((y - 0.65).abs() - 0.12));
            mix(c, rgb(front), body.max(head).max(neck))
        }
    };
    Color32::from_rgb(c[0] as u8, c[1] as u8, c[2] as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queued_songs_play_before_the_rest_of_the_playlist() {
        let (tx, rx) = channel();
        let cmd = spawn(egui::Context::default(), tx);
        let playing = |rx: &Receiver<Event>| {
            rx.iter().find_map(|e| if let Event::Now(n) = e { n.track.map(|t| t.uri) } else { None }).unwrap()
        };
        let first = playing(&rx);
        cmd.send(Cmd::Enqueue(song(49))).unwrap();
        assert_eq!(playing(&rx), first);
        cmd.send(Cmd::Next).unwrap();
        assert_eq!(playing(&rx), song(49).uri);
        cmd.send(Cmd::Prev).unwrap();
        assert_eq!(playing(&rx), first);
    }
}
