//! Made-up devices and apps for screenshots and for trying the app without touching real audio.

use std::sync::OnceLock;
use std::time::Instant;

use super::{Card, Cmd, Device, DeviceIcon, Kind, NORM, Port, Profile, State, Stream, Target};

fn pct(p: u32) -> u32 {
    NORM * p / 100
}

fn stereo() -> Vec<String> {
    vec!["L".into(), "R".into()]
}

fn device(index: u32, name: &str, desc: &str, vol: &[u32], icon: DeviceIcon) -> Device {
    Device {
        index,
        name: name.into(),
        desc: desc.into(),
        detail: String::new(),
        volume: vol.iter().map(|&p| pct(p)).collect(),
        channels: if vol.len() == 1 {
            vec!["M".into()]
        } else {
            stereo()
        },
        muted: false,
        ports: Vec::new(),
        port: None,
        card: None,
        monitor_source: None,
        is_monitor: false,
        icon,
    }
}

fn stream(index: u32, app: &str, title: &str, device: u32, vol: u32) -> Stream {
    Stream {
        index,
        app: app.into(),
        title: title.into(),
        device,
        volume: vec![pct(vol), pct(vol)],
        channels: stereo(),
        muted: false,
        corked: false,
        has_volume: true,
    }
}

fn profile(name: &str, desc: &str, available: bool) -> Profile {
    Profile {
        name: name.into(),
        desc: desc.into(),
        available,
    }
}

pub fn state() -> State {
    let mut speakers = device(
        41,
        "alsa_output.speaker",
        "Speakers",
        &[64, 64],
        DeviceIcon::Speaker,
    );
    speakers.ports = vec![
        Port {
            name: "speaker".into(),
            desc: "Speaker".into(),
            plugged: true,
        },
        Port {
            name: "headphones".into(),
            desc: "Headphones".into(),
            plugged: false,
        },
    ];
    speakers.port = Some("speaker".into());
    speakers.card = Some(1);
    speakers.detail = "Built-in Audio".into();
    speakers.monitor_source = Some(42);
    let mut sony = device(
        57,
        "bluez_output.wh1000xm5",
        "WH-1000XM5",
        &[48, 48],
        DeviceIcon::Headphones,
    );
    sony.card = Some(2);
    let mut hdmi = device(
        63,
        "alsa_output.hdmi",
        "LG UltraFine",
        &[100, 100],
        DeviceIcon::Hdmi,
    );
    hdmi.muted = true;
    hdmi.card = Some(1);
    hdmi.detail = "HDMI 1".into();

    let mut mic = device(
        44,
        "alsa_input.mic",
        "Built-in Microphone",
        &[82, 82],
        DeviceIcon::Mic,
    );
    mic.card = Some(1);
    mic.detail = "Built-in Audio".into();
    let mut usb = device(
        71,
        "alsa_input.usb_yeti",
        "Yeti Nano",
        &[100],
        DeviceIcon::Mic,
    );
    usb.muted = false;
    let mut monitor = device(
        42,
        "alsa_output.speaker.monitor",
        "Monitor of Speakers",
        &[100, 100],
        DeviceIcon::Monitor,
    );
    monitor.is_monitor = true;

    let mut slack = stream(112, "Slack", "Notification", 41, 60);
    slack.corked = true;
    let mut obs = stream(120, "OBS Studio", "Desktop Audio", 42, 100);
    obs.channels = stereo();

    State {
        connected: true,
        error: None,
        server: "PipeWire 1.6.10".into(),
        rate: 48000,
        default_sink: speakers.name.clone(),
        default_source: mic.name.clone(),
        sinks: vec![speakers, sony, hdmi],
        sources: vec![mic, usb, monitor],
        playback: vec![
            stream(101, "Spotify", "Nils Frahm, Says", 41, 72),
            stream(104, "Firefox", "Lo-fi beats to code to", 41, 100),
            stream(108, "Discord", "Voice", 57, 85),
            slack,
        ],
        record: vec![stream(118, "Discord", "Voice", 44, 100), obs],
        cards: vec![
            Card {
                index: 1,
                desc: "Built-in Audio".into(),
                profiles: vec![
                    profile("HiFi", "Play HiFi quality Music", true),
                    profile("pro-audio", "Pro Audio", true),
                    profile("off", "Off", true),
                ],
                active: Some("HiFi".into()),
            },
            Card {
                index: 2,
                desc: "WH-1000XM5".into(),
                profiles: vec![
                    profile(
                        "a2dp-sink",
                        "High Fidelity Playback (A2DP Sink, codec LDAC)",
                        true,
                    ),
                    profile(
                        "headset-head-unit",
                        "Headset Head Unit (HSP/HFP, codec mSBC)",
                        true,
                    ),
                    profile("off", "Off", true),
                ],
                active: Some("a2dp-sink".into()),
            },
        ],
        peaks: Default::default(),
    }
}

/// Fills the peaks with a moving made-up level, so the meters move in demo mode.
pub fn animate(s: &mut State) {
    static START: OnceLock<Instant> = OnceLock::new();
    let t = START.get_or_init(Instant::now).elapsed().as_secs_f32();
    let now = Instant::now();
    let wave = |seed: f32| {
        let v = 0.55 + 0.25 * (t * 2.3 + seed).sin() + 0.15 * (t * 7.1 + seed * 3.0).sin();
        v.clamp(0.0, 1.0)
    };
    let gain = |v: &[u32], muted: bool| {
        if muted {
            0.0
        } else {
            (super::level(v) as f32 / NORM as f32).powi(3).min(1.0)
        }
    };
    s.peaks.clear();
    for st in &s.playback {
        if st.corked {
            continue;
        }
        let v = wave(st.index as f32) * gain(&st.volume, st.muted);
        s.peaks.insert(
            Target {
                kind: Kind::Playback,
                index: st.index,
            },
            (v, now),
        );
    }
    for d in &s.sinks {
        let streams = s.playback.iter().filter(|p| p.device == d.index);
        let v = streams
            .map(|p| {
                s.peaks
                    .get(&Target {
                        kind: Kind::Playback,
                        index: p.index,
                    })
                    .map_or(0.0, |x| x.0)
            })
            .fold(0.0, f32::max);
        s.peaks.insert(
            Target {
                kind: Kind::Sink,
                index: d.index,
            },
            ((v * gain(&d.volume, d.muted)).min(1.0), now),
        );
    }
    for d in &s.sources {
        let v = if d.is_monitor {
            0.0
        } else {
            wave(d.index as f32 * 1.7) * 0.7 * gain(&d.volume, d.muted)
        };
        s.peaks.insert(
            Target {
                kind: Kind::Source,
                index: d.index,
            },
            (v, now),
        );
    }
}

pub fn apply(s: &mut State, cmd: Cmd) {
    match cmd {
        Cmd::Volume(t, v) => {
            if let Some(vol) = volume_mut(s, t) {
                *vol = v;
            }
        }
        Cmd::Mute(t, m) => {
            if let Some(muted) = muted_mut(s, t) {
                *muted = m;
            }
        }
        Cmd::Default(Kind::Sink, name) => s.default_sink = name,
        Cmd::Default(Kind::Source, name) => s.default_source = name,
        Cmd::Default(..) => {}
        Cmd::Port(t, port) => {
            let list = if t.kind == Kind::Sink {
                &mut s.sinks
            } else {
                &mut s.sources
            };
            if let Some(d) = list.iter_mut().find(|d| d.index == t.index) {
                d.port = Some(port);
            }
        }
        Cmd::Profile(card, profile) => {
            if let Some(c) = s.cards.iter_mut().find(|c| c.index == card) {
                c.active = Some(profile);
            }
        }
        Cmd::Move(t, dev) => {
            let list = if t.kind == Kind::Playback {
                &mut s.playback
            } else {
                &mut s.record
            };
            if let Some(st) = list.iter_mut().find(|st| st.index == t.index) {
                st.device = dev;
            }
        }
    }
}

fn volume_mut(s: &mut State, t: Target) -> Option<&mut Vec<u32>> {
    match t.kind {
        Kind::Sink => s
            .sinks
            .iter_mut()
            .find(|d| d.index == t.index)
            .map(|d| &mut d.volume),
        Kind::Source => s
            .sources
            .iter_mut()
            .find(|d| d.index == t.index)
            .map(|d| &mut d.volume),
        Kind::Playback => s
            .playback
            .iter_mut()
            .find(|d| d.index == t.index)
            .map(|d| &mut d.volume),
        Kind::Record => s
            .record
            .iter_mut()
            .find(|d| d.index == t.index)
            .map(|d| &mut d.volume),
    }
}

fn muted_mut(s: &mut State, t: Target) -> Option<&mut bool> {
    match t.kind {
        Kind::Sink => s
            .sinks
            .iter_mut()
            .find(|d| d.index == t.index)
            .map(|d| &mut d.muted),
        Kind::Source => s
            .sources
            .iter_mut()
            .find(|d| d.index == t.index)
            .map(|d| &mut d.muted),
        Kind::Playback => s
            .playback
            .iter_mut()
            .find(|d| d.index == t.index)
            .map(|d| &mut d.muted),
        Kind::Record => s
            .record
            .iter_mut()
            .find(|d| d.index == t.index)
            .map(|d| &mut d.muted),
    }
}
