//! The background thread that asks Spotify what plays and sends the commands. With a sign-in it uses the Web API.
//! Without one, or when the Web API refuses, it uses the Spotify client on this computer.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::api::{self, Api, Error};
use crate::drops::Gone;
use crate::local::Local;
use crate::mixes::Seen;
use crate::model::{Cmd, Collection, Event, LIKED, Now, Queue, Shelf, Source, Start, Track, kind};
use crate::{near, sound};

/// Spotify needs a moment before the player state shows a command.
const SETTLE: Duration = Duration::from_millis(600);

pub fn spawn(ctx: egui::Context, api: Option<Api>, tx: Sender<Event>) -> Sender<Cmd> {
    let (cmd, rx) = channel();
    std::thread::spawn(move || {
        Player { api, local: None, here: None, queue: Queue::default(), uri: String::new(), out: Out { ctx, tx } }
            .run(rx)
    });
    cmd
}

#[derive(Clone)]
struct Out {
    ctx: egui::Context,
    tx: Sender<Event>,
}

impl Out {
    fn send(&self, e: Event) {
        let _ = self.tx.send(e);
        self.ctx.request_repaint();
    }

    fn failed(&self, title: &str, e: Error) {
        self.send(match e {
            Error::SignedOut => Event::SignedOut,
            Error::NoDevice => Event::NoDevice(None),
            e => Event::Failed { title: title.into(), detail: e.to_string() },
        });
    }
}

struct Player {
    api: Option<Api>,
    local: Option<Local>,
    /// What this computer's own player plays. While it plays, nobody has to ask the Web API.
    here: Option<Now>,
    /// The queue of that player.
    queue: Queue,
    /// The song the queue belongs to.
    uri: String,
    out: Out,
}

/// Keeps only the last volume and the last seek of a burst, so a held key does not send 30 requests.
fn thin(cmds: Vec<Cmd>) -> Vec<Cmd> {
    let same = |a: &Cmd, b: &Cmd| matches!((a, b), (Cmd::Volume(_), Cmd::Volume(_)) | (Cmd::Seek(_), Cmd::Seek(_)));
    (0..cmds.len()).filter(|&i| !cmds[i + 1..].iter().any(|c| same(&cmds[i], c))).map(|i| cmds[i].clone()).collect()
}

/// When to ask again: often while music plays, right after a song ends, and seldom when all is quiet.
fn pause(now: Option<&Now>, web: bool) -> Duration {
    match now {
        _ if !web => Duration::from_secs(1),
        Some(n) if n.playing => {
            let left = n.track.as_ref().map_or(5000, |t| t.ms.saturating_sub(n.position()) + 400);
            Duration::from_millis(left.clamp(1000, 5000))
        }
        _ => Duration::from_secs(15),
    }
}

impl Player {
    fn run(mut self, rx: Receiver<Cmd>) {
        if let Some(api) = self.api.clone() {
            let out = self.out.clone();
            std::thread::spawn(move || match api.name() {
                Ok(n) => out.send(Event::Name(n)),
                Err(e) => out.failed("Cannot reach Spotify", e),
            });
        }
        let mut next = Instant::now();
        loop {
            match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
                Ok(first) => {
                    let batch = std::iter::once(first).chain(rx.try_iter()).collect();
                    for c in thin(batch) {
                        if let Cmd::Heard(now) = c {
                            let began = self.here.is_none() && now.is_some();
                            self.here = now.map(|n| *n);
                            next = Instant::now();
                            if began {
                                self.out.send(Event::Queue(self.queue.clone()));
                            }
                        } else if let Cmd::HeardQueue(q) = c {
                            self.queue = q;
                            // The queue of another device comes from the Web API.
                            if self.here.is_some() {
                                self.out.send(Event::Queue(self.queue.clone()));
                            }
                        } else if self.command(c) {
                            next = Instant::now() + SETTLE;
                        }
                    }
                }
                Err(RecvTimeoutError::Timeout) => next = Instant::now() + self.poll(),
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// Asks what plays, and tells the window. Returns the time to the next question.
    fn poll(&mut self) -> Duration {
        let mut now = self.here.clone();
        let mut web = now.is_some() && self.api.is_some();
        if now.is_none()
            && let Some(api) = &self.api
        {
            match api.now() {
                Ok(n) => {
                    web = n.is_some();
                    now = n;
                }
                Err(Error::Wait(s)) => return Duration::from_secs(s.clamp(5, 60)),
                Err(Error::SignedOut) => {
                    self.api = None;
                    self.out.send(Event::SignedOut);
                }
                // A short network gap is normal. The window keeps the last state.
                Err(_) => return Duration::from_secs(5),
            }
        }
        if now.is_none() {
            now = self.local().and_then(Local::now);
        }
        let wait = match self.here {
            Some(_) => Duration::from_secs(60),
            None => pause(now.as_ref(), web || (self.api.is_some() && now.is_none())),
        };
        let now = now.unwrap_or_default();
        let uri = now.track.as_ref().map(|t| t.uri.clone()).unwrap_or_default();
        self.out.send(Event::Now(Box::new(now)));
        if uri != self.uri {
            self.uri = uri.clone();
            if let Some(api) = self.api.clone().filter(|_| web) {
                if self.here.is_none()
                    && let Ok(next) = api.queue()
                {
                    let from = vec![Source::List; next.len()];
                    self.out.send(Event::Queue(Queue { next, from, before: Vec::new() }));
                }
                if !uri.is_empty()
                    && let Ok(on) = api.saved(&uri)
                {
                    self.out.send(Event::Saved { uri, on });
                }
            }
        }
        wait
    }

    /// The client on this computer. Looks again when it was not there or has quit.
    fn local(&mut self) -> Option<&Local> {
        if self.local.as_ref().is_none_or(|l| l.now().is_none()) {
            self.local = Local::find();
        }
        self.local.as_ref()
    }

    /// Runs one command. Returns true when it changes what plays.
    fn command(&mut self, c: Cmd) -> bool {
        match c {
            Cmd::LoadDevices
            | Cmd::LoadPlaylists
            | Cmd::LoadHome
            | Cmd::LoadArtist(_)
            | Cmd::Load { .. }
            | Cmd::Find { .. }
            | Cmd::Link { .. }
            | Cmd::Look(_)
            | Cmd::Drop { .. }
            | Cmd::PutBack(_)
            | Cmd::Sort { .. } => {
                if let Some(api) = self.api.clone() {
                    let out = self.out.clone();
                    std::thread::spawn(move || load(&api, &out, c));
                }
                return false;
            }
            Cmd::Radio { ms, .. } => {
                if !sound::control(&c) {
                    let detail = "the player on this computer did not take the song. Try it once more".into();
                    self.out.send(Event::Failed { title: "No radio".into(), detail });
                } else if ms > 0 {
                    // It cannot seek in a song that has not started.
                    std::thread::sleep(SETTLE);
                    sound::control(&Cmd::Seek(ms));
                }
                return true;
            }
            _ => {}
        }
        let result = match &self.api {
            _ if self.here.is_some() && sound::control(&c) => Ok(()),
            Some(api) => api.run(&c).or_else(|e| match e {
                Error::NoDevice if sound::wake(&c) => Ok(()),
                Error::NoDevice => play_here(api, &c),
                e => Err(e),
            }),
            None => Err(Error::NoDevice),
        };
        let signed_in = self.api.is_some();
        let result = match result {
            // Free accounts, and a client that Spotify does not list as a device, still work over MPRIS.
            Err(e @ (Error::Premium | Error::NoDevice)) => match self.local() {
                Some(l) => l.run(&c).map_err(|text| if e == Error::Premium { e } else { Error::Other(text) }),
                None if !signed_in => {
                    Err(Error::Other("connect Spotify in Settings, or start the Spotify client".into()))
                }
                None => Err(e),
            },
            r => r,
        };
        match (result, c) {
            (Ok(()), Cmd::Enqueue(t)) => {
                self.uri.clear();
                self.out.send(Event::Done { title: "In the queue".into(), detail: t.name });
            }
            (Ok(()), Cmd::Save { uri, on }) => self.out.send(Event::Saved { uri, on }),
            (Ok(()), Cmd::Start(_) | Cmd::Shuffle(_) | Cmd::Repeat(_)) => self.uri.clear(),
            (Ok(()), _) => {}
            (Err(e), Cmd::Save { uri, on }) => {
                self.out.send(Event::Saved { uri, on: !on });
                self.out.failed("Not saved", e);
            }
            (Err(Error::NoDevice), Cmd::Start(s)) => self.out.send(Event::NoDevice(Some(s))),
            (Err(e), _) => self.out.failed("Spotify did not do that", e),
        }
        true
    }
}

/// Plays on this computer when no device is active. NoDevice when its player does not run.
fn play_here(api: &Api, c: &Cmd) -> api::Result<()> {
    if !matches!(c, Cmd::Start(_) | Cmd::Play) {
        return Err(Error::NoDevice);
    }
    let all = api.devices()?;
    let id = all.into_iter().find(|d| d.name == sound::device_name()).ok_or(Error::NoDevice)?.id;
    if let Cmd::Start(s) = c {
        return api.run(&Cmd::Start(Start { on: Some(id), ..s.clone() }));
    }
    api.run(&Cmd::Device(id))?;
    std::thread::sleep(SETTLE);
    api.run(&Cmd::Play)
}

/// How many of the top artists the home page asks for new records.
const FOLLOW: usize = 6;

/// Loads the home page part by part, one request at a time, because Spotify blocks bursts.
fn home(api: &Api, out: &Out) -> api::Result<()> {
    let send = |s: Shelf| out.send(Event::Home(s));
    send(Shelf::Recent(api.recent()?));
    send(Shelf::Songs(api.top_songs()?));
    let artists = api.top_artists()?;
    send(Shelf::Artists(artists.clone()));
    send(Shelf::New(api.new_albums()?));
    send(Shelf::Latest(api.latest(&artists[..artists.len().min(FOLLOW)])?));
    send(Shelf::Spotify(EDITED.map(|id| api::about(&format!("spotify:playlist:{id}"))).to_vec()));
    Ok(())
}

/// Playlists that Spotify's own people keep fresh. The Web API does not list them, but Soloist plays them.
const EDITED: [&str; 8] = [
    "37i9dQZF1DXcBWIGoYBM5M", // Today's Top Hits
    "37i9dQZF1DX4JAvHpjipBk", // New Music Friday
    "37i9dQZF1DWWQRwui0ExPn", // lofi beats
    "37i9dQZF1DWZeKCadgRdKQ", // Deep Focus
    "37i9dQZF1DWXRqgorJj26U", // Rock Classics
    "37i9dQZF1DX4dyzvuaRJ0n", // mint
    "37i9dQZF1DXbITWG1ZJKYt", // Jazz Classics
    "37i9dQZF1DX5Ejj0EkURtP", // All Out 2010s
];

/// One page of a list. A sort asks for many, so it waits when Spotify wants a short break.
fn page(api: &Api, key: &str, offset: usize) -> api::Result<(Vec<Track>, usize)> {
    loop {
        match api.songs(key, offset) {
            Err(Error::Wait(s)) if s <= 60 => std::thread::sleep(Duration::from_secs(s + 1)),
            r => return r,
        }
    }
}

/// How many playlists of other people Jukebox takes for an artist, and how many it opens at most to find them.
const TAKEN: usize = 3;
const OPENED: usize = 5;
/// A playlist with fewer artists is about one artist, and says nothing about what fits next to it.
const VARIED: usize = 5;
/// Between two requests of a look, so that Spotify does not block Jukebox.
const REST: Duration = Duration::from_millis(400);

/// The songs of a few public playlists that have the artist next to others.
fn look(api: &Api, artist: &str) -> api::Result<Vec<Vec<Track>>> {
    let mut out = Vec::new();
    let mut hidden = 0;
    let lists = api.playlists_with(artist)?;
    let lists = &lists[..lists.len().min(OPENED)];
    for p in lists {
        std::thread::sleep(REST);
        let songs = match api.songs(&p.uri, 0) {
            Ok((songs, _)) => songs,
            // Its owner may have hidden it. When Spotify opens none of them, the person has to know.
            Err(Error::Other(_)) if hidden + 1 < lists.len() || hidden < 2 => {
                hidden += 1;
                continue;
            }
            Err(e) => return Err(e),
        };
        let names = near::artists(songs.iter());
        if names.len() >= VARIED && names.iter().any(|n| n == artist) {
            out.push(songs);
        }
        if out.len() == TAKEN {
            break;
        }
    }
    std::thread::sleep(REST);
    Ok(out)
}

/// Playlists of other people with the artists of most of the songs.
fn others(api: &Api, songs: &[Track]) -> api::Result<near::Sets> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    songs.iter().for_each(|t| *count.entry(&t.artist).or_default() += 1);
    let mut names: Vec<(&str, usize)> = count.into_iter().filter(|(a, _)| !a.is_empty()).collect();
    names.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let mut out = near::Sets::new();
    for (artist, _) in names.into_iter().take(20) {
        let lists = look(api, artist)?.into_iter().enumerate();
        out.extend(lists.map(|(i, songs)| (format!("people:{artist}:{i}"), near::artists(songs.iter()))));
    }
    Ok(out)
}

/// What a sort has to do, from `Cmd::Sort`.
struct Sort<'a> {
    known: &'a HashSet<String>,
    mixes: &'a [Vec<String>],
    loose: Vec<Track>,
    lists: &'a HashMap<String, String>,
    all: bool,
}

/// Reads the liked songs, newest first, and the person's playlists, and finds the mix of each new song. Without `all`
/// it stops at a page of liked songs it knows, and leaves out the playlists that did not change.
fn sort(api: &Api, out: &Out, ask: Sort) -> api::Result<()> {
    let all = ask.all;
    let tell = |text: String| out.send(Event::Sorting(text));
    let real = |t: &Track| t.uri.starts_with("spotify:track:");
    let is_known = |t: &Track| ask.known.contains(&t.uri) || ask.known.contains(&t.title());
    let mut seen = Seen::default();
    let mut found: Vec<Track> = Vec::new();
    let mut offset = 0;
    loop {
        let (page, total) = page(api, LIKED, offset)?;
        offset += page.len();
        let done = page.is_empty() || offset >= total || !all && page.iter().all(is_known);
        seen.liked.extend(page.iter().map(Track::title));
        found.extend(page.into_iter().filter(real));
        if all {
            tell(format!("Reading your liked songs: {offset} of {total}"));
        }
        if done {
            break;
        }
    }
    let mut lists = api.own_playlists()?;
    let read = near::load();
    let same = |uri: &String, version: &String| {
        !all && !version.is_empty() && ask.lists.get(uri) == Some(version) && read.contains_key(uri)
    };
    let mut sets = near::Sets::new();
    seen.lists = lists.extract_if(.., |(uri, version)| same(uri, version)).collect();
    let count = lists.len();
    for (i, (uri, version)) in lists.into_iter().enumerate() {
        tell(format!("Reading your playlists: {} of {count}", i + 1));
        let (mut offset, mut songs) = (0, Vec::new());
        loop {
            let (page, total) = match page(api, &uri, offset) {
                Ok(p) => p,
                // One playlist that does not load must not stop the rest. The next sort tries it again.
                Err(Error::Other(_)) => break,
                Err(e) => return Err(e),
            };
            offset += page.len();
            let done = page.is_empty() || offset >= total;
            songs.extend(page.into_iter().filter(real));
            if done {
                sets.insert(uri.clone(), near::artists(songs.iter()));
                seen.lists.insert(uri, version);
                break;
            }
        }
        seen.listed.extend(songs.iter().map(Track::title));
        found.extend(songs);
    }
    // A song can be liked and in 3 playlists, also as different releases. The first one stays: the liked one.
    let mut titles = HashSet::new();
    found.retain(|t| titles.insert(t.title()) && (all || !is_known(t)));
    let near = near::near(&near::remember(sets));
    if all {
        let (mut groups, mut rest) = near::group(found, &near);
        if groups.is_empty() {
            tell("Your playlists say too little, so it looks at those of other people".into());
            near::remember(others(api, &rest)?);
            (groups, rest) = near::group(rest, &near::near(&near::load()));
        }
        if groups.is_empty() {
            return Err(Error::Other("nobody puts these artists together. Try again with more liked songs".into()));
        }
        out.send(Event::Sorted { groups, rest, seen });
        return Ok(());
    }
    // A radio since the last time may show where a waiting song goes.
    let new = found.len();
    found.extend(ask.loose);
    let to = near::place(&found, ask.mixes, &near).into_iter().zip(found).enumerate();
    let songs = to.filter(|(i, (mix, _))| *i < new || mix.is_some()).map(|(_, s)| s).collect();
    out.send(Event::Placed { songs, seen });
    Ok(())
}

fn load(api: &Api, out: &Out, c: Cmd) {
    match c {
        Cmd::LoadDevices => match api.devices() {
            Ok(d) => out.send(Event::Devices(d)),
            Err(e) => out.failed("Cannot load the devices", e),
        },
        Cmd::LoadPlaylists => match api.playlists() {
            Ok(p) => out.send(Event::Playlists(p)),
            Err(e) => out.failed("Cannot load the playlists", e),
        },
        Cmd::LoadHome => match home(api, out) {
            Ok(()) => {}
            Err(Error::SignedOut) => out.send(Event::SignedOut),
            Err(e) => out.send(Event::HomeFailed(e.to_string())),
        },
        Cmd::Load { key, offset } => match api.songs(&key, offset) {
            Ok((tracks, total)) => out.send(Event::Songs { key, offset, tracks, total }),
            Err(Error::SignedOut) => out.send(Event::SignedOut),
            Err(e) => out.send(Event::SongsFailed { key, error: e.to_string() }),
        },
        Cmd::Sort { known, mixes, loose, lists, all } => {
            match sort(api, out, Sort { known: &known, mixes: &mixes, loose, lists: &lists, all }) {
                Ok(()) => {}
                Err(Error::SignedOut) => out.send(Event::SignedOut),
                Err(e) => out.send(Event::SortFailed(e.to_string())),
            }
        }
        Cmd::Look(artists) => {
            for artist in artists {
                match look(api, &artist) {
                    Ok(lists) => out.send(Event::Looked { artist, lists }),
                    Err(Error::SignedOut) => return out.send(Event::SignedOut),
                    Err(e) => return out.send(Event::LookEnded(Some(e.to_string()))),
                }
            }
            out.send(Event::LookEnded(None));
        }
        Cmd::Drop { list, track } => match api.drop(&list, &track) {
            Ok(Some((track, at))) => out.send(Event::Dropped(Gone { list, track, at })),
            Ok(None) => {}
            Err(e) => out.failed("The song is still in the playlist", e),
        },
        Cmd::PutBack(g) => match api.put_back(&g.list, &g.track.uri, g.at) {
            Ok(()) => out.send(Event::PutBack(g)),
            Err(e) => out.failed("Not put back", e),
        },
        Cmd::Find { id, text } => match api.find(&text) {
            Ok((tracks, lists)) => out.send(Event::Found { id, tracks, lists }),
            Err(Error::SignedOut) => out.send(Event::SignedOut),
            Err(e) => out.send(Event::FindFailed { id, error: e.to_string() }),
        },
        Cmd::Link { id, uri } if matches!(kind(&uri), "track" | "episode") => match api.track(&uri) {
            Ok(tracks) => out.send(Event::Found { id, tracks, lists: Default::default() }),
            Err(Error::SignedOut) => out.send(Event::SignedOut),
            Err(e) => out.send(Event::FindFailed { id, error: e.to_string() }),
        },
        Cmd::Link { id, uri } => out.send(Event::Linked { id, to: api::about(&uri) }),
        Cmd::LoadArtist(uri) => match api.artist(&uri) {
            Ok((who, albums, singles)) => out.send(Event::Artist { who: Collection { uri, ..who }, albums, singles }),
            Err(Error::SignedOut) => out.send(Event::SignedOut),
            Err(e) => out.send(Event::ArtistFailed { uri, error: e.to_string() }),
        },
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_keeps_the_last_volume_and_every_skip() {
        let burst = vec![Cmd::Volume(10), Cmd::Next, Cmd::Volume(20), Cmd::Next, Cmd::Volume(30)];
        assert_eq!(thin(burst), vec![Cmd::Next, Cmd::Next, Cmd::Volume(30)]);
    }
}
