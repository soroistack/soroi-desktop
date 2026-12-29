//! The Spotify Web API. Every call runs on a background thread.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::auth;
use crate::model::{Art, Cmd, Collection, Device, LIKED, Now, Repeat, Track, kind};

const BASE: &str = "https://api.spotify.com/v1";
const TOKEN_URL: &str = "https://accounts.spotify.com/api/token";
/// The Web API's page size for liked songs and album songs.
pub const PAGE: usize = 50;

pub struct Token {
    pub access: String,
    pub refresh: Option<String>,
    until: Instant,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Error {
    /// The sign-in is gone: expired after 180 days, or removed on spotify.com.
    SignedOut,
    /// Too many requests. Seconds until the next try.
    Wait(u64),
    Premium,
    NoDevice,
    Network(String),
    Other(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::SignedOut => write!(f, "connect Spotify again in Settings"),
            Error::Wait(s) if *s > 90 => write!(f, "too many requests, Spotify asks to wait {} min", s.div_ceil(60)),
            Error::Wait(s) => write!(f, "too many requests, Spotify asks to wait {s} s"),
            Error::Premium => write!(f, "Spotify allows this with Premium only"),
            Error::NoDevice => write!(f, "pick a device first"),
            Error::Network(e) => write!(f, "no connection: {e}"),
            Error::Other(e) => write!(f, "{e}"),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

pub fn encode(s: &str) -> String {
    let safe = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
    s.bytes().map(|b| if safe(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

pub fn agent() -> ureq::Agent {
    let config =
        ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(15))).http_status_as_error(false).build();
    ureq::Agent::new_with_config(config)
}

/// The JSON of an answer. Some player calls answer with an empty body or plain text, which gives null.
fn read(resp: &mut ureq::http::Response<ureq::Body>) -> Value {
    let text = resp.body_mut().read_to_string().unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

/// Gets a token for a code or a refresh token.
pub fn token(form: &[(&str, &str)]) -> Result<Token> {
    token_at(TOKEN_URL, form)
}

fn token_at(url: &str, form: &[(&str, &str)]) -> Result<Token> {
    let mut resp = agent().post(url).send_form(form.iter().copied()).map_err(|e| Error::Network(e.to_string()))?;
    let status = resp.status().as_u16();
    let v = read(&mut resp);
    if v["error"] == "invalid_grant" {
        return Err(Error::SignedOut);
    }
    let Some(access) = v["access_token"].as_str() else {
        let why = v["error_description"].as_str().map_or(format!("Spotify answered {status}"), str::to_string);
        return Err(Error::Other(why));
    };
    // A minute early, so a call never starts with a token that runs out on the way.
    let secs = v["expires_in"].as_u64().unwrap_or(3600).saturating_sub(60);
    Ok(Token {
        access: access.into(),
        refresh: v["refresh_token"].as_str().map(str::to_string),
        until: Instant::now() + Duration::from_secs(secs),
    })
}

struct Session {
    access: String,
    until: Instant,
    refresh: String,
    /// No requests before this, after a 429.
    quiet: Option<Instant>,
}

#[derive(Clone)]
pub struct Api {
    agent: ureq::Agent,
    base: String,
    token_url: String,
    client_id: String,
    session: Arc<Mutex<Session>>,
}

impl Api {
    /// With only a refresh token, the first call gets the access token.
    pub fn new(client_id: &str, refresh: String) -> Api {
        let session = Session { access: String::new(), until: Instant::now(), refresh, quiet: None };
        Api {
            agent: agent(),
            base: BASE.into(),
            token_url: TOKEN_URL.into(),
            client_id: client_id.into(),
            session: Arc::new(Mutex::new(session)),
        }
    }

    /// The access token, fresh. The lock stays held during a refresh, so two threads never use one refresh token twice.
    fn access(&self) -> Result<String> {
        let mut s = self.session.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(until) = s.quiet {
            let left = until.saturating_duration_since(Instant::now()).as_secs();
            if left > 0 {
                return Err(Error::Wait(left));
            }
            s.quiet = None;
        }
        if s.access.is_empty() || Instant::now() >= s.until {
            let form = [("grant_type", "refresh_token"), ("refresh_token", &s.refresh), ("client_id", &self.client_id)];
            let t = token_at(&self.token_url, &form)?;
            (s.access, s.until) = (t.access, t.until);
            if let Some(r) = t.refresh {
                auth::save(&r);
                s.refresh = r;
            }
        }
        Ok(s.access.clone())
    }

    fn call(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value> {
        let url = format!("{}{path}", self.base);
        for attempt in 0..2 {
            let bearer = format!("Bearer {}", self.access()?);
            let sent = match (method, &body) {
                ("GET", _) => self.agent.get(&url).header("Authorization", bearer).call(),
                ("DELETE", None) => self.agent.delete(&url).header("Authorization", bearer).call(),
                (_, Some(b)) => {
                    let to = match method {
                        "DELETE" => self.agent.delete(&url).force_send_body(),
                        "POST" => self.agent.post(&url),
                        _ => self.agent.put(&url),
                    };
                    to.header("Authorization", bearer).content_type("application/json").send(b.to_string())
                }
                ("PUT", None) => self.agent.put(&url).header("Authorization", bearer).send_empty(),
                _ => self.agent.post(&url).header("Authorization", bearer).send_empty(),
            };
            let mut resp = sent.map_err(|e| Error::Network(e.to_string()))?;
            let status = resp.status().as_u16();
            let retry = resp.headers().get("retry-after").and_then(|v| v.to_str().ok()?.parse::<u64>().ok());
            let v = read(&mut resp);
            if status < 300 {
                return Ok(v);
            }
            let message = v["error"]["message"].as_str().unwrap_or("");
            return Err(match (status, v["error"]["reason"].as_str().unwrap_or("")) {
                (401, _) if attempt == 0 => {
                    self.session.lock().unwrap_or_else(|e| e.into_inner()).access.clear();
                    continue;
                }
                (401, _) => Error::SignedOut,
                (429, _) => {
                    let secs = retry.unwrap_or(5);
                    self.session.lock().unwrap_or_else(|e| e.into_inner()).quiet =
                        Some(Instant::now() + Duration::from_secs(secs));
                    Error::Wait(secs)
                }
                (_, "PREMIUM_REQUIRED") => Error::Premium,
                (_, "NO_ACTIVE_DEVICE") => Error::NoDevice,
                (404, _) if path.starts_with("/me/player") => Error::NoDevice,
                // Spotify sends no JSON when the account may not use the client ID.
                (403, _) if message.is_empty() => {
                    Error::Other("use the Spotify account that made the key, and it needs Premium".into())
                }
                _ if message.is_empty() => Error::Other(format!("Spotify answered {status}")),
                _ => Error::Other(message.to_string()),
            });
        }
        Err(Error::SignedOut)
    }

    fn get(&self, path: &str) -> Result<Value> {
        self.call("GET", path, None)
    }

    pub fn name(&self) -> Result<String> {
        let v = self.get("/me")?;
        Ok(v["display_name"].as_str().or(v["id"].as_str()).unwrap_or("Spotify").to_string())
    }

    /// What plays now, on any device. None when nothing is active.
    pub fn now(&self) -> Result<Option<Now>> {
        Ok(now(&self.get("/me/player?additional_types=track,episode")?))
    }

    pub fn queue(&self) -> Result<Vec<Track>> {
        Ok(self.get("/me/player/queue")?["queue"]
            .as_array()
            .map_or(Vec::new(), |q| q.iter().filter_map(track).collect()))
    }

    pub fn devices(&self) -> Result<Vec<Device>> {
        let v = self.get("/me/player/devices")?;
        Ok(v["devices"].as_array().map_or(Vec::new(), |d| d.iter().filter_map(device).collect()))
    }

    pub fn playlists(&self) -> Result<Vec<Collection>> {
        let mut out = Vec::new();
        loop {
            let v = self.get(&format!("/me/playlists?limit=50&offset={}", out.len()))?;
            let page = v["items"].as_array().map_or(Vec::new(), |a| a.iter().map(collection).collect());
            out.extend(page);
            if v["next"].is_null() {
                out.retain(|c| !c.uri.is_empty());
                return Ok(out);
            }
        }
    }

    /// The playlists the person made, each with its version. The ones of other people are left out.
    pub fn own_playlists(&self) -> Result<Vec<(String, String)>> {
        let me = self.get("/me")?["id"].clone();
        let (mut out, mut offset) = (Vec::new(), 0);
        loop {
            let v = self.get(&format!("/me/playlists?limit=50&offset={offset}"))?;
            let page = v["items"].as_array().map_or(&[][..], |a| a);
            let mine = page.iter().filter(|p| p["owner"]["id"] == me && p["uri"].is_string());
            out.extend(mine.map(|p| (text(&p["uri"]), text(&p["snapshot_id"]))));
            offset += page.len();
            if v["next"].is_null() || page.is_empty() {
                return Ok(out);
            }
        }
    }

    /// Public playlists that other people made with the artist, the best match first.
    pub fn playlists_with(&self, artist: &str) -> Result<Vec<Collection>> {
        let v = self.get(&format!("/search?type=playlist&limit=10&q={}", encode(artist)))?;
        let all = v["playlists"]["items"].as_array().map_or(&[][..], |a| a).iter().map(collection);
        // Spotify does not show the songs of its own playlists. A very long one says little about what fits.
        Ok(all.filter(|c| !c.uri.is_empty() && c.by != "Spotify" && (10..=300).contains(&c.count)).collect())
    }

    /// One page of a list: the liked songs, a playlist or an album. Returns the songs and the total.
    pub fn songs(&self, key: &str, offset: usize) -> Result<(Vec<Track>, usize)> {
        let id = key.rsplit(':').next().unwrap_or("");
        let v = if kind(key) == "show" {
            self.get(&format!("/shows/{id}/episodes?limit={PAGE}&offset={offset}"))?
        } else if key == LIKED {
            self.get(&format!("/me/tracks?limit={PAGE}&offset={offset}"))?
        } else if key.starts_with("spotify:album:") {
            self.get(&format!("/albums/{id}/tracks?limit={PAGE}&offset={offset}"))?
        } else {
            self.get(&format!("/playlists/{id}/items?limit={PAGE}&offset={offset}&additional_types=track,episode"))?
        };
        let items = v["items"].as_array().cloned().unwrap_or_default();
        // A song sits in `track` for liked songs, in `item` for playlists, and stands alone for albums.
        // One that Spotify removed is null. An empty track keeps its row, so the offsets stay right.
        let tracks = items.iter().map(|x| {
            let inner = [&x["track"], &x["item"]].into_iter().find(|y| y.is_object());
            track(inner.unwrap_or(x)).unwrap_or(Track { name: "Not available".into(), ..Default::default() })
        });
        Ok((tracks.collect(), v["total"].as_u64().unwrap_or(0) as usize))
    }

    /// Takes a song out of a playlist. Returns it as the playlist had it, with its place, or None when it was not there.
    pub fn drop(&self, list: &str, t: &Track) -> Result<Option<(Track, usize)>> {
        let mut offset = 0;
        loop {
            let (page, total) = self.songs(list, offset)?;
            // The player may name another release of the song than the playlist does.
            let same = |x: &&Track| x.uri == t.uri || !x.uri.is_empty() && x.title() == t.title();
            if let Some(x) = page.iter().find(same) {
                let at = offset + page.iter().position(|y| y.uri == x.uri).unwrap_or(0);
                self.call("DELETE", &items(list), Some(json!({ "items": [{ "uri": x.uri }] })))?;
                return Ok(Some((x.clone(), at)));
            }
            offset += page.len();
            if page.is_empty() || offset >= total {
                return Ok(None);
            }
        }
    }

    /// Puts a song in a playlist at its old place, or at the end when the playlist is shorter now.
    pub fn put_back(&self, list: &str, uri: &str, at: usize) -> Result<()> {
        let total = self.songs(list, 0)?.1;
        self.call("POST", &items(list), Some(json!({ "uris": [uri], "position": at.min(total) }))).map(|_| ())
    }

    /// The songs, and the albums, artists, playlists and podcasts.
    pub fn find(&self, text: &str) -> Result<(Vec<Track>, [Vec<Collection>; 4])> {
        let v = self.get(&format!("/search?type=track,album,artist,playlist,show&limit=10&q={}", encode(text)))?;
        let list = |k: &str| v[k]["items"].as_array().cloned().unwrap_or_default();
        // Spotify sends null for the playlists it does not show to other apps.
        let lists = ["albums", "artists", "playlists", "shows"]
            .map(|k| list(k).iter().map(collection).filter(|c| !c.uri.is_empty()).collect());
        Ok((list("tracks").iter().filter_map(track).collect(), lists))
    }

    pub fn track(&self, uri: &str) -> Result<Vec<Track>> {
        let (kind, id) = (kind(uri), uri.rsplit(':').next().unwrap_or(""));
        Ok(track(&self.get(&format!("/{kind}s/{id}"))?).into_iter().collect())
    }

    /// An artist, with their albums and their singles.
    pub fn artist(&self, uri: &str) -> Result<(Collection, Vec<Collection>, Vec<Collection>)> {
        let id = uri.rsplit(':').next().unwrap_or("");
        let who = collection(&self.get(&format!("/artists/{id}"))?);
        let (mut albums, mut singles, mut offset) = (Vec::new(), Vec::new(), 0);
        // A page has at most 10 records. 50 are enough for a start, and do not look like a burst to Spotify.
        while offset < 50 {
            let v = self.get(&format!("/artists/{id}/albums?include_groups=album,single&limit=10&offset={offset}"))?;
            let page = v["items"].as_array().map_or(&[][..], |a| a);
            for x in page {
                let to = if x["album_type"] == "single" { &mut singles } else { &mut albums };
                let year = text(&x["release_date"]).split('-').next().unwrap_or("").to_string();
                to.push(Collection { by: year, ..collection(x) });
            }
            offset += page.len();
            if page.is_empty() || v["next"].is_null() {
                break;
            }
        }
        Ok((who, albums, singles))
    }

    /// What played last: each song's album, and the URI it played from.
    pub fn recent(&self) -> Result<Vec<(String, Collection)>> {
        let v = self.get("/me/player/recently-played?limit=50")?;
        let from = |x: &Value| {
            let uri = text(&x["context"]["uri"]);
            (if uri.ends_with(":collection") { LIKED.into() } else { uri }, collection(&x["track"]["album"]))
        };
        Ok(v["items"].as_array().map_or(Vec::new(), |a| a.iter().map(from).collect()))
    }

    /// The person's top songs of the last 4 weeks.
    pub fn top_songs(&self) -> Result<Vec<Track>> {
        let v = self.get("/me/top/tracks?time_range=short_term&limit=20")?;
        Ok(v["items"].as_array().map_or(Vec::new(), |a| a.iter().filter_map(track).collect()))
    }

    pub fn top_artists(&self) -> Result<Vec<Collection>> {
        let v = self.get("/me/top/artists?time_range=medium_term&limit=12")?;
        Ok(v["items"].as_array().map_or(Vec::new(), |a| a.iter().map(collection).collect()))
    }

    /// The 2 newest records of each artist, newest first. It costs one request per artist.
    pub fn latest(&self, artists: &[Collection]) -> Result<Vec<Collection>> {
        let mut out: Vec<(String, Collection)> = Vec::new();
        for a in artists {
            let id = a.uri.rsplit(':').next().unwrap_or("");
            let v = self.get(&format!("/artists/{id}/albums?include_groups=album,single&limit=10"))?;
            let dated = |x: &Value| (text(&x["release_date"]), collection(x));
            let mut all: Vec<_> = v["items"].as_array().map_or(Vec::new(), |i| i.iter().map(dated).collect());
            all.sort_by(|a, b| b.0.cmp(&a.0));
            all.truncate(2);
            all.retain(|(_, c)| !out.iter().any(|(_, o)| o.uri == c.uri));
            out.extend(all);
        }
        out.sort_by(|a, b| b.0.cmp(&a.0));
        Ok(out.into_iter().map(|(_, c)| c).collect())
    }

    /// Albums that came out in the last two weeks.
    pub fn new_albums(&self) -> Result<Vec<Collection>> {
        let v = self.get("/search?type=album&limit=10&q=tag%3Anew")?;
        Ok(v["albums"]["items"].as_array().map_or(Vec::new(), |a| a.iter().map(collection).collect()))
    }

    pub fn saved(&self, uri: &str) -> Result<bool> {
        Ok(self.get(&format!("/me/library/contains?uris={}", encode(uri)))?[0] == true)
    }

    /// Runs a player or library command.
    pub fn run(&self, c: &Cmd) -> Result<()> {
        let put = |path: &str| self.call("PUT", path, None);
        let post = |path: &str| self.call("POST", path, None);
        match c {
            Cmd::Play => put("/me/player/play"),
            Cmd::Pause => put("/me/player/pause"),
            Cmd::Next => post("/me/player/next"),
            Cmd::Prev => post("/me/player/previous"),
            Cmd::Seek(ms) => put(&format!("/me/player/seek?position_ms={ms}")),
            Cmd::Volume(v) => put(&format!("/me/player/volume?volume_percent={v}")),
            Cmd::Shuffle(on) => put(&format!("/me/player/shuffle?state={on}")),
            Cmd::Repeat(r) => put(&format!("/me/player/repeat?state={}", r.key())),
            Cmd::Device(id) => self.call("PUT", "/me/player", Some(json!({ "device_ids": [id] }))),
            Cmd::Start(s) => {
                let mut body = match &s.context {
                    Some(c) => json!({ "context_uri": c }),
                    None => json!({ "uris": s.uris }),
                };
                if let Some(at) = &s.at {
                    body["offset"] = json!({ "uri": at });
                }
                let on = s.on.as_ref().map_or(String::new(), |id| format!("?device_id={}", encode(id)));
                self.call("PUT", &format!("/me/player/play{on}"), Some(body))
            }
            Cmd::Enqueue(t) => post(&format!("/me/player/queue?uri={}", encode(&t.uri))),
            Cmd::Skip(n) => {
                for _ in 0..*n {
                    post("/me/player/next")?;
                }
                Ok(Value::Null)
            }
            Cmd::Save { uri, on } => {
                let path = format!("/me/library?uris={}", encode(uri));
                self.call(if *on { "PUT" } else { "DELETE" }, &path, None)
            }
            _ => Ok(Value::Null),
        }
        .map(|_| ())
    }
}

/// The name and the cover of anything on Spotify, from the page that other sites embed. It needs no sign-in, and also
/// knows the playlists that the Web API keeps back. Without an answer the name is made up.
pub fn about(uri: &str) -> Collection {
    let page = format!("https://open.spotify.com/{}", uri.trim_start_matches("spotify:").replace(':', "/"));
    let answer = agent().get(format!("https://open.spotify.com/oembed?url={}", encode(&page))).call();
    let text_of = |mut r: ureq::http::Response<ureq::Body>| r.body_mut().read_to_string().ok();
    let v: Value = answer.ok().and_then(text_of).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let name = v["title"].as_str().map_or(format!("A {} from Spotify", kind(uri)), str::to_string);
    let art = text(&v["thumbnail_url"]);
    let art = Art { small: art.clone(), mid: art.clone(), large: art };
    Collection { uri: uri.into(), name, art, ..Default::default() }
}

fn items(list: &str) -> String {
    format!("/playlists/{}/items", list.rsplit(':').next().unwrap_or(""))
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

fn names(v: &Value) -> String {
    let names: Vec<&str> = v.as_array().map_or(Vec::new(), |a| a.iter().filter_map(|x| x["name"].as_str()).collect());
    names.join(", ")
}

/// Images come widest first.
fn art(images: &Value) -> Art {
    let Some(all) = images.as_array() else { return Art::default() };
    Art {
        small: all.last().map_or(String::new(), |i| text(&i["url"])),
        mid: all.get(1).or(all.first()).map_or(String::new(), |i| text(&i["url"])),
        large: all.first().map_or(String::new(), |i| text(&i["url"])),
    }
}

/// A song or a podcast episode.
fn track(v: &Value) -> Option<Track> {
    let uri = v["uri"].as_str()?;
    let show = &v["show"];
    let (artists, album, images) = if show.is_object() {
        (text(&show["name"]), text(&show["publisher"]), [&v["images"], &show["images"]])
    } else {
        (names(&v["artists"]), text(&v["album"]["name"]), [&v["album"]["images"], &Value::Null])
    };
    Some(Track {
        uri: uri.into(),
        name: text(&v["name"]),
        artists,
        artist: text(&v["artists"][0]["name"]),
        album,
        art: images.into_iter().find(|i| i.is_array()).map_or(Art::default(), art),
        ms: v["duration_ms"].as_u64().unwrap_or(0),
        artist_uri: text(&v["artists"][0]["uri"]),
        album_uri: text(if show.is_object() { &show["uri"] } else { &v["album"]["uri"] }),
    })
}

/// A playlist, an album or an artist.
fn collection(v: &Value) -> Collection {
    let owner = [&v["owner"]["display_name"], &v["publisher"]].into_iter().find(|o| o.is_string());
    let count = [&v["total_tracks"], &v["items"]["total"], &v["tracks"]["total"], &v["total_episodes"]];
    Collection {
        uri: text(&v["uri"]),
        name: text(&v["name"]),
        by: owner.map_or_else(|| names(&v["artists"]), text),
        count: count.into_iter().find_map(Value::as_u64).unwrap_or(0) as usize,
        art: art(&v["images"]),
    }
}

/// None for a device that takes no commands from the Web API.
fn device(v: &Value) -> Option<Device> {
    let id = v["id"].as_str()?;
    (v["is_restricted"] != true).then(|| Device {
        id: id.into(),
        name: text(&v["name"]),
        kind: text(&v["type"]),
        active: v["is_active"] == true,
    })
}

fn now(v: &Value) -> Option<Now> {
    let d = &v["device"];
    d.is_object().then(|| Now {
        track: track(&v["item"]),
        playing: v["is_playing"] == true,
        ms: v["progress_ms"].as_u64().unwrap_or(0),
        at: Instant::now(),
        shuffle: v["shuffle_state"] == true,
        repeat: Repeat::from_key(v["repeat_state"].as_str().unwrap_or("")),
        volume: d["volume_percent"].as_u64().filter(|_| d["supports_volume"] != false).map(|v| v as u8),
        device: Some(Device { id: text(&d["id"]), name: text(&d["name"]), kind: text(&d["type"]), active: true }),
        context: text(&v["context"]["uri"]),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    use super::*;
    use crate::model::Start;

    /// Answers each request with the next reply, and returns the request lines and bodies.
    fn fake(replies: Vec<(&'static str, String)>) -> (Api, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let seen = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for (status, body) in replies {
                let (mut s, _) = listener.accept().unwrap();
                let mut r = BufReader::new(s.try_clone().unwrap());
                let (mut first, mut len) = (String::new(), 0);
                r.read_line(&mut first).unwrap();
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    if let Some(n) = h.to_lowercase().strip_prefix("content-length:") {
                        len = n.trim().parse().unwrap();
                    }
                    if h.trim().is_empty() {
                        break;
                    }
                }
                let mut b = vec![0; len];
                r.read_exact(&mut b).unwrap();
                seen.push(format!("{} {}", first.trim_end_matches(" HTTP/1.1\r\n"), String::from_utf8(b).unwrap()));
                write!(s, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
                    .unwrap();
            }
            seen
        });
        let mut api = Api::new("client", "old".into());
        api.token_url = format!("{base}/token");
        api.base = base;
        (api, seen)
    }

    fn signed_in() -> (&'static str, String) {
        ("200 OK", json!({ "access_token": "a", "expires_in": 3600 }).to_string())
    }

    #[test]
    fn reads_the_player() {
        let state = json!({
            "device": { "id": "d1", "name": "Office", "type": "Speaker", "volume_percent": 40, "supports_volume": true },
            "is_playing": true, "progress_ms": 61000, "shuffle_state": true, "repeat_state": "context",
            "context": { "uri": "spotify:playlist:p1" },
            "item": { "uri": "spotify:track:t1", "name": "Song", "duration_ms": 200000,
                "artists": [{ "name": "A" }, { "name": "B" }],
                "album": { "name": "Album", "images": [{ "url": "https://i/640" }, { "url": "https://i/64" }] } }
        });
        let (api, seen) = fake(vec![signed_in(), ("200 OK", state.to_string()), ("204 No Content", String::new())]);
        let now = api.now().unwrap().unwrap();
        let t = now.track.clone().unwrap();
        assert_eq!(
            (t.artists.as_str(), t.art.small.as_str(), t.art.large.as_str()),
            ("A, B", "https://i/64", "https://i/640")
        );
        assert_eq!((now.volume, now.repeat, now.shuffle), (Some(40), Repeat::All, true));
        assert!(now.position() >= 61000);
        assert_eq!(api.now().unwrap(), None);
        assert!(seen.join().unwrap()[0].contains("grant_type=refresh_token&refresh_token=old&client_id=client"));
    }

    #[test]
    fn plays_a_playlist_from_a_song() {
        let (api, seen) = fake(vec![signed_in(), ("204 No Content", String::new())]);
        let c = Some("spotify:playlist:p1".to_string());
        let start =
            Start { context: c, at: Some("spotify:track:t1".into()), on: Some("d1".into()), ..Default::default() };
        api.run(&Cmd::Start(start)).unwrap();
        let line = &seen.join().unwrap()[1];
        assert!(line.starts_with("PUT /me/player/play?device_id=d1 "), "{line}");
        assert!(
            line.contains(r#""context_uri":"spotify:playlist:p1""#)
                && line.contains(r#""offset":{"uri":"spotify:track:t1"}"#)
        );
    }

    #[test]
    fn a_removed_song_keeps_its_row() {
        let page = json!({ "total": 2, "items": [{ "item": null }, { "item": { "uri": "spotify:track:t2", "name": "Two" } }] });
        let (api, _seen) = fake(vec![signed_in(), ("200 OK", page.to_string())]);
        let (tracks, total) = api.songs("spotify:playlist:p1", 0).unwrap();
        assert_eq!((tracks.len(), total, tracks[1].name.as_str()), (2, 2, "Two"));
    }

    #[test]
    fn a_dropped_song_leaves_by_the_name_the_playlist_has() {
        let song =
            |uri: &str, name: &str| json!({ "item": { "uri": uri, "name": name, "artists": [{ "name": "Kiln" }] } });
        let page =
            json!({ "total": 2, "items": [song("spotify:track:a", "Clay"), song("spotify:track:b", "Belt Drive")] });
        let again = page.to_string();
        let (api, seen) =
            fake(vec![signed_in(), ("200 OK", page.to_string()), ("200 OK", "{}".into()), ("200 OK", again)]);
        let plays = |uri: &str, name: &str| Track {
            uri: uri.into(),
            name: name.into(),
            artist: "Kiln".into(),
            ..Default::default()
        };
        let (t, at) = api.drop("spotify:playlist:p1", &plays("spotify:track:other", "Belt Drive")).unwrap().unwrap();
        assert_eq!((t.uri.as_str(), at), ("spotify:track:b", 1));
        // A song from the queue that is not in the playlist changes nothing.
        assert_eq!(api.drop("spotify:playlist:p1", &plays("spotify:track:q", "Cooling Down")), Ok(None));
        let seen = seen.join().unwrap();
        assert!(
            seen[2].starts_with("DELETE /playlists/p1/items ")
                && seen[2].contains(r#"{"items":[{"uri":"spotify:track:b"}]}"#)
        );
        assert_eq!(seen.len(), 4);
    }

    #[test]
    fn the_newest_records_come_first() {
        let album = |id: &str, date: &str| json!({ "uri": id, "name": id, "release_date": date });
        let a = json!({ "items": [album("old", "2019"), album("a1", "2026-10-02"), album("a2", "2025-01")] });
        let b = json!({ "items": [album("a1", "2026-10-02"), album("b1", "2026-11-20")] });
        let (api, seen) = fake(vec![signed_in(), ("200 OK", a.to_string()), ("200 OK", b.to_string())]);
        let artist = |uri: &str| Collection { uri: uri.into(), ..Default::default() };
        let got = api.latest(&[artist("spotify:artist:x"), artist("spotify:artist:y")]).unwrap();
        assert_eq!(got.iter().map(|c| c.uri.as_str()).collect::<Vec<_>>(), ["b1", "a1", "a2"]);
        assert!(seen.join().unwrap()[2].starts_with("GET /artists/y/albums?"));
    }

    #[test]
    fn stops_asking_after_too_many_requests() {
        let quota = json!({ "error": { "status": 429, "reason": "QUOTA_EXCEEDED" } });
        let (api, seen) = fake(vec![signed_in(), ("429 Too Many Requests\r\nRetry-After: 120", quota.to_string())]);
        assert_eq!(api.now(), Err(Error::Wait(120)));
        // The second call must not reach the server.
        assert!(matches!(api.now(), Err(Error::Wait(_))));
        assert_eq!(seen.join().unwrap().len(), 2);
    }
}
