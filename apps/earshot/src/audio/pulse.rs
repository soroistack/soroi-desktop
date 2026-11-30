//! The PulseAudio connection. It runs on its own thread, because libpulse objects cannot leave the
//! thread that made them. PipeWire serves the same API through pipewire-pulse.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use libpulse_binding as pa;
use pa::callbacks::ListResult;
use pa::context::introspect::Introspector;
use pa::context::subscribe::{Facility, InterestMaskSet};
use pa::context::{self, Context};
use pa::def::{BufferAttr, PortAvailable};
use pa::mainloop::api::MainloopInnerType;
use pa::mainloop::standard::{IterateResult, Mainloop};
use pa::proplist::Proplist;
use pa::sample::{Format, Spec};
use pa::stream::{self, PeekResult};
use pa::volume::{ChannelVolumes, Volume};

use super::{
    Card, Cmd, Device, DeviceIcon, Kind, Port, Profile, State, Stream, Target, short_channel,
};

const APP_ID: &str = "earshot";
/// Peak readings per second for each meter.
const PEAK_RATE: u32 = 30;

/// Wakes the audio thread from the UI thread, so a command runs at once.
pub struct Waker(*mut libpulse_sys::pa_mainloop);

// pa_mainloop_wakeup is thread-safe. The mainloop lives as long as the program, because its thread never ends.
unsafe impl Send for Waker {}
unsafe impl Sync for Waker {}

impl Waker {
    pub fn wake(&self) {
        unsafe { libpulse_sys::pa_mainloop_wakeup(self.0) };
    }
}

pub fn spawn(state: Arc<Mutex<State>>, ui: egui::Context) -> (Sender<Cmd>, Option<Waker>) {
    let (tx, rx) = mpsc::channel();
    let (ready_tx, ready_rx) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("pulse".into())
        .spawn(move || {
            let Some(mut ml) = Mainloop::new() else {
                let _ = ready_tx.send(None);
                fail(&state, &ui, "Cannot start the PulseAudio main loop");
                return;
            };
            let _ = ready_tx.send(Some(Waker(ml._inner.get_ptr())));
            loop {
                let err = session(&mut ml, &state, &ui, &rx);
                fail(&state, &ui, &err);
                // Waits before it tries again, for example while the audio server restarts.
                std::thread::sleep(Duration::from_secs(2));
                while rx.try_recv().is_ok() {}
            }
        })
        .expect("start pulse thread");
    let wake = ready_rx.recv().ok().flatten();
    (tx, wake)
}

fn fail(state: &Arc<Mutex<State>>, ui: &egui::Context, err: &str) {
    if let Ok(mut s) = state.lock() {
        *s = State {
            error: Some(err.to_string()),
            ..State::default()
        };
    }
    ui.request_repaint();
}

const SINKS: u8 = 1;
const SOURCES: u8 = 2;
const PLAYBACK: u8 = 4;
const RECORD: u8 = 8;
const CARDS: u8 = 16;
const SERVER: u8 = 32;
const ALL: u8 = 63;

type Shared = Arc<Mutex<State>>;

/// Runs until the connection drops. Returns why it dropped.
fn session(ml: &mut Mainloop, state: &Shared, ui: &egui::Context, rx: &Receiver<Cmd>) -> String {
    let mut props = Proplist::new().expect("proplist");
    let _ = props.set_str("application.name", "Earshot");
    let _ = props.set_str("application.id", APP_ID);
    let _ = props.set_str("application.icon_name", APP_ID);
    let Some(ctx) = Context::new_with_proplist(ml, "Earshot", &props) else {
        return "Cannot create a PulseAudio context".into();
    };
    let ctx = Rc::new(RefCell::new(ctx));
    if ctx
        .borrow_mut()
        .connect(None, context::FlagSet::NOFLAGS, None)
        .is_err()
    {
        return "Cannot reach the audio server. Is PipeWire or PulseAudio running?".into();
    }
    loop {
        if let IterateResult::Err(e) = ml.iterate(true) {
            return format!("Audio connection failed: {e}");
        }
        match ctx.borrow().get_state() {
            context::State::Ready => break,
            context::State::Failed | context::State::Terminated => {
                return "Cannot reach the audio server. Is PipeWire or PulseAudio running?".into();
            }
            _ => {}
        }
    }
    let me = ctx.borrow().get_index();

    let dirty = Rc::new(Cell::new(ALL));
    {
        let dirty = dirty.clone();
        ctx.borrow_mut()
            .set_subscribe_callback(Some(Box::new(move |facility, _, _| {
                let bit = match facility {
                    Some(Facility::Sink) => SINKS,
                    Some(Facility::Source) => SOURCES,
                    Some(Facility::SinkInput) => PLAYBACK,
                    Some(Facility::SourceOutput) => RECORD,
                    Some(Facility::Card) => CARDS,
                    Some(Facility::Server) => SERVER,
                    _ => 0,
                };
                dirty.set(dirty.get() | bit);
            })));
    }
    let mask = InterestMaskSet::SINK
        | InterestMaskSet::SOURCE
        | InterestMaskSet::SINK_INPUT
        | InterestMaskSet::SOURCE_OUTPUT
        | InterestMaskSet::CARD
        | InterestMaskSet::SERVER;
    ctx.borrow_mut().subscribe(mask, |_| {});

    // Set when a device or stream list changes, so the peak streams follow.
    let lists_changed = Rc::new(Cell::new(false));
    let mut peaks = Peaks::default();
    let mut intro = ctx.borrow().introspect();
    loop {
        if let IterateResult::Err(e) = ml.iterate(true) {
            return format!("Audio connection failed: {e}");
        }
        match ctx.borrow().get_state() {
            context::State::Failed | context::State::Terminated => {
                return "The audio server closed the connection".into();
            }
            _ => {}
        }
        run_commands(&ctx, &mut intro, rx);
        let d = dirty.replace(0);
        if d != 0 {
            refresh(&intro, d, state, ui, me, &lists_changed);
        }
        if lists_changed.replace(false) {
            peaks.sync(&ctx, state, ui);
        }
    }
}

/// Runs the queued commands. Of several volume changes for one control, only the last one runs.
fn run_commands(ctx: &Rc<RefCell<Context>>, intro: &mut Introspector, rx: &Receiver<Cmd>) {
    let mut cmds: Vec<Cmd> = Vec::new();
    while let Ok(c) = rx.try_recv() {
        if let Cmd::Volume(t, _) = &c {
            cmds.retain(|old| !matches!(old, Cmd::Volume(o, _) if o == t));
        }
        cmds.push(c);
    }
    for c in cmds {
        match c {
            Cmd::Volume(t, v) => {
                let cv = volumes(&v);
                match t.kind {
                    Kind::Sink => drop(intro.set_sink_volume_by_index(t.index, &cv, None)),
                    Kind::Source => drop(intro.set_source_volume_by_index(t.index, &cv, None)),
                    Kind::Playback => drop(intro.set_sink_input_volume(t.index, &cv, None)),
                    Kind::Record => drop(intro.set_source_output_volume(t.index, &cv, None)),
                }
            }
            Cmd::Mute(t, m) => match t.kind {
                Kind::Sink => drop(intro.set_sink_mute_by_index(t.index, m, None)),
                Kind::Source => drop(intro.set_source_mute_by_index(t.index, m, None)),
                Kind::Playback => drop(intro.set_sink_input_mute(t.index, m, None)),
                Kind::Record => drop(intro.set_source_output_mute(t.index, m, None)),
            },
            Cmd::Default(Kind::Sink, name) => {
                drop(ctx.borrow_mut().set_default_sink(&name, |_| {}))
            }
            Cmd::Default(Kind::Source, name) => {
                drop(ctx.borrow_mut().set_default_source(&name, |_| {}))
            }
            Cmd::Default(..) => {}
            Cmd::Port(t, port) => match t.kind {
                Kind::Sink => drop(intro.set_sink_port_by_index(t.index, &port, None)),
                Kind::Source => drop(intro.set_source_port_by_index(t.index, &port, None)),
                _ => {}
            },
            Cmd::Profile(card, profile) => {
                drop(intro.set_card_profile_by_index(card, &profile, None))
            }
            Cmd::Move(t, dev) => match t.kind {
                Kind::Playback => drop(intro.move_sink_input_by_index(t.index, dev, None)),
                Kind::Record => drop(intro.move_source_output_by_index(t.index, dev, None)),
                _ => {}
            },
        }
    }
}

fn volumes(v: &[u32]) -> ChannelVolumes {
    let mut cv = ChannelVolumes::default();
    let n = v.len().clamp(1, ChannelVolumes::CHANNELS_MAX as usize);
    cv.set_len(n as u8);
    for (slot, val) in cv.get_mut().iter_mut().zip(v) {
        *slot = Volume(*val);
    }
    cv
}

fn channels(map: &pa::channelmap::Map) -> Vec<String> {
    map.get()
        .iter()
        .map(|p| {
            pa::channelmap::Position::to_string(*p)
                .map_or_else(|| "?".into(), |s| short_channel(&s))
        })
        .collect()
}

fn text(s: &Option<std::borrow::Cow<'_, str>>) -> String {
    s.as_deref().unwrap_or_default().to_string()
}

/// Loads the lists that changed. Each list arrives in parts and replaces the old one when complete.
fn refresh(
    intro: &Introspector,
    bits: u8,
    state: &Shared,
    ui: &egui::Context,
    me: Option<u32>,
    changed: &Rc<Cell<bool>>,
) {
    // Writes `items` into the state when the list ends.
    fn collect<T: 'static>(
        state: &Shared,
        ui: &egui::Context,
        changed: &Rc<Cell<bool>>,
        put: fn(&mut State, Vec<T>),
    ) -> impl FnMut(ListResult<Option<T>>) + 'static {
        let mut items = Vec::new();
        let (state, ui, changed) = (state.clone(), ui.clone(), changed.clone());
        move |r| match r {
            ListResult::Item(Some(x)) => items.push(x),
            ListResult::Item(None) => {}
            ListResult::End => {
                if let Ok(mut s) = state.lock() {
                    put(&mut s, std::mem::take(&mut items));
                    s.connected = true;
                    s.error = None;
                }
                changed.set(true);
                ui.request_repaint();
            }
            ListResult::Error => items.clear(),
        }
    }

    if bits & SERVER != 0 {
        let (state, ui) = (state.clone(), ui.clone());
        intro.get_server_info(move |info| {
            if let Ok(mut s) = state.lock() {
                s.default_sink = text(&info.default_sink_name);
                s.default_source = text(&info.default_source_name);
                s.rate = info.sample_spec.rate;
                s.server = server_label(&text(&info.server_name), &text(&info.server_version));
            }
            ui.request_repaint();
        });
    }
    if bits & SINKS != 0 {
        let mut f = collect(state, ui, changed, |s, v| s.sinks = v);
        intro.get_sink_info_list(move |r| {
            f(map_list(r, |i| {
                let ports: Vec<Port> = i
                    .ports
                    .iter()
                    .map(|p| Port {
                        name: text(&p.name),
                        desc: text(&p.description),
                        plugged: p.available != PortAvailable::No,
                    })
                    .collect();
                let port = i.active_port.as_ref().map(|p| text(&p.name));
                let (desc, detail) = split_desc(&i.proplist, &text(&i.description));
                Some(Device {
                    index: i.index,
                    name: text(&i.name),
                    desc,
                    detail,
                    volume: i.volume.get().iter().map(|v| v.0).collect(),
                    channels: channels(&i.channel_map),
                    muted: i.mute,
                    icon: icon(&i.proplist, &text(&i.description), port.as_deref(), false),
                    ports,
                    port,
                    card: i.card,
                    monitor_source: Some(i.monitor_source),
                    is_monitor: false,
                })
            }))
        });
    }
    if bits & SOURCES != 0 {
        let mut f = collect(state, ui, changed, |s, v| s.sources = v);
        intro.get_source_info_list(move |r| {
            f(map_list(r, |i| {
                let ports: Vec<Port> = i
                    .ports
                    .iter()
                    .map(|p| Port {
                        name: text(&p.name),
                        desc: text(&p.description),
                        plugged: p.available != PortAvailable::No,
                    })
                    .collect();
                let port = i.active_port.as_ref().map(|p| text(&p.name));
                let is_monitor = i.monitor_of_sink.is_some();
                let (desc, detail) = split_desc(&i.proplist, &text(&i.description));
                Some(Device {
                    index: i.index,
                    name: text(&i.name),
                    desc,
                    detail,
                    volume: i.volume.get().iter().map(|v| v.0).collect(),
                    channels: channels(&i.channel_map),
                    muted: i.mute,
                    icon: if is_monitor {
                        DeviceIcon::Monitor
                    } else {
                        icon(&i.proplist, &text(&i.description), port.as_deref(), true)
                    },
                    ports,
                    port,
                    card: i.card,
                    monitor_source: None,
                    is_monitor,
                })
            }))
        });
    }
    if bits & PLAYBACK != 0 {
        let mut f = collect(state, ui, changed, |s, v| s.playback = v);
        intro.get_sink_input_info_list(move |r| {
            f(map_list(r, |i| {
                if hidden(&i.proplist) {
                    return None;
                }
                let (app, title) = names(&i.proplist, &text(&i.name));
                Some(Stream {
                    index: i.index,
                    app,
                    title,
                    device: i.sink,
                    volume: i.volume.get().iter().map(|v| v.0).collect(),
                    channels: channels(&i.channel_map),
                    muted: i.mute,
                    corked: i.corked,
                    has_volume: i.has_volume && i.volume_writable,
                })
            }))
        });
    }
    if bits & RECORD != 0 {
        let mut f = collect(state, ui, changed, |s, v| s.record = v);
        intro.get_source_output_info_list(move |r| {
            f(map_list(r, |i| {
                // Hides our own peak meters.
                if (me.is_some() && i.client == me) || hidden(&i.proplist) {
                    return None;
                }
                let (app, title) = names(&i.proplist, &text(&i.name));
                Some(Stream {
                    index: i.index,
                    app,
                    title,
                    device: i.source,
                    volume: i.volume.get().iter().map(|v| v.0).collect(),
                    channels: channels(&i.channel_map),
                    muted: i.mute,
                    corked: i.corked,
                    has_volume: i.has_volume && i.volume_writable,
                })
            }))
        });
    }
    if bits & CARDS != 0 {
        let mut f = collect(state, ui, changed, |s, v| s.cards = v);
        intro.get_card_info_list(move |r| {
            f(map_list(r, |i| {
                let mut profiles: Vec<_> = i.profiles.iter().collect();
                profiles.sort_by_key(|p| std::cmp::Reverse(p.priority));
                let desc = i
                    .proplist
                    .get_str("device.description")
                    .unwrap_or_else(|| text(&i.name));
                Some(Card {
                    index: i.index,
                    desc,
                    profiles: profiles
                        .into_iter()
                        .map(|p| Profile {
                            name: text(&p.name),
                            desc: text(&p.description),
                            available: p.available,
                        })
                        .collect(),
                    active: i.active_profile.as_ref().map(|p| text(&p.name)),
                })
            }))
        });
    }
}

fn map_list<I, T>(r: ListResult<&I>, f: impl FnOnce(&I) -> Option<T>) -> ListResult<Option<T>> {
    match r {
        ListResult::Item(i) => ListResult::Item(f(i)),
        ListResult::End => ListResult::End,
        ListResult::Error => ListResult::Error,
    }
}

/// "Alder Lake PCH-P High Definition Audio Controller Speaker" becomes "Speaker", with the card name as the detail.
/// Every device of one card starts with the card name, so the useful part is otherwise cut off.
fn split_desc(p: &Proplist, desc: &str) -> (String, String) {
    let card = p.get_str("device.description").unwrap_or_default();
    let part = p.get_str("device.profile.description").unwrap_or_default();
    let rest = desc
        .strip_prefix(card.as_str())
        .map(str::trim)
        .unwrap_or_default();
    if card.is_empty() || desc == card || rest.is_empty() {
        return (desc.to_string(), String::new());
    }
    let name = if part.is_empty() {
        rest.to_string()
    } else {
        part
    };
    (name, card)
}

/// "PulseAudio (on PipeWire 1.6.10)" becomes "PipeWire 1.6.10".
fn server_label(name: &str, version: &str) -> String {
    if let Some(rest) = name.split("(on ").nth(1) {
        return rest.trim_end_matches(')').to_string();
    }
    format!("{name} {version}").trim().to_string()
}

/// Peak meters of other mixers. They are not apps the user wants to control.
fn hidden(p: &Proplist) -> bool {
    let id = p.get_str("application.id").unwrap_or_default();
    let media = p.get_str("media.name").unwrap_or_default();
    id == APP_ID
        || id == "org.PulseAudio.pavucontrol"
        || id.contains("pwvucontrol")
        || media == "Peak detect"
}

/// The app name, and the stream title when it says something more.
fn names(p: &Proplist, stream_name: &str) -> (String, String) {
    let app = p
        .get_str("application.name")
        .or_else(|| p.get_str("application.process.binary"))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| stream_name.to_string());
    let title = p
        .get_str("media.name")
        .unwrap_or_else(|| stream_name.to_string());
    let title = if title.eq_ignore_ascii_case(&app) || title.is_empty() {
        String::new()
    } else {
        title
    };
    (app, title)
}

fn icon(p: &Proplist, desc: &str, port: Option<&str>, input: bool) -> DeviceIcon {
    let form = p.get_str("device.form_factor").unwrap_or_default();
    let icon_name = p.get_str("device.icon_name").unwrap_or_default();
    let all = format!("{form} {icon_name} {desc} {}", port.unwrap_or_default()).to_lowercase();
    if all.contains("hdmi")
        || all.contains("displayport")
        || icon_name.contains("video-display")
        || form == "tv"
    {
        DeviceIcon::Hdmi
    } else if form == "headset" || form == "hands-free" || all.contains("headset") {
        DeviceIcon::Headset
    } else if input {
        DeviceIcon::Mic
    } else if all.contains("headphone") {
        DeviceIcon::Headphones
    } else {
        DeviceIcon::Speaker
    }
}

/// One recording stream per meter, with peak detection. The server sends one peak value per fragment.
#[derive(Default)]
struct Peaks {
    streams: HashMap<Target, (u32, Rc<RefCell<stream::Stream>>)>,
}

impl Peaks {
    fn sync(&mut self, ctx: &Rc<RefCell<Context>>, state: &Shared, ui: &egui::Context) {
        let want: HashMap<Target, (u32, Option<u32>)> = {
            let Ok(s) = state.lock() else { return };
            let mut w = HashMap::new();
            for d in &s.sinks {
                if let Some(m) = d.monitor_source {
                    w.insert(
                        Target {
                            kind: Kind::Sink,
                            index: d.index,
                        },
                        (m, None),
                    );
                }
            }
            for d in &s.sources {
                w.insert(
                    Target {
                        kind: Kind::Source,
                        index: d.index,
                    },
                    (d.index, None),
                );
            }
            for st in &s.playback {
                if let Some(m) = s.sink(st.device).and_then(|d| d.monitor_source) {
                    w.insert(
                        Target {
                            kind: Kind::Playback,
                            index: st.index,
                        },
                        (m, Some(st.index)),
                    );
                }
            }
            w
        };
        self.streams.retain(|t, (src, s)| {
            let keep = want.get(t).is_some_and(|(w, _)| w == src);
            if !keep {
                let _ = s.borrow_mut().disconnect();
            }
            keep
        });
        for (t, (src, input)) in want {
            if self.streams.contains_key(&t) {
                continue;
            }
            if let Some(s) = open_peak(ctx, t, src, input, state, ui) {
                self.streams.insert(t, (src, s));
            }
        }
        if let Ok(mut s) = state.lock() {
            let live = &self.streams;
            s.peaks.retain(|t, _| live.contains_key(t));
        }
    }
}

fn open_peak(
    ctx: &Rc<RefCell<Context>>,
    target: Target,
    source: u32,
    input: Option<u32>,
    state: &Shared,
    ui: &egui::Context,
) -> Option<Rc<RefCell<stream::Stream>>> {
    let spec = Spec {
        format: Format::F32le,
        channels: 1,
        rate: PEAK_RATE,
    };
    let mut props = Proplist::new()?;
    let _ = props.set_str("application.id", APP_ID);
    let s = stream::Stream::new_with_proplist(
        &mut ctx.borrow_mut(),
        "Earshot peak",
        &spec,
        None,
        &mut props,
    )?;
    let s = Rc::new(RefCell::new(s));
    if let Some(i) = input {
        s.borrow_mut().set_monitor_stream(i).ok()?;
    }
    let weak = Rc::downgrade(&s);
    let (state, ui) = (state.clone(), ui.clone());
    let mut last = 0.0f32;
    s.borrow_mut().set_read_callback(Some(Box::new(move |_| {
        let Some(s) = weak.upgrade() else { return };
        let Ok(mut s) = s.try_borrow_mut() else {
            return;
        };
        let mut peak = None::<f32>;
        loop {
            match s.peek() {
                Ok(PeekResult::Data(d)) => {
                    for c in d.as_chunks::<4>().0 {
                        let v = f32::from_le_bytes(*c).abs().min(1.0);
                        peak = Some(peak.map_or(v, |p| p.max(v)));
                    }
                    let _ = s.discard();
                }
                Ok(PeekResult::Hole(_)) => {
                    let _ = s.discard();
                }
                Ok(PeekResult::Empty) | Err(_) => break,
            }
        }
        let Some(v) = peak else { return };
        if let Ok(mut st) = state.lock() {
            st.peaks.insert(target, (v, Instant::now()));
        }
        // Silence repeats 0, so it does not repaint.
        if (v - last).abs() > 0.004 {
            ui.request_repaint();
        }
        last = v;
    })));
    let attr = BufferAttr {
        maxlength: u32::MAX,
        tlength: 0,
        prebuf: 0,
        minreq: 0,
        fragsize: 4,
    };
    let flags = stream::FlagSet::DONT_MOVE
        | stream::FlagSet::PEAK_DETECT
        | stream::FlagSet::ADJUST_LATENCY
        | stream::FlagSet::DONT_INHIBIT_AUTO_SUSPEND;
    let dev = source.to_string();
    s.borrow_mut()
        .connect_record(Some(&dev), Some(&attr), flags)
        .ok()?;
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_labels() {
        assert_eq!(
            server_label("PulseAudio (on PipeWire 1.6.10)", "15.0.0"),
            "PipeWire 1.6.10"
        );
        assert_eq!(server_label("pulseaudio", "17.0"), "pulseaudio 17.0");
    }
}
