//! MPRIS on the session bus, so media keys, playerctl and bars see and control what plays.
//! The D-Bus side only reads a shared copy of the state and sends commands back to the window.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use eframe::egui;
use zbus::blocking::Connection;
use zbus::blocking::connection::Builder;
use zbus::interface;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Now {
    pub playing: bool,
    pub stopped: bool,
    pub title: String,
    pub url: String,
    pub length: f64,
    pub volume: f64,
    pub rate: f64,
    pub can_next: bool,
    pub can_prev: bool,
    /// Changes with each file, for `mpris:trackid`.
    pub track: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    PlayPause,
    Play,
    Pause,
    Stop,
    Next,
    Prev,
    SeekBy(f64),
    SeekTo(f64),
    Open(String),
    Volume(f64),
    Rate(f64),
    Raise,
    Quit,
}

#[derive(Default)]
struct State {
    now: Now,
    pos: f64,
}

#[derive(Clone)]
struct Shared {
    state: Arc<Mutex<State>>,
    tx: Sender<Cmd>,
    ctx: egui::Context,
}

impl Shared {
    fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
        self.ctx.request_repaint();
    }

    fn get<R>(&self, f: impl FnOnce(&State) -> R) -> R {
        f(&self.state.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

fn us(secs: f64) -> i64 {
    (secs * 1e6) as i64
}

fn track_path(n: u64) -> ObjectPath<'static> {
    ObjectPath::try_from(format!("/dev/soroi/matinee/track/{n}"))
        .unwrap_or_else(|_| ObjectPath::from_static_str_unchecked("/"))
}

fn metadata(now: &Now) -> HashMap<String, OwnedValue> {
    let mut m = HashMap::new();
    let mut put = |k: &str, v: Value| {
        if let Ok(o) = OwnedValue::try_from(v) {
            m.insert(k.to_string(), o);
        }
    };
    put("mpris:trackid", Value::from(track_path(now.track)));
    if now.length > 0.0 {
        put("mpris:length", Value::from(us(now.length)));
    }
    if !now.title.is_empty() {
        put("xesam:title", Value::from(now.title.clone()));
    }
    if !now.url.is_empty() {
        put("xesam:url", Value::from(now.url.clone()));
    }
    m
}

fn status(now: &Now) -> &'static str {
    if now.stopped {
        "Stopped"
    } else if now.playing {
        "Playing"
    } else {
        "Paused"
    }
}

struct Root(Shared);

#[interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    fn raise(&self) {
        self.0.send(Cmd::Raise);
    }
    fn quit(&self) {
        self.0.send(Cmd::Quit);
    }
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn identity(&self) -> String {
        "Matinee".into()
    }
    #[zbus(property)]
    fn desktop_entry(&self) -> String {
        "matinee".into()
    }
    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        ["file", "http", "https"].map(String::from).to_vec()
    }
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }
}

struct Player(Shared);

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    fn next(&self) {
        self.0.send(Cmd::Next);
    }
    fn previous(&self) {
        self.0.send(Cmd::Prev);
    }
    fn pause(&self) {
        self.0.send(Cmd::Pause);
    }
    fn play_pause(&self) {
        self.0.send(Cmd::PlayPause);
    }
    fn stop(&self) {
        self.0.send(Cmd::Stop);
    }
    fn play(&self) {
        self.0.send(Cmd::Play);
    }
    fn seek(&self, offset: i64) {
        self.0.send(Cmd::SeekBy(offset as f64 / 1e6));
    }
    fn set_position(&self, track_id: ObjectPath<'_>, position: i64) {
        // The spec ignores calls for a track that no longer plays.
        if self.0.get(|s| track_path(s.now.track) == track_id) {
            self.0.send(Cmd::SeekTo(position as f64 / 1e6));
        }
    }
    fn open_uri(&self, uri: String) {
        let src = uri.strip_prefix("file://").map(String::from).unwrap_or(uri);
        self.0.send(Cmd::Open(src));
    }
    #[zbus(property)]
    fn playback_status(&self) -> String {
        self.0.get(|s| status(&s.now).to_string())
    }
    #[zbus(property)]
    fn rate(&self) -> f64 {
        self.0.get(|s| s.now.rate)
    }
    #[zbus(property)]
    fn set_rate(&mut self, v: f64) {
        self.0.send(Cmd::Rate(v));
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        self.0.get(|s| metadata(&s.now))
    }
    #[zbus(property)]
    fn volume(&self) -> f64 {
        self.0.get(|s| s.now.volume)
    }
    #[zbus(property)]
    fn set_volume(&mut self, v: f64) {
        self.0.send(Cmd::Volume(v));
    }
    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        self.0.get(|s| us(s.pos))
    }
    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        0.25
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        4.0
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.0.get(|s| s.now.can_next)
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.0.get(|s| s.now.can_prev)
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.0.get(|s| s.now.length > 0.0)
    }
    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
}

pub struct Mpris {
    conn: Connection,
    state: Arc<Mutex<State>>,
    last: Now,
    rx: Receiver<Cmd>,
}

impl Mpris {
    /// Takes `org.mpris.MediaPlayer2.matinee`, or a per-process name when another window has it.
    pub fn start(ctx: &egui::Context) -> Option<Mpris> {
        let state: Arc<Mutex<State>> = Default::default();
        let (tx, rx) = channel();
        let shared = Shared { state: state.clone(), tx, ctx: ctx.clone() };
        let names = [
            "org.mpris.MediaPlayer2.matinee".to_string(),
            format!("org.mpris.MediaPlayer2.matinee.instance{}", std::process::id()),
        ];
        for name in names {
            let conn = Builder::session()
                .and_then(|b| b.name(name.as_str()))
                .and_then(|b| b.serve_at(PATH, Root(shared.clone())))
                .and_then(|b| b.serve_at(PATH, Player(shared.clone())))
                .and_then(|b| b.build());
            match conn {
                Ok(conn) => return Some(Mpris { conn, state, last: Now::default(), rx }),
                Err(zbus::Error::NameTaken) => continue,
                Err(e) => {
                    eprintln!("matinee: MPRIS is off: {e}");
                    return None;
                }
            }
        }
        None
    }

    pub fn commands(&self) -> Vec<Cmd> {
        self.rx.try_iter().collect()
    }

    /// Shares the state and tells listeners what changed.
    pub fn update(&mut self, now: Now, pos: f64) {
        {
            let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
            s.now = now.clone();
            s.pos = pos;
        }
        if now == self.last {
            return;
        }
        let mut changed: HashMap<&str, Value> = HashMap::new();
        let old = &self.last;
        if status(&now) != status(old) {
            changed.insert("PlaybackStatus", Value::from(status(&now)));
        }
        if now.title != old.title || now.url != old.url || now.length != old.length || now.track != old.track {
            let md: HashMap<String, Value> = metadata(&now).into_iter().map(|(k, v)| (k, Value::from(v))).collect();
            changed.insert("Metadata", Value::from(md));
            changed.insert("CanSeek", Value::from(now.length > 0.0));
        }
        if now.volume != old.volume {
            changed.insert("Volume", Value::from(now.volume));
        }
        if now.rate != old.rate {
            changed.insert("Rate", Value::from(now.rate));
        }
        if now.can_next != old.can_next {
            changed.insert("CanGoNext", Value::from(now.can_next));
        }
        if now.can_prev != old.can_prev {
            changed.insert("CanGoPrevious", Value::from(now.can_prev));
        }
        self.last = now;
        if !changed.is_empty() {
            let _ = self.conn.emit_signal(
                None::<&str>,
                PATH,
                "org.freedesktop.DBus.Properties",
                "PropertiesChanged",
                &(PLAYER, changed, Vec::<&str>::new()),
            );
        }
    }

    /// Tells listeners that the position jumped.
    pub fn seeked(&self, pos: f64) {
        let _ = self.conn.emit_signal(None::<&str>, PATH, PLAYER, "Seeked", &(us(pos),));
    }
}
