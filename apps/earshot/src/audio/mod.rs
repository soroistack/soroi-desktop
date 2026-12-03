mod coreaudio;
pub mod demo;
#[cfg(not(target_os = "macos"))]
mod pulse;

#[cfg(target_os = "macos")]
use coreaudio as backend;
#[cfg(not(target_os = "macos"))]
use pulse as backend;

use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;

/// 100 percent, in PulseAudio volume units.
pub const NORM: u32 = 0x10000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Sink,
    Source,
    Playback,
    Record,
}

/// One volume control: a device or a stream.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Target {
    pub kind: Kind,
    pub index: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Port {
    pub name: String,
    pub desc: String,
    /// False when the jack reports nothing plugged in.
    pub plugged: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub index: u32,
    pub name: String,
    pub desc: String,
    /// The sound card, when `desc` is only the part of it.
    pub detail: String,
    pub volume: Vec<u32>,
    pub channels: Vec<String>,
    pub muted: bool,
    pub ports: Vec<Port>,
    pub port: Option<String>,
    pub card: Option<u32>,
    /// Sinks: the source that records what the sink plays.
    pub monitor_source: Option<u32>,
    /// Sources: true when the source is the monitor of a sink.
    pub is_monitor: bool,
    pub icon: DeviceIcon,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceIcon {
    Speaker,
    Headphones,
    Headset,
    Mic,
    Hdmi,
    Monitor,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stream {
    pub index: u32,
    pub app: String,
    pub title: String,
    pub device: u32,
    pub volume: Vec<u32>,
    pub channels: Vec<String>,
    pub muted: bool,
    pub corked: bool,
    /// Some streams (passthrough, some capture) have no volume of their own.
    pub has_volume: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub name: String,
    pub desc: String,
    pub available: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Card {
    pub index: u32,
    pub desc: String,
    pub profiles: Vec<Profile>,
    pub active: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub connected: bool,
    pub error: Option<String>,
    pub server: String,
    pub rate: u32,
    pub default_sink: String,
    pub default_source: String,
    pub sinks: Vec<Device>,
    pub sources: Vec<Device>,
    pub playback: Vec<Stream>,
    pub record: Vec<Stream>,
    pub cards: Vec<Card>,
    /// Latest peak from 0 to 1 and when it came, per sink, source and playback stream.
    pub peaks: HashMap<Target, (f32, Instant)>,
}

impl State {
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub fn sink(&self, index: u32) -> Option<&Device> {
        self.sinks.iter().find(|d| d.index == index)
    }

    pub fn peak(&self, t: Target) -> f32 {
        match t.kind {
            // A recording stream's level is the level of the source it records.
            // A monitor source has no meter of its own. Its sink has the same level.
            Kind::Record => {
                let Some(s) = self.record.iter().find(|s| s.index == t.index) else {
                    return 0.0;
                };
                match self
                    .sinks
                    .iter()
                    .find(|d| d.monitor_source == Some(s.device))
                {
                    Some(sink) => self.peak(Target {
                        kind: Kind::Sink,
                        index: sink.index,
                    }),
                    None => self.peak(Target {
                        kind: Kind::Source,
                        index: s.device,
                    }),
                }
            }
            // A suspended device sends no data, so an old reading means silence.
            _ => match self.peaks.get(&t) {
                Some((v, at)) if at.elapsed() < Duration::from_millis(300) => *v,
                _ => 0.0,
            },
        }
    }
}

#[derive(Clone, Debug)]
pub enum Cmd {
    Volume(Target, Vec<u32>),
    Mute(Target, bool),
    Default(Kind, String),
    Port(Target, String),
    Profile(u32, String),
    /// Moves a playback or record stream to another device.
    Move(Target, u32),
}

/// The UI side of the audio connection.
pub struct Audio {
    pub state: Arc<Mutex<State>>,
    tx: Option<Sender<Cmd>>,
    wake: Option<backend::Waker>,
}

impl Audio {
    pub fn connect(ctx: egui::Context) -> Audio {
        let state = Arc::new(Mutex::new(State::default()));
        let (tx, wake) = backend::spawn(state.clone(), ctx);
        Audio {
            state,
            tx: Some(tx),
            wake,
        }
    }

    /// Made-up devices and apps, for screenshots. Commands change the made-up state.
    pub fn demo() -> Audio {
        Audio {
            state: Arc::new(Mutex::new(demo::state())),
            tx: None,
            wake: None,
        }
    }

    pub fn snapshot(&self) -> State {
        let mut s = self.state.lock().map(|s| s.clone()).unwrap_or_default();
        if self.tx.is_none() {
            demo::animate(&mut s);
        }
        s
    }

    pub fn send(&self, cmd: Cmd) {
        match &self.tx {
            Some(tx) => {
                if tx.send(cmd).is_ok()
                    && let Some(w) = &self.wake
                {
                    w.wake();
                }
            }
            None => {
                if let Ok(mut s) = self.state.lock() {
                    demo::apply(&mut s, cmd);
                }
            }
        }
    }
}

/// "front-left" becomes "L". Unknown positions keep their own name.
pub fn short_channel(pos: &str) -> String {
    match pos {
        "mono" => "M",
        "front-left" | "left" => "L",
        "front-right" | "right" => "R",
        "front-center" | "center" => "C",
        "lfe" | "subwoofer" => "LFE",
        "rear-left" => "RL",
        "rear-right" => "RR",
        "rear-center" => "RC",
        "side-left" => "SL",
        "side-right" => "SR",
        "front-left-of-center" => "FLC",
        "front-right-of-center" => "FRC",
        other => return other.to_string(),
    }
    .to_string()
}

/// Sets every channel to `level` but keeps the balance between them, like pa_cvolume_scale.
pub fn scale(volume: &[u32], level: u32) -> Vec<u32> {
    let max = volume.iter().copied().max().unwrap_or(0);
    if max == 0 {
        return vec![level; volume.len().max(1)];
    }
    volume
        .iter()
        .map(|&v| ((v as u64 * level as u64) / max as u64) as u32)
        .collect()
}

pub fn level(volume: &[u32]) -> u32 {
    volume.iter().copied().max().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scale_keeps_balance() {
        assert_eq!(scale(&[NORM, NORM / 2], NORM / 2), vec![NORM / 2, NORM / 4]);
        assert_eq!(scale(&[0, 0], NORM), vec![NORM, NORM]);
        assert_eq!(scale(&[], NORM), vec![NORM]);
    }

    #[test]
    fn channel_names_are_short() {
        assert_eq!(short_channel("front-left"), "L");
        assert_eq!(short_channel("lfe"), "LFE");
        assert_eq!(short_channel("aux3"), "aux3");
    }

    #[test]
    fn record_streams_show_their_source_level() {
        let mut s = State::default();
        s.record.push(Stream {
            index: 7,
            app: "Zoom".into(),
            title: String::new(),
            device: 3,
            volume: vec![NORM],
            channels: vec!["M".into()],
            muted: false,
            corked: false,
            has_volume: true,
        });
        s.peaks.insert(
            Target {
                kind: Kind::Source,
                index: 3,
            },
            (0.5, Instant::now()),
        );
        assert_eq!(
            s.peak(Target {
                kind: Kind::Record,
                index: 7
            }),
            0.5
        );
        assert_eq!(
            s.peak(Target {
                kind: Kind::Record,
                index: 8
            }),
            0.0
        );
    }
}

/// Runs against the real audio server. Needs a null sink named earshot_test:
/// `pactl load-module module-null-sink sink_name=earshot_test`, then `cargo test -- --ignored`.
#[cfg(test)]
mod live {
    use super::*;

    fn wait(audio: &Audio, ok: impl Fn(&State) -> bool) -> State {
        for _ in 0..100 {
            let s = audio.snapshot();
            if ok(&s) {
                return s;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        panic!("timed out");
    }

    fn pactl(args: &[&str]) -> String {
        let out = std::process::Command::new("pactl")
            .args(args)
            .output()
            .expect("pactl");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    #[test]
    #[ignore]
    fn commands_reach_the_server() {
        let audio = Audio::connect(egui::Context::default());
        let s = wait(&audio, |s| s.sinks.iter().any(|d| d.name == "earshot_test"));
        let d = s
            .sinks
            .iter()
            .find(|d| d.name == "earshot_test")
            .unwrap()
            .clone();
        let t = Target {
            kind: Kind::Sink,
            index: d.index,
        };

        audio.send(Cmd::Volume(t, scale(&d.volume, NORM / 2)));
        wait(&audio, |s| {
            s.sinks
                .iter()
                .any(|x| x.index == d.index && level(&x.volume) == NORM / 2)
        });
        assert!(pactl(&["get-sink-volume", "earshot_test"]).contains("50%"));

        audio.send(Cmd::Mute(t, true));
        wait(&audio, |s| {
            s.sinks.iter().any(|x| x.index == d.index && x.muted)
        });
        assert!(pactl(&["get-sink-mute", "earshot_test"]).contains("yes"));

        let old = s.default_sink.clone();
        audio.send(Cmd::Default(Kind::Sink, "earshot_test".into()));
        wait(&audio, |s| s.default_sink == "earshot_test");
        audio.send(Cmd::Default(Kind::Sink, old.clone()));
        wait(&audio, |s| s.default_sink == old);
    }
}
