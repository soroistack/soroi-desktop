use std::collections::{HashMap, HashSet};
use std::time::Instant;

use crate::drops::Gone;
use crate::mixes::Seen;

/// The key of the liked songs among the lists. The other lists use their Spotify URI.
pub const LIKED: &str = "liked";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Art {
    /// For rows, about 64 px.
    pub small: String,
    /// For the tiles of the home page, about 300 px.
    pub mid: String,
    /// For the big cover, up to 640 px.
    pub large: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    pub uri: String,
    pub name: String,
    pub artists: String,
    /// The first of the artists. Mixes go by it.
    pub artist: String,
    pub album: String,
    pub art: Art,
    pub ms: u64,
    /// The URIs of the first artist and of the album. Empty when the source does not say.
    pub artist_uri: String,
    pub album_uri: String,
}

impl Track {
    /// The same for every release of a song.
    pub fn title(&self) -> String {
        format!("{} {}", self.artist, self.name).to_lowercase()
    }
}

/// A playlist, an album or an artist.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Collection {
    pub uri: String,
    pub name: String,
    /// The playlist's owner or the album's artists.
    pub by: String,
    pub count: usize,
    pub art: Art,
}

/// The kind of a Spotify URI, like "track" or "album".
pub fn kind(uri: &str) -> &str {
    uri.split(':').nth(1).unwrap_or("")
}

/// The URI of a pasted Spotify link, like https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M?si=1.
pub fn link(text: &str) -> Option<String> {
    let text = text.trim().split(['?', '#']).next()?;
    let path = match text.split_once("open.spotify.com/") {
        Some((_, path)) => path.replace('/', ":"),
        None => text.strip_prefix("spotify:")?.to_string(),
    };
    let mut parts = path.split(':').filter(|p| !p.starts_with("intl-"));
    let (kind, id) = (parts.next()?, parts.next()?);
    let known = ["track", "album", "artist", "playlist", "show", "episode"].contains(&kind);
    (known && id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| format!("spotify:{kind}:{id}"))
}

/// Why a song is in the queue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    /// The person added it.
    Added,
    /// It comes from the playlist or album that plays.
    #[default]
    List,
    /// Spotify picked it, because it is like what played.
    Radio,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Queue {
    pub next: Vec<Track>,
    /// Why each song of `next` is there.
    pub from: Vec<Source>,
    /// What played before, the last one first.
    pub before: Vec<Track>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

impl Repeat {
    pub fn next(self) -> Repeat {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }

    /// The Web API's name.
    pub fn key(self) -> &'static str {
        match self {
            Repeat::Off => "off",
            Repeat::All => "context",
            Repeat::One => "track",
        }
    }

    pub fn from_key(s: &str) -> Repeat {
        match s {
            "context" => Repeat::All,
            "track" => Repeat::One,
            _ => Repeat::Off,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Repeat::Off => "Repeat is off",
            Repeat::All => "Repeats the list",
            Repeat::One => "Repeats the song",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// The Web API's type, like Computer, Smartphone, Speaker or TV.
    pub kind: String,
    pub active: bool,
}

/// What plays now, as of `at`.
#[derive(Clone, Debug, PartialEq)]
pub struct Now {
    pub track: Option<Track>,
    pub playing: bool,
    pub ms: u64,
    pub at: Instant,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// 0 to 100. None when the device sets its own volume.
    pub volume: Option<u8>,
    pub device: Option<Device>,
    /// The URI of the playlist or album it plays from.
    pub context: String,
    /// The same playlist or album with its name, when the player tells it.
    pub from: Option<Collection>,
    /// The quality of the sound, like "Lossless 24 bit". Only the player on this computer tells it.
    pub quality: String,
}

impl Default for Now {
    fn default() -> Now {
        Now {
            track: None,
            playing: false,
            ms: 0,
            at: Instant::now(),
            shuffle: false,
            repeat: Repeat::Off,
            volume: None,
            device: None,
            context: String::new(),
            from: None,
            quality: String::new(),
        }
    }
}

impl Now {
    /// The position now, in milliseconds. It moves on by itself between two updates.
    pub fn position(&self) -> u64 {
        let ms = if self.playing { self.ms + self.at.elapsed().as_millis() as u64 } else { self.ms };
        self.track.as_ref().map_or(0, |t| ms.min(t.ms))
    }

    /// Shows a command at once, before the player confirms it.
    pub fn apply(&mut self, c: &Cmd) {
        let pos = self.position();
        match c {
            Cmd::Play | Cmd::Pause => {
                (self.ms, self.at) = (pos, Instant::now());
                self.playing = *c == Cmd::Play && self.track.is_some();
            }
            Cmd::Seek(ms) => (self.ms, self.at) = (*ms, Instant::now()),
            Cmd::Volume(v) => self.volume = Some(*v),
            Cmd::Shuffle(on) => self.shuffle = *on,
            Cmd::Repeat(r) => self.repeat = *r,
            _ => {}
        }
    }
}

/// Plays a playlist or album (`context`), or a list of songs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Start {
    pub context: Option<String>,
    pub uris: Vec<String>,
    /// The URI of the first song.
    pub at: Option<String>,
    /// The id of the device, when the active one is not the right one.
    pub on: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Play,
    Pause,
    Next,
    Prev,
    Seek(u64),
    Volume(u8),
    Shuffle(bool),
    Repeat(Repeat),
    /// Moves the music to a device.
    Device(String),
    Start(Start),
    Enqueue(Track),
    /// Plays a song on this computer, and then the songs Spotify picks to go with it. `ms` is where the song starts.
    Radio {
        uri: String,
        ms: u64,
    },
    /// Skips this many songs, to reach one in the queue.
    Skip(usize),
    Save {
        uri: String,
        on: bool,
    },
    /// What the player on this computer plays, from the player itself. None when it does not play.
    Heard(Option<Box<Now>>),
    /// The queue of that player.
    HeardQueue(Queue),
    LoadDevices,
    LoadPlaylists,
    LoadHome,
    /// Loads an artist's records.
    LoadArtist(String),
    /// Loads the songs of a list from `offset` on.
    Load {
        key: String,
        offset: usize,
    },
    /// Looks for new songs among the liked ones and in the person's playlists, and finds their mixes. `mixes` has the artist of every song in every mix.
    Sort {
        /// The URIs and titles of the songs that have a mix.
        known: HashSet<String>,
        mixes: Vec<Vec<String>>,
        /// The songs that wait for a mix.
        loose: Vec<Track>,
        /// The version of each playlist at the last sort.
        lists: HashMap<String, String>,
        /// Reads all songs, and makes the mixes new.
        all: bool,
    },
    /// Looks for playlists that other people made with these artists.
    Look(Vec<String>),
    /// Takes a song out of a playlist on Spotify.
    Drop {
        list: String,
        track: Track,
    },
    /// Puts a song back that left a playlist.
    PutBack(Gone),
    /// `id` tells an old answer from the current one.
    Find {
        id: u64,
        text: String,
    },
    /// Finds out what the URI of a pasted link is.
    Link {
        id: u64,
        uri: String,
    },
}

/// One part of the home page.
#[derive(Clone, Debug)]
pub enum Shelf {
    /// The album of each song that played, newest first, with the URI it played from.
    Recent(Vec<(String, Collection)>),
    Songs(Vec<Track>),
    Artists(Vec<Collection>),
    Latest(Vec<Collection>),
    New(Vec<Collection>),
    /// Playlists that Spotify's own people make.
    Spotify(Vec<Collection>),
}

#[derive(Clone, Debug)]
pub enum Event {
    Now(Box<Now>),
    Queue(Queue),
    Devices(Vec<Device>),
    Playlists(Vec<Collection>),
    Home(Shelf),
    /// The home page stops here. The shelves that came before stay.
    HomeFailed(String),
    Songs {
        key: String,
        offset: usize,
        tracks: Vec<Track>,
        total: usize,
    },
    SongsFailed {
        key: String,
        error: String,
    },
    Artist {
        who: Collection,
        albums: Vec<Collection>,
        singles: Vec<Collection>,
    },
    ArtistFailed {
        uri: String,
        error: String,
    },
    /// How far the sort of the songs is.
    Sorting(String),
    /// New groups, and the songs without one.
    Sorted {
        groups: Vec<Vec<Track>>,
        rest: Vec<Track>,
        seen: Seen,
    },
    /// New songs, each with the number of its mix.
    Placed {
        songs: Vec<(Option<usize>, Track)>,
        seen: Seen,
    },
    SortFailed(String),
    /// The songs of playlists that other people made with the artist.
    Looked {
        artist: String,
        lists: Vec<Vec<Track>>,
    },
    /// The look is over. It carries why it stopped early.
    LookEnded(Option<String>),
    /// The song left the playlist on Spotify.
    Dropped(Gone),
    PutBack(Gone),
    Found {
        id: u64,
        tracks: Vec<Track>,
        /// The albums, the artists, the playlists and the podcasts.
        lists: [Vec<Collection>; 4],
    },
    /// What a pasted link is.
    Linked {
        id: u64,
        to: Collection,
    },
    FindFailed {
        id: u64,
        error: String,
    },
    /// Whether a song is in the liked songs.
    Saved {
        uri: String,
        on: bool,
    },
    /// The name of the signed-in person.
    Name(String),
    /// Spotify no longer takes the sign-in.
    SignedOut,
    /// Nothing can play: the person has to pick a device. It carries what they wanted to hear.
    NoDevice(Option<Start>),
    Done {
        title: String,
        detail: String,
    },
    Failed {
        title: String,
        detail: String,
    },
}

/// "3:07", or "1:02:09" from an hour on.
pub fn time(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

pub fn songs(n: usize) -> String {
    format!("{n} song{}", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_links_that_spotify_shares() {
        let id = "37i9dQZF1DXcBWIGoYBM5M";
        let uri = Some(format!("spotify:playlist:{id}"));
        assert_eq!(link(&format!(" https://open.spotify.com/intl-de/playlist/{id}?si=a1b2 ")), uri);
        assert_eq!(link(&format!("spotify:playlist:{id}")), uri);
        assert_eq!(link("https://open.spotify.com/user/somebody"), None);
        assert_eq!(link("spotify:track:short"), None);
    }
}
