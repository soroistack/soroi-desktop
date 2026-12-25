//! The background thread that asks Spotify what plays and sends the commands. With a sign-in it uses the Web API.
//! Without one, or when the Web API refuses, it uses the Spotify client on this computer.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::api::{self, Api, Error};
use crate::local::Local;
use crate::mixes::Seen;
use crate::model::{Cmd, Event, LIKED, Now, Shelf, Start, Track};
use crate::{near, sound};

/// Spotify needs a moment before the player state shows a command.
const SETTLE: Duration = Duration::from_millis(600);

pub fn spawn(ctx: egui::Context, api: Option<Api>, tx: Sender<Event>) -> Sender<Cmd> {
    let (cmd, rx) = channel();
    std::thread::spawn(move || {
        Player { api, local: None, here: None, uri: String::new(), out: Out { ctx, tx } }.run(rx)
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
                            self.here = now.map(|n| *n);
                            next = Instant::now();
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
                if let Ok(q) = api.queue() {
                    self.out.send(Event::Queue(q));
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
            | Cmd::Load { .. }
            | Cmd::Find { .. }
            | Cmd::Sort { .. }
            | Cmd::Similar { .. } => {
                if let Some(api) = self.api.clone() {
                    let out = self.out.clone();
                    std::thread::spawn(move || load(&api, &out, c));
                }
                return false;
            }
            _ => {}
        }
        let result = match &self.api {
            _ if self.here.is_some() && sound::control(&c) => Ok(()),
            Some(api) => api.run(&c).or_else(|e| if e == Error::NoDevice { play_here(api, &c) } else { Err(e) }),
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
    Ok(())
}

/// One page of a list. A sort asks for many, so it waits when Spotify wants a short break.
fn page(api: &Api, key: &str, offset: usize) -> api::Result<(Vec<Track>, usize)> {
    loop {
        match api.songs(key, offset) {
            Err(Error::Wait(s)) if s <= 60 => std::thread::sleep(Duration::from_secs(s + 1)),
            r => return r,
        }
    }
}

/// What a sort has to do, from `Cmd::Sort`.
struct Sort<'a> {
    known: &'a HashSet<String>,
    mixes: &'a [Vec<String>],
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
    let mut mates: Vec<HashSet<String>> = Vec::new();
    let mut lists = api.own_playlists()?;
    let same = |uri: &String, version: &String| !all && !version.is_empty() && ask.lists.get(uri) == Some(version);
    seen.lists = lists.extract_if(.., |(uri, version)| same(uri, version)).collect();
    let count = lists.len();
    for (i, (uri, version)) in lists.into_iter().enumerate() {
        tell(format!("Reading your playlists: {} of {count}", i + 1));
        let (mut offset, mut titles) = (0, HashSet::new());
        loop {
            let (page, total) = match page(api, &uri, offset) {
                Ok(p) => p,
                // One playlist that does not load must not stop the rest. The next sort tries it again.
                Err(Error::Other(_)) => break,
                Err(e) => return Err(e),
            };
            offset += page.len();
            let done = page.is_empty() || offset >= total;
            let songs: Vec<Track> = page.into_iter().filter(real).collect();
            titles.extend(songs.iter().map(Track::title));
            found.extend(songs);
            if done {
                seen.lists.insert(uri, version);
                break;
            }
        }
        seen.listed.extend(titles.iter().cloned());
        mates.push(titles);
    }
    // A song can be liked and in 3 playlists, also as different releases. The first one stays: the liked one.
    let mut titles = HashSet::new();
    found.retain(|t| titles.insert(t.title()) && (all || !is_known(t)));
    let step = |done, count| tell(format!("Looking up your artists: {done} of {count}"));
    let near = near::learn(&found, all, step).map_err(Error::Other)?;
    out.send(if all {
        let (mut groups, rest) = near::group(found, &near);
        let rest = near::settle(&mut groups, rest, &mates);
        Event::Sorted { groups, rest, seen }
    } else {
        let to = near::place(&found, ask.mixes, &near);
        Event::Placed { songs: to.into_iter().zip(found).collect(), seen }
    });
    Ok(())
}

/// How many songs a list of similar songs has at most.
const SIMILAR: usize = 25;

fn similar(api: &Api, seeds: &[Track], known: &HashSet<String>) -> api::Result<Vec<Track>> {
    let found = near::similar(seeds).map_err(Error::Other)?;
    // ListenBrainz knows several releases of a song, and some do not play here. Two tries fit in one request.
    let tries: Vec<Vec<String>> = found.into_iter().map(|ids| ids.into_iter().take(2).collect()).collect();
    let mut out: Vec<Track> = Vec::new();
    for part in tries.chunks(25) {
        // The answer has the order of the ids.
        let mut tracks = api.tracks(&part.concat())?.into_iter();
        for ids in part {
            let mut releases: Vec<Track> = tracks.by_ref().take(ids.len()).flatten().collect();
            if releases.is_empty() {
                continue;
            }
            let t = releases.swap_remove(0);
            let same = |o: &Track| o.artist == t.artist && o.name == t.name;
            if !known.contains(&t.uri) && !known.contains(&t.title()) && !out.iter().chain(seeds).any(same) {
                out.push(t);
            }
        }
        if out.len() >= SIMILAR {
            break;
        }
    }
    out.truncate(SIMILAR);
    Ok(out)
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
        Cmd::Sort { known, mixes, lists, all } => {
            match sort(api, out, Sort { known: &known, mixes: &mixes, lists: &lists, all }) {
                Ok(()) => {}
                Err(Error::SignedOut) => out.send(Event::SignedOut),
                Err(e) => out.send(Event::SortFailed(e.to_string())),
            }
        }
        Cmd::Similar { key, seeds, known } => match similar(api, &seeds, &known) {
            Ok(tracks) => out.send(Event::Songs { key, offset: 0, total: tracks.len(), tracks }),
            Err(Error::SignedOut) => out.send(Event::SignedOut),
            Err(e) => out.send(Event::SongsFailed { key, error: e.to_string() }),
        },
        Cmd::Find { id, text } => match api.find(&text) {
            Ok((tracks, albums)) => out.send(Event::Found { id, tracks, albums }),
            Err(Error::SignedOut) => out.send(Event::SignedOut),
            Err(e) => out.send(Event::FindFailed { id, error: e.to_string() }),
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
