//! macOS backend: Core Audio devices, their volume and mute, and the default output and input.
//! macOS has no per-app volume and no shared level meter, so the app lists and the meters stay empty.
//! The thread polls, because volume keys and System Settings change things too.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use super::{DeviceIcon, short_channel};

/// A four-character code, like `'dev#'` in the Core Audio headers.
pub const fn fourcc(s: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*s)
}

/// Core Audio numbers channels from 1. Two channels are left and right, as in every stereo device.
pub fn channel_names(n: usize) -> Vec<String> {
    match n {
        0 => Vec::new(),
        1 => vec![short_channel("mono")],
        2 => vec![short_channel("front-left"), short_channel("front-right")],
        _ => (1..=n).map(|i| format!("{i}")).collect(),
    }
}

/// The channel count of a scope from the raw bytes of an AudioBufferList.
/// The list is a u32 count, padding to 8 bytes, then 16-byte buffers that start with their channel count.
pub fn channels_in(list: &[u8]) -> usize {
    let u32_at = |o: usize| list.get(o..o + 4).map(|b| u32::from_ne_bytes([b[0], b[1], b[2], b[3]]));
    let n = u32_at(0).unwrap_or(0) as usize;
    (0..n).filter_map(|i| u32_at(8 + i * 16)).map(|c| c as usize).sum()
}

pub fn icon(transport: u32, name: &str, input: bool, output: bool) -> DeviceIcon {
    let lower = name.to_lowercase();
    match transport {
        t if t == fourcc(b"hdmi") || t == fourcc(b"dprt") => DeviceIcon::Hdmi,
        t if t == fourcc(b"blue") || t == fourcc(b"blea") => {
            if input && output {
                DeviceIcon::Headset
            } else {
                DeviceIcon::Headphones
            }
        }
        _ if lower.contains("headphone") || lower.contains("airpods") => DeviceIcon::Headphones,
        _ if !output => DeviceIcon::Mic,
        _ => DeviceIcon::Speaker,
    }
}

pub fn transport_name(t: u32) -> &'static str {
    match &t.to_be_bytes() {
        b"bltn" => "Built-in",
        b"usb " => "USB",
        b"blue" | b"blea" => "Bluetooth",
        b"hdmi" => "HDMI",
        b"dprt" => "DisplayPort",
        b"airp" => "AirPlay",
        b"thun" => "Thunderbolt",
        b"virt" => "Virtual",
        b"aggr" => "Aggregate",
        _ => "",
    }
}

#[cfg(target_os = "macos")]
pub use live::{Waker, spawn};

#[cfg(target_os = "macos")]
mod live {
    use std::ffi::c_void;
    use std::sync::mpsc::{self, RecvTimeoutError, Sender};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use eframe::egui;

    use super::*;
    use crate::audio::{Cmd, Device, Kind, NORM, State};

    type Id = u32;

    #[repr(C)]
    struct Address {
        selector: u32,
        scope: u32,
        element: u32,
    }

    #[link(name = "CoreAudio", kind = "framework")]
    unsafe extern "C" {
        fn AudioObjectGetPropertyDataSize(id: Id, addr: *const Address, qsize: u32, q: *const c_void, size: *mut u32) -> i32;
        fn AudioObjectGetPropertyData(id: Id, addr: *const Address, qsize: u32, q: *const c_void, size: *mut u32, data: *mut c_void) -> i32;
        fn AudioObjectSetPropertyData(id: Id, addr: *const Address, qsize: u32, q: *const c_void, size: u32, data: *const c_void) -> i32;
        fn AudioObjectHasProperty(id: Id, addr: *const Address) -> u8;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringGetCString(s: *const c_void, buf: *mut u8, len: isize, encoding: u32) -> u8;
        fn CFRelease(cf: *const c_void);
    }

    const SYSTEM: Id = 1;
    const GLOBAL: u32 = fourcc(b"glob");
    const INPUT: u32 = fourcc(b"inpt");
    const OUTPUT: u32 = fourcc(b"outp");
    const UTF8: u32 = 0x0800_0100;
    const TICK: Duration = Duration::from_millis(400);

    fn addr(selector: &[u8; 4], scope: u32, element: u32) -> Address {
        Address { selector: fourcc(selector), scope, element }
    }

    fn has(id: Id, a: &Address) -> bool {
        unsafe { AudioObjectHasProperty(id, a) != 0 }
    }

    fn get<T: Copy + Default>(id: Id, a: &Address) -> Option<T> {
        let mut v = T::default();
        let mut size = std::mem::size_of::<T>() as u32;
        // SAFETY: the buffer is a T and size says how big it is. Core Audio writes at most that.
        let r = unsafe { AudioObjectGetPropertyData(id, a, 0, std::ptr::null(), &mut size, (&mut v as *mut T).cast()) };
        (r == 0).then_some(v)
    }

    fn set<T: Copy>(id: Id, a: &Address, v: T) -> bool {
        // SAFETY: the data is a T of the size given.
        unsafe { AudioObjectSetPropertyData(id, a, 0, std::ptr::null(), std::mem::size_of::<T>() as u32, (&v as *const T).cast()) == 0 }
    }

    fn bytes(id: Id, a: &Address) -> Vec<u8> {
        let mut size = 0u32;
        // SAFETY: the first call asks for the size, the second fills a buffer of that size.
        unsafe {
            if AudioObjectGetPropertyDataSize(id, a, 0, std::ptr::null(), &mut size) != 0 || size == 0 {
                return Vec::new();
            }
            // u64 words keep the buffer list's pointers aligned.
            let mut buf = vec![0u64; (size as usize).div_ceil(8)];
            if AudioObjectGetPropertyData(id, a, 0, std::ptr::null(), &mut size, buf.as_mut_ptr().cast()) != 0 {
                return Vec::new();
            }
            let raw = std::slice::from_raw_parts(buf.as_ptr().cast::<u8>(), size as usize);
            raw.to_vec()
        }
    }

    /// Reads a CFString property and releases it.
    fn string(id: Id, a: &Address) -> String {
        let Some(cf) = get::<usize>(id, a).filter(|p| *p != 0) else { return String::new() };
        let mut buf = [0u8; 512];
        // SAFETY: cf is a CFStringRef that this call owns, so it is released once here.
        let ok = unsafe { CFStringGetCString(cf as *const c_void, buf.as_mut_ptr(), buf.len() as isize, UTF8) } != 0;
        unsafe { CFRelease(cf as *const c_void) };
        if !ok {
            return String::new();
        }
        let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
        String::from_utf8_lossy(&buf[..end]).into_owned()
    }

    fn ids() -> Vec<Id> {
        bytes(SYSTEM, &addr(b"dev#", GLOBAL, 0)).as_chunks::<4>().0.iter().map(|c| u32::from_ne_bytes(*c)).collect()
    }

    /// The main volume when the device has one, otherwise one volume per channel.
    fn volume(id: Id, scope: u32, n: usize) -> Vec<u32> {
        let to = |v: f32| (v.clamp(0.0, 1.0) * NORM as f32).round() as u32;
        if let Some(v) = get::<f32>(id, &addr(b"volm", scope, 0)) {
            return vec![to(v); n.max(1)];
        }
        let per: Vec<u32> = (1..=n as u32).filter_map(|ch| get::<f32>(id, &addr(b"volm", scope, ch))).map(to).collect();
        if per.is_empty() { vec![NORM; n.max(1)] } else { per }
    }

    fn set_volume(id: Id, scope: u32, v: &[u32]) {
        let f = |x: u32| (x as f32 / NORM as f32).clamp(0.0, 1.0);
        let main = addr(b"volm", scope, 0);
        if has(id, &main) {
            set(id, &main, f(v.iter().copied().max().unwrap_or(0)));
            return;
        }
        for (i, x) in v.iter().enumerate() {
            set(id, &addr(b"volm", scope, i as u32 + 1), f(*x));
        }
    }

    fn device(id: Id, scope: u32, n: usize) -> Device {
        let name = string(id, &addr(b"lnam", GLOBAL, 0));
        let transport = get::<u32>(id, &addr(b"tran", GLOBAL, 0)).unwrap_or(0);
        let ins = channels_in(&bytes(id, &addr(b"slay", INPUT, 0))) > 0;
        let outs = channels_in(&bytes(id, &addr(b"slay", OUTPUT, 0))) > 0;
        Device {
            index: id,
            name: string(id, &addr(b"uid ", GLOBAL, 0)),
            detail: [transport_name(transport).to_string(), string(id, &addr(b"lmak", GLOBAL, 0))]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · "),
            volume: volume(id, scope, n),
            channels: channel_names(n),
            muted: get::<u32>(id, &addr(b"mute", scope, 0)).is_some_and(|m| m != 0),
            ports: Vec::new(),
            port: None,
            card: None,
            monitor_source: None,
            is_monitor: false,
            icon: if scope == INPUT && !matches!(icon(transport, &name, ins, outs), DeviceIcon::Headset) {
                DeviceIcon::Mic
            } else {
                icon(transport, &name, ins, outs)
            },
            desc: name,
        }
    }

    fn read(s: &mut State) {
        let mut sinks = Vec::new();
        let mut sources = Vec::new();
        for id in ids() {
            let outs = channels_in(&bytes(id, &addr(b"slay", OUTPUT, 0)));
            let ins = channels_in(&bytes(id, &addr(b"slay", INPUT, 0)));
            if outs > 0 {
                sinks.push(device(id, OUTPUT, outs));
            }
            if ins > 0 {
                sources.push(device(id, INPUT, ins));
            }
        }
        let default = |sel: &[u8; 4]| {
            get::<u32>(SYSTEM, &addr(sel, GLOBAL, 0)).map(|id| string(id, &addr(b"uid ", GLOBAL, 0))).unwrap_or_default()
        };
        s.default_sink = default(b"dOut");
        s.default_source = default(b"dIn ");
        let out_id = get::<u32>(SYSTEM, &addr(b"dOut", GLOBAL, 0)).unwrap_or(0);
        s.rate = get::<f64>(out_id, &addr(b"nsrt", GLOBAL, 0)).map_or(0, |r| r as u32);
        s.sinks = sinks;
        s.sources = sources;
        s.server = "Core Audio".into();
        s.connected = true;
        s.error = None;
    }

    fn scope(k: Kind) -> Option<u32> {
        match k {
            Kind::Sink => Some(OUTPUT),
            Kind::Source => Some(INPUT),
            _ => None,
        }
    }

    fn run(c: Cmd, s: &State) {
        match c {
            Cmd::Volume(t, v) => {
                if let Some(sc) = scope(t.kind) {
                    set_volume(t.index, sc, &v);
                }
            }
            Cmd::Mute(t, m) => {
                if let Some(sc) = scope(t.kind) {
                    set(t.index, &addr(b"mute", sc, 0), u32::from(m));
                }
            }
            Cmd::Default(kind, uid) => {
                let list = if kind == Kind::Sink { &s.sinks } else { &s.sources };
                let sel = if kind == Kind::Sink { b"dOut" } else { b"dIn " };
                if let Some(d) = list.iter().find(|d| d.name == uid) {
                    set(SYSTEM, &addr(sel, GLOBAL, 0), d.index);
                }
            }
            Cmd::Port(..) | Cmd::Profile(..) | Cmd::Move(..) => {}
        }
    }

    /// The UI side sends commands. The thread wakes on each one, so no waker is needed.
    pub struct Waker;

    impl Waker {
        pub fn wake(&self) {}
    }

    pub fn spawn(state: Arc<Mutex<State>>, ui: egui::Context) -> (Sender<Cmd>, Option<Waker>) {
        let (tx, rx) = mpsc::channel::<Cmd>();
        std::thread::Builder::new()
            .name("coreaudio".into())
            .spawn(move || {
                loop {
                    let mut next = state.lock().map(|s| s.clone()).unwrap_or_default();
                    read(&mut next);
                    if let Ok(mut s) = state.lock() {
                        let changed = s.sinks != next.sinks
                            || s.sources != next.sources
                            || s.default_sink != next.default_sink
                            || s.default_source != next.default_source
                            || !s.connected;
                        *s = next;
                        if changed {
                            ui.request_repaint();
                        }
                    }
                    match rx.recv_timeout(TICK) {
                        Ok(first) => {
                            let snap = state.lock().map(|s| s.clone()).unwrap_or_default();
                            // A slider drag sends many volumes. Only the last one per control matters.
                            let mut cmds: Vec<Cmd> = Vec::new();
                            for c in std::iter::once(first).chain(rx.try_iter()) {
                                if let Cmd::Volume(t, _) = &c {
                                    cmds.retain(|old| !matches!(old, Cmd::Volume(o, _) if o == t));
                                }
                                cmds.push(c);
                            }
                            for c in cmds {
                                run(c, &snap);
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            })
            .expect("spawn coreaudio thread");
        (tx, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_buffer_lists() {
        let mut list = vec![0u8; 8 + 2 * 16];
        list[0..4].copy_from_slice(&2u32.to_ne_bytes());
        list[8..12].copy_from_slice(&2u32.to_ne_bytes());
        list[24..28].copy_from_slice(&6u32.to_ne_bytes());
        assert_eq!(channels_in(&list), 8);
        assert_eq!(channels_in(&[]), 0);
    }

    #[test]
    fn names_channels_and_icons() {
        assert_eq!(channel_names(2), ["L", "R"]);
        assert_eq!(channel_names(3), ["1", "2", "3"]);
        assert_eq!(icon(fourcc(b"blue"), "AirPods", true, true), DeviceIcon::Headset);
        assert_eq!(icon(fourcc(b"bltn"), "MacBook Pro Microphone", true, false), DeviceIcon::Mic);
        assert_eq!(transport_name(fourcc(b"usb ")), "USB");
    }
}
