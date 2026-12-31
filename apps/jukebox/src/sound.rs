//! Sound on this computer. It runs Soloist, Spotify's own player without a window, while Jukebox is open.
//! Spotify does not let others hand out Soloist, so every computer gets it from Spotify.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use eframe::egui;
use serde_json::Value;

use crate::model::{Art, Cmd, Collection, Device, Now, Queue, Repeat, Source, Start, Track};

const DOWNLOAD: &str = "https://soloist-builds.spotifycdn.com";
/// Where the person makes the key for Soloist.
pub const KEY_PAGE: &str = "https://developer.spotify.com/dashboard/soloist";
/// Spotify's builds stop working after 90 days.
const MAX_AGE: Duration = Duration::from_secs(30 * 24 * 3600);
/// Soloist's exit code for a build that is too old.
const EXPIRED: i32 = 10;

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Off,
    Downloading,
    Starting,
    /// It runs, and waits until the person picks it in a Spotify app.
    Pairing,
    Ready,
    Failed(String),
}

/// How Soloist plays. A change needs a new start.
#[derive(Clone, Debug, PartialEq)]
pub struct Tune {
    /// Soloist's word for how it evens out loud and quiet songs.
    pub loudness: String,
    /// Takes the sound card for itself, so nothing changes the sound on its way.
    pub exclusive: bool,
    pub volume: u8,
}

/// How many songs of the queue Jukebox shows. The events have only 10.
const QUEUE: &str = "50";

pub struct Sound {
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Drop for Sound {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

impl Sound {
    pub fn still(state: State) -> Sound {
        Sound { state: Arc::new(Mutex::new(state)), stop: Default::default(), worker: None }
    }

    /// Starts Soloist in the background, and downloads it first when it is missing or old. `key` replaces the saved key.
    /// `player` hears what it plays.
    pub fn start(ctx: egui::Context, key: Option<String>, tune: Tune, player: Sender<Cmd>) -> Sound {
        let (state, stop) = (Arc::new(Mutex::new(State::Starting)), Arc::new(AtomicBool::new(false)));
        let status = Status { state: state.clone(), ctx, player: Some(player) };
        let done = stop.clone();
        let worker = std::thread::spawn(move || {
            if let Err(e) = run(&status, &done, key, &tune) {
                status.set(State::Failed(e));
            }
        });
        Sound { state, stop, worker: Some(worker) }
    }

    /// Goes through the states for the demo, without a download.
    pub fn pretend(ctx: egui::Context) -> Sound {
        let sound = Sound::still(State::Downloading);
        let status = Status { state: sound.state.clone(), ctx, player: None };
        std::thread::spawn(move || {
            for (wait, state) in [(1, State::Pairing), (5, State::Ready)] {
                std::thread::sleep(Duration::from_secs(wait));
                status.set(state);
            }
        });
        sound
    }

    pub fn state(&self) -> State {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

#[derive(Clone)]
struct Status {
    state: Arc<Mutex<State>>,
    ctx: egui::Context,
    player: Option<Sender<Cmd>>,
}

impl Status {
    fn heard(&self, c: Cmd) {
        if let Some(p) = &self.player {
            let _ = p.send(c);
        }
    }

    fn set(&self, s: State) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = s;
        self.ctx.request_repaint();
    }
}

/// The name this computer has among the Spotify devices.
pub fn device_name() -> &'static str {
    static NAME: OnceLock<String> = OnceLock::new();
    NAME.get_or_init(|| {
        let host = Command::new("uname").arg("-n").output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
        let host = host.unwrap_or_default();
        match host.trim().split('.').next() {
            Some(h) if !h.is_empty() => format!("Jukebox on {h}"),
            _ => "Jukebox".into(),
        }
    })
}

/// The end of the archive's name for this computer.
fn archive() -> Option<&'static str> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => Some("x86_64"),
        ("linux", "aarch64") => Some("arm64"),
        ("linux", "arm") => Some("arm32"),
        ("macos", "aarch64") => Some("osx_arm64"),
        _ => None,
    }
}

/// Holds the program in `soloist`, and its key and sign-in in `data`.
fn home() -> Result<PathBuf, String> {
    let dir = dirs::data_local_dir().ok_or("No data folder")?.join("jukebox").join("soloist");
    fs::create_dir_all(dir.join("data")).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())?;
    }
    Ok(dir)
}

fn download(home: &Path) -> Result<(), String> {
    let name = archive().ok_or("Spotify has no player for this kind of computer")?;
    let new = home.join("new");
    let _ = fs::remove_dir_all(&new);
    fs::create_dir_all(&new).map_err(|e| e.to_string())?;
    let file = new.join("soloist.tar.gz");
    let config = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(600))).build();
    let mut resp = ureq::Agent::new_with_config(config)
        .get(format!("{DOWNLOAD}/soloist_release_{name}.tar.gz"))
        .call()
        .map_err(|e| format!("Cannot download the player: {e}"))?;
    let mut out = fs::File::create(&file).map_err(|e| e.to_string())?;
    std::io::copy(&mut resp.body_mut().as_reader(), &mut out)
        .map_err(|e| format!("Cannot download the player: {e}"))?;
    // -m gives the file today's date, which tells its age later.
    let tar = Command::new("tar").arg("-xmzf").arg(&file).arg("-C").arg(&new).status();
    if !tar.is_ok_and(|s| s.success()) {
        return Err("Cannot unpack the player".into());
    }
    fs::rename(new.join("soloist"), home.join("soloist")).map_err(|e| e.to_string())?;
    let _ = fs::remove_dir_all(&new);
    Ok(())
}

fn is_old(program: &Path) -> bool {
    let age = fs::metadata(program).and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok());
    age.is_none_or(|a| a > MAX_AGE)
}

/// Hands the key over on stdin, so that it never shows in a process list.
fn save_key(home: &Path, key: &str) -> Result<(), String> {
    let mut cmd = Command::new(home.join("soloist"));
    cmd.arg("setup-api-key").arg("--data-dir").arg(home.join("data"));
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Cannot start the player: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = writeln!(stdin, "{key}");
    }
    match child.wait() {
        Ok(s) if s.success() => Ok(()),
        _ => Err("The player did not take the key".into()),
    }
}

fn terminate(pid: u32) {
    let _ = Command::new("kill").arg(pid.to_string()).stderr(Stdio::null()).status();
}

/// Stops a Soloist that a crashed Jukebox left behind. It would play on, and block the new one.
fn stop_leftover(home: &Path) {
    let Ok(pid) = fs::read_to_string(home.join("data/soloist.pid")) else { return };
    let Ok(pid) = pid.trim().parse::<u32>() else { return };
    let ps = Command::new("ps").args(["-o", "args=", "-p", &pid.to_string()]).output();
    let program = home.join("soloist");
    if ps.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains(&*program.to_string_lossy())) {
        terminate(pid);
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn run(status: &Status, stop: &AtomicBool, key: Option<String>, tune: &Tune) -> Result<(), String> {
    let home = home()?;
    let program = home.join("soloist");
    stop_leftover(&home);
    if is_old(&program) {
        status.set(State::Downloading);
        let got = download(&home);
        // The build from last month still works, so a failed update can wait for the next start.
        if !program.exists() {
            got?;
        }
    }
    if let Some(k) = key {
        save_key(&home, &k)?;
    }
    let mut updated = false;
    while !stop.load(Ordering::Relaxed) {
        status.set(State::Starting);
        let log = home.join("data/jukebox.log");
        let out = fs::File::create(&log).map_err(|e| e.to_string())?;
        let cache = dirs::cache_dir().ok_or("No cache folder")?.join("jukebox");
        let mut child = Command::new(&program)
            .args(["--device-name", device_name(), "--integrator-name", "jukebox", "--ws", "127.0.0.1:0"])
            .args(["--volume-normalization", &tune.loudness, "--initial-volume", &tune.volume.to_string()])
            .args(tune.exclusive.then_some("--exclusive"))
            .arg("--data-dir")
            .arg(home.join("data"))
            // In MB. Without it the cache has no limit.
            .args(["--cache-size", "1000", "--cache-dir"])
            .arg(cache)
            .stdin(Stdio::null())
            .stdout(out.try_clone().map_err(|e| e.to_string())?)
            .stderr(out)
            .spawn()
            .map_err(|e| format!("Cannot start the player: {e}"))?;
        let Some(end) = watch(status, stop, &home, &mut child) else { return Ok(()) };
        if end.code() == Some(EXPIRED) && !updated {
            updated = true;
            status.set(State::Downloading);
            download(&home)?;
            continue;
        }
        let text = fs::read_to_string(&log).unwrap_or_default();
        let why = text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("it gave no reason");
        return Err(format!("The player stopped: {}", why.trim()));
    }
    Ok(())
}

/// Follows Soloist until it ends. None when Jukebox stopped it.
fn watch(status: &Status, stop: &AtomicBool, home: &Path, child: &mut Child) -> Option<ExitStatus> {
    let mut trace: Option<Child> = None;
    let mut next = Instant::now();
    let end = loop {
        if stop.load(Ordering::Relaxed) {
            terminate(child.id());
            let deadline = Instant::now() + Duration::from_secs(2);
            while matches!(child.try_wait(), Ok(None)) && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(50));
            }
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        if let Ok(Some(end)) = child.try_wait() {
            break Some(end);
        }
        // The trace cannot connect until Soloist is up, so it starts again until it stays.
        let ended = trace.as_mut().is_none_or(|t| !matches!(t.try_wait(), Ok(None)));
        if ended && Instant::now() >= next {
            next = Instant::now() + Duration::from_secs(1);
            trace = follow(status, home);
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    if let Some(mut t) = trace {
        let _ = t.kill();
        let _ = t.wait();
    }
    status.heard(Cmd::Heard(None));
    end
}

/// Starts `soloist ctl trace`, which prints one event per line, and reads the sign-in and the music from it.
fn follow(status: &Status, home: &Path) -> Option<Child> {
    let mut cmd = Command::new(home.join("soloist"));
    cmd.args(["ctl", "trace", "--data-dir"]).arg(home.join("data"));
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let out = child.stdout.take()?;
    let (status, home) = (status.clone(), home.to_path_buf());
    std::thread::spawn(move || {
        let mut here = Here::default();
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            let Some(v) = event(&line) else { continue };
            if v["type"] == "auth_state" {
                status.set(if v["logged_in"] == true { State::Ready } else { State::Pairing });
            }
            if v["type"] == "queue_changed" {
                status.heard(Cmd::HeardQueue(queue(&longer(&home).unwrap_or(v))));
            } else if here.take(&v) {
                let plays = here.active && here.now.track.is_some();
                status.heard(Cmd::Heard(plays.then(|| Box::new(here.now.clone()))));
            }
        }
        status.heard(Cmd::Heard(None));
    });
    Some(child)
}

/// The event of a trace line like `1747654321000 {"type":"auth_state","logged_in":true}`.
fn event(line: &str) -> Option<Value> {
    serde_json::from_str(line.split_once(' ')?.1).ok()
}

/// The queue with more than the 10 songs of an event.
fn longer(home: &Path) -> Option<Value> {
    let mut cmd = Command::new(home.join("soloist"));
    cmd.args(["ctl", "queue", QUEUE, "--json", "--data-dir"]).arg(home.join("data"));
    let out = cmd.stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    serde_json::from_slice(&out.stdout).ok()
}

fn queue(v: &Value) -> Queue {
    let songs = |k: &str| {
        let all = v[k].as_array().map_or(&[][..], |a| a).iter();
        let one = all.map(|q| Some((q["source"].as_str()?, track(&q["item"]).filter(|t| !t.name.is_empty())?)));
        // It stops at a song without a name, because a skip counts the songs before it.
        one.map_while(|q| q).collect::<Vec<_>>()
    };
    let from = |s: &str| match s {
        "queue" => Source::Added,
        "autoplay" => Source::Radio,
        _ => Source::List,
    };
    let (from, next) = songs("upcoming").into_iter().map(|(s, t)| (from(s), t)).unzip();
    Queue { next, from, before: songs("previous").into_iter().map(|(_, t)| t).collect() }
}

/// What this computer plays, kept up to date from the events.
#[derive(Default)]
struct Here {
    now: Now,
    /// Spotify plays on this computer, not on another device.
    active: bool,
}

impl Here {
    /// Takes an event. Returns whether it changed something.
    fn take(&mut self, v: &Value) -> bool {
        match v["type"].as_str().unwrap_or("") {
            "auth_state" | "device_changed" => self.active = v["is_active"] == true && v["logged_in"] != false,
            "playback_state" => {
                self.active = v["is_active"] == true;
                self.now.track = track(&v["item"]);
                self.now.playing = matches!(v["status"].as_str(), Some("playing" | "buffering"));
                self.context(&v["context"]);
                self.now.quality = quality(&v["audio_quality"]);
                self.now.volume = v["volume"].as_u64().map(|v| v.min(100) as u8);
                self.now.device = Some(Device {
                    name: device_name().into(),
                    kind: "Computer".into(),
                    active: true,
                    ..Device::default()
                });
                self.options(&v["options"]);
                self.position(&v["position"]);
            }
            "playback_changed" => {
                self.now.ms = self.now.position();
                self.now.at = Instant::now();
                self.now.playing = matches!(v["status"].as_str(), Some("playing" | "buffering"));
            }
            "context_changed" => self.context(&v["context"]),
            "position_sync" => self.position(&v["position"]),
            "volume_changed" => self.now.volume = v["volume"].as_u64().map(|v| v.min(100) as u8),
            "options_changed" => self.options(&v["options"]),
            _ => return false,
        }
        true
    }

    fn context(&mut self, v: &Value) {
        self.now.context = text(&v["uri"]);
        self.now.from = track(v).filter(|c| !c.name.is_empty()).map(|c| Collection {
            uri: c.uri,
            name: c.name,
            by: c.artists,
            art: c.art,
            ..Default::default()
        });
    }

    fn options(&mut self, v: &Value) {
        self.now.shuffle = v["shuffle"] == true;
        self.now.repeat = Repeat::from_key(v["repeat"].as_str().unwrap_or(""));
    }

    fn position(&mut self, v: &Value) {
        let unix = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        let age = v["timestamp_ms"].as_u64().map_or(0, |t| unix.saturating_sub(t));
        let moved = if self.now.playing { age } else { 0 };
        (self.now.ms, self.now.at) = (v["position_ms"].as_f64().unwrap_or(0.0) as u64 + moved, Instant::now());
    }
}

fn quality(v: &Value) -> String {
    match (v["tier"].as_str().unwrap_or(""), v["source_bit_depth"].as_u64()) {
        ("lossless", Some(bits)) => format!("Lossless {bits} bit"),
        ("lossless", None) => "Lossless".into(),
        ("very_high", _) => "Very high quality".into(),
        ("high", _) => "High quality".into(),
        ("normal", _) => "Normal quality".into(),
        ("low", _) => "Low quality".into(),
        _ => String::new(),
    }
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

fn track(v: &Value) -> Option<Track> {
    let uri = v["uri"].as_str().filter(|u| !u.is_empty())?;
    let d = &v["decorations"];
    let cover = |sizes: [&str; 3]| {
        let all = d["visual_identity"]["cover"].as_array()?;
        let found = sizes.iter().find_map(|s| all.iter().find(|c| c["size"] == *s)).or(all.first())?;
        Some(text(&found["url"]))
    };
    let creators = d["creators"].as_array().map_or(&[][..], |a| a);
    let artists: Vec<String> = creators
        .iter()
        .map(|c| text(&c["entity"]["decorations"]["identity"]["name"]))
        .filter(|n| !n.is_empty())
        .collect();
    Some(Track {
        uri: uri.into(),
        name: text(&d["identity"]["name"]),
        artists: artists.join(", "),
        artist: artists.first().cloned().unwrap_or_default(),
        album: text(&d["parent"]["entity"]["decorations"]["identity"]["name"]),
        art: Art {
            small: cover(["small", "default", "large"]).unwrap_or_default(),
            mid: cover(["default", "large", "small"]).unwrap_or_default(),
            large: cover(["xlarge", "large", "default"]).unwrap_or_default(),
        },
        ms: d["playback"]["duration_ms"].as_u64().unwrap_or(0),
        artist_uri: creators.first().map_or(String::new(), |c| text(&c["entity"]["uri"])),
        album_uri: text(&d["parent"]["entity"]["uri"]),
    })
}

/// Sends a command straight to Soloist. It takes about 20 ms, and the Web API goes over the internet.
/// False when it is not a command for Soloist, or when Soloist did not take it.
pub fn control(c: &Cmd) -> bool {
    calls(c).is_some_and(|calls| calls.iter().all(|args| ctl(args)))
}

/// Moves the music to this computer and starts what the person picked. False when Soloist cannot do it.
pub fn wake(c: &Cmd) -> bool {
    matches!(c, Cmd::Start(_)) && calls(c).is_some() && ctl(&["activate".into()]) && control(c)
}

fn ctl(args: &[String]) -> bool {
    let Ok(home) = home() else { return false };
    let mut cmd = Command::new(home.join("soloist"));
    cmd.arg("ctl").args(args).arg("--data-dir").arg(home.join("data"));
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn calls(c: &Cmd) -> Option<Vec<Vec<String>>> {
    let one = |args: &[&str]| Some(vec![args.iter().map(|a| a.to_string()).collect()]);
    match c {
        Cmd::Play => one(&["play"]),
        Cmd::Pause => one(&["pause"]),
        Cmd::Next => one(&["next"]),
        Cmd::Prev => one(&["prev"]),
        Cmd::Seek(ms) => one(&["seek", &ms.to_string()]),
        Cmd::Volume(v) => one(&["volume", &v.to_string()]),
        Cmd::Shuffle(on) => one(&["shuffle", if *on { "on" } else { "off" }]),
        Cmd::Repeat(r) => one(&["repeat", r.key()]),
        Cmd::Skip(n) => Some(vec![vec!["next".into()]; *n]),
        Cmd::Enqueue(t) if t.uri.starts_with("spotify:track:") => one(&["add-to-queue", &t.uri]),
        // It takes one URI and no first song. The Web API does the rest.
        Cmd::Start(Start { context: Some(c), at: None, on: None, .. }) => one(&["play", c]),
        Cmd::Start(Start { context: None, uris, on: None, .. }) if uris.len() == 1 => one(&["play", &uris[0]]),
        // On repeat the song would start again, and nothing new would come.
        Cmd::Radio { uri, .. } => Some(
            [&["activate"][..], &["repeat", "off"], &["play", uri]]
                .map(|c| c.iter().map(|a| a.to_string()).collect())
                .to_vec(),
        ),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn follows_the_music_from_the_trace() {
        let song = |name: &str| {
            json!({ "uri": format!("spotify:track:{name}"), "entity_type": "track", "decorations": {
                "identity": { "name": name },
                "visual_identity": { "cover": [{ "url": "s", "size": "small" }, { "url": "l", "size": "large" }] },
                "parent": { "entity": { "decorations": { "identity": { "name": "Album" } } } },
                "creators": [
                    { "entity": { "decorations": { "identity": { "name": "A" } } } },
                    { "entity": { "decorations": { "identity": { "name": "B" } } } }
                ],
                "playback": { "duration_ms": 210000 }
            } })
        };
        let state = json!({
            "type": "playback_state", "status": "paused", "is_active": true, "volume": 65, "item": song("one"),
            "context": { "uri": "spotify:playlist:p" }, "options": { "shuffle": true, "repeat": "track" },
            "position": { "position_ms": 45000, "timestamp_ms": 1747654321000u64, "speed": 0.0 }
        });
        let mut here = Here::default();
        assert!(here.take(&event(&format!("1747654321000 {state}")).unwrap()));
        let t = here.now.track.clone().unwrap();
        assert_eq!((t.name.as_str(), t.artists.as_str(), t.album.as_str(), t.ms), ("one", "A, B", "Album", 210000));
        assert_eq!((t.art.small.as_str(), t.art.mid.as_str(), t.art.large.as_str()), ("s", "l", "l"));
        assert_eq!((here.now.position(), here.now.volume, here.now.repeat), (45000, Some(65), Repeat::One));
        here.take(&json!({ "type": "volume_changed", "volume": 42 }));
        assert_eq!((here.now.volume, here.active), (Some(42), true));
        here.take(&json!({ "type": "device_changed", "is_active": false, "device_name": "Jukebox" }));
        assert!(!here.active);
    }

    #[test]
    fn the_queue_says_which_songs_are_from_the_radio() {
        let song = |name: &str, source: &str| {
            let item =
                json!({ "uri": format!("spotify:track:{name}"), "decorations": { "identity": { "name": name } } });
            json!({ "uid": name, "source": source, "item": item })
        };
        let q = queue(&json!({
            "upcoming": [song("a", "queue"), song("b", "context"), song("c", "autoplay"), song("", "autoplay"), song("d", "autoplay")],
            "previous": [song("z", "context")]
        }));
        assert_eq!(q.from, [Source::Added, Source::List, Source::Radio]);
        assert_eq!((q.next[2].name.as_str(), q.before[0].name.as_str(), q.next.len()), ("c", "z", 3));
    }
}
