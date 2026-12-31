//! The Spotify client on this computer, over MPRIS on the session bus. It works without a sign-in and without Premium.

use crate::model::{Cmd, Now};

#[cfg(target_os = "macos")]
pub struct Local;

#[cfg(target_os = "macos")]
impl Local {
    pub fn find() -> Option<Local> {
        None
    }
    pub fn now(&self) -> Option<Now> {
        None
    }
    pub fn run(&self, _: &Cmd) -> Result<(), String> {
        Err("this works on Linux only".into())
    }
}

#[cfg(not(target_os = "macos"))]
pub use linux::Local;

#[cfg(not(target_os = "macos"))]
mod linux {
    use std::collections::HashMap;
    use std::time::Instant;

    use zbus::blocking::Connection;
    use zbus::zvariant::{ObjectPath, OwnedValue, Value};

    use super::{Cmd, Now};
    use crate::model::{Art, Device, Repeat, Track};

    const PATH: &str = "/org/mpris/MediaPlayer2";
    const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
    const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
    type Props = HashMap<String, OwnedValue>;

    pub struct Local {
        bus: Connection,
        name: String,
    }

    fn text(v: Option<&OwnedValue>) -> String {
        v.and_then(|v| v.downcast_ref::<String>().or(v.downcast_ref::<ObjectPath>().map(|p| p.to_string())).ok())
            .unwrap_or_default()
    }

    /// Players send whole numbers as signed or unsigned.
    fn number(v: Option<&OwnedValue>) -> u64 {
        let signed = |v: &OwnedValue| v.downcast_ref::<i64>().ok().map(|n| n.max(0) as u64);
        v.and_then(|v| signed(v).or(v.downcast_ref::<u64>().ok())).unwrap_or(0)
    }

    fn track(m: &Props) -> Option<Track> {
        // Spotify sends "/com/spotify/track/<id>", and older versions "spotify:track:<id>".
        let id = text(m.get("mpris:trackid"));
        let id = id.trim_start_matches("/com/").replace('/', ":");
        let name = text(m.get("xesam:title"));
        let artists: Vec<String> =
            m.get("xesam:artist").and_then(|v| Vec::try_from(v.try_clone().ok()?).ok()).unwrap_or_default();
        let art = text(m.get("mpris:artUrl"));
        (!name.is_empty()).then(|| Track {
            uri: id,
            name,
            artists: artists.join(", "),
            artist: artists.first().map(|a| a.to_string()).unwrap_or_default(),
            album: text(m.get("xesam:album")),
            art: Art { small: art.clone(), mid: art.clone(), large: art },
            ms: number(m.get("mpris:length")) / 1000,
            ..Default::default()
        })
    }

    impl Local {
        /// The official client, or spotifyd: both take a bus name that starts with "spotify".
        pub fn find() -> Option<Local> {
            let bus = Connection::session().ok()?;
            let dbus = Some("org.freedesktop.DBus");
            let reply = bus.call_method(dbus, "/org/freedesktop/DBus", dbus, "ListNames", &()).ok()?;
            let names: Vec<String> = reply.body().deserialize().ok()?;
            let name = names.into_iter().find(|n| n.starts_with("org.mpris.MediaPlayer2.spotify"))?;
            Some(Local { bus, name })
        }

        /// None once the client has quit.
        pub fn now(&self) -> Option<Now> {
            let reply =
                self.bus.call_method(Some(self.name.as_str()), PATH, Some(PROPERTIES), "GetAll", &(PLAYER,)).ok()?;
            let p: Props = reply.body().deserialize().ok()?;
            let meta = p.get("Metadata").and_then(|v| Props::try_from(v.try_clone().ok()?).ok()).unwrap_or_default();
            Some(Now {
                track: track(&meta),
                playing: text(p.get("PlaybackStatus")) == "Playing",
                ms: number(p.get("Position")) / 1000,
                at: Instant::now(),
                shuffle: p.get("Shuffle").is_some_and(|v| v.downcast_ref::<bool>() == Ok(true)),
                repeat: match text(p.get("LoopStatus")).as_str() {
                    "Playlist" => Repeat::All,
                    "Track" => Repeat::One,
                    _ => Repeat::Off,
                },
                volume: p.get("Volume").and_then(|v| v.downcast_ref::<f64>().ok()).map(|v| (v * 100.0).round() as u8),
                device: Some(Device {
                    id: String::new(),
                    name: "This computer".into(),
                    kind: "Computer".into(),
                    active: true,
                }),
                ..Default::default()
            })
        }

        pub fn run(&self, c: &Cmd) -> Result<(), String> {
            match c {
                Cmd::Play => self.call("Play", &()),
                Cmd::Pause => self.call("Pause", &()),
                Cmd::Next => self.call("Next", &()),
                Cmd::Prev => self.call("Previous", &()),
                Cmd::Skip(n) => (0..*n).try_for_each(|_| self.call("Next", &())),
                Cmd::Seek(ms) => {
                    let at = self.now().map_or(0, |n| n.ms);
                    self.call("Seek", &((*ms as i64 - at as i64) * 1000,))
                }
                Cmd::Volume(v) => self.set("Volume", Value::from(*v as f64 / 100.0)),
                Cmd::Shuffle(on) => self.set("Shuffle", Value::from(*on)),
                Cmd::Repeat(r) => {
                    let v = match r {
                        Repeat::Off => "None",
                        Repeat::All => "Playlist",
                        Repeat::One => "Track",
                    };
                    self.set("LoopStatus", Value::from(v))
                }
                Cmd::Start(s) => {
                    let uri = s.at.as_ref().or(s.context.as_ref()).or(s.uris.first()).ok_or("nothing to play")?;
                    self.call("OpenUri", &(uri,))
                }
                _ => Err("connect Spotify in Settings first".into()),
            }
        }

        fn call<B: zbus::export::serde::Serialize + zbus::zvariant::DynamicType>(
            &self,
            method: &str,
            body: &B,
        ) -> Result<(), String> {
            let r = self.bus.call_method(Some(self.name.as_str()), PATH, Some(PLAYER), method, body);
            r.map(|_| ()).map_err(|e| e.to_string())
        }

        fn set(&self, prop: &str, v: Value) -> Result<(), String> {
            let r = self.bus.call_method(Some(self.name.as_str()), PATH, Some(PROPERTIES), "Set", &(PLAYER, prop, v));
            r.map(|_| ()).map_err(|e| e.to_string())
        }
    }
}
