use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::model::{Ap, Device, General, Profile, ProfileSettings, Snapshot};
use crate::nm;
use crate::theme;

pub const TICK: Duration = Duration::from_secs(1);
/// NetworkManager state reloads every this many ticks. Traffic updates on every tick.
const NM_EVERY: u32 = 2;
/// Theme checks spawn `gsettings`, so they run less often.
const THEME_EVERY: u32 = 3;
/// NetworkManager scans on its own too. This keeps the list fresh while the window is open.
const RESCAN_EVERY: Duration = Duration::from_secs(60);

pub enum Cmd {
    /// Reload everything now, for example after an action.
    Refresh,
    Rescan,
}

pub fn spawn(ctx: egui::Context, tick: Duration, demo: bool) -> (Receiver<Snapshot>, Sender<Cmd>) {
    let (tx, rx) = mpsc::channel();
    let (cmd_tx, cmd_rx) = mpsc::channel();
    let self_tx = cmd_tx.clone();
    thread::Builder::new()
        .name("poller".into())
        .spawn(move || {
            if demo {
                let mut d = crate::demo::Demo::new();
                while tx.send(d.sample()).is_ok() {
                    ctx.request_repaint();
                    if matches!(cmd_rx.recv_timeout(tick), Err(RecvTimeoutError::Disconnected)) {
                        return;
                    }
                }
                return;
            }
            let mut p = Poller::new(self_tx);
            p.rescan();
            loop {
                let started = Instant::now();
                if tx.send(p.sample()).is_err() {
                    return;
                }
                ctx.request_repaint();
                match cmd_rx.recv_timeout(tick.saturating_sub(started.elapsed())) {
                    Ok(Cmd::Refresh) => p.force = true,
                    Ok(Cmd::Rescan) => p.rescan(),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        })
        .expect("spawn poller thread");
    (rx, cmd_tx)
}

struct Poller {
    tick: u32,
    force: bool,
    general: General,
    devices: Vec<Device>,
    profiles: Vec<Profile>,
    settings: HashMap<String, ProfileSettings>,
    aps: Vec<Ap>,
    error: Option<String>,
    traffic: Traffic,
    scan: Option<JoinHandle<()>>,
    last_scan: Instant,
    self_tx: Sender<Cmd>,
    hostname: String,
}

impl Poller {
    fn new(self_tx: Sender<Cmd>) -> Poller {
        Poller {
            tick: 0,
            force: true,
            general: General::default(),
            devices: Vec::new(),
            profiles: Vec::new(),
            settings: HashMap::new(),
            aps: Vec::new(),
            error: None,
            traffic: Traffic::default(),
            scan: None,
            last_scan: Instant::now(),
            self_tx,
            hostname: hostname(),
        }
    }

    /// Scans run in their own thread: a scan takes a few seconds and the traffic must keep updating.
    fn rescan(&mut self) {
        if self.scan.as_ref().is_some_and(|h| !h.is_finished()) || !self.general.wifi {
            return;
        }
        self.last_scan = Instant::now();
        let tx = self.self_tx.clone();
        self.scan = Some(thread::spawn(move || {
            if cfg!(target_os = "macos") {
                crate::mac::scan();
            } else {
                // NetworkManager refuses a scan right after another one. The list is fresh then anyway.
                let _ = nm::run(&["device", "wifi", "rescan"]);
            }
            let _ = tx.send(Cmd::Refresh);
        }));
    }

    /// macOS: one pass over the network tools. Saved settings reload only when the profile list changes.
    #[cfg(target_os = "macos")]
    fn load_nm(&mut self) {
        let state = match crate::mac::load() {
            Ok(s) => s,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        self.error = None;
        let changed = state.profiles.len() != self.profiles.len()
            || state.profiles.iter().zip(&self.profiles).any(|(a, b)| a.uuid != b.uuid || a.name != b.name);
        self.general = state.general;
        self.devices = state.devices;
        self.profiles = state.profiles;
        self.aps = state.aps;
        if changed || self.force {
            self.settings = crate::mac::settings(&self.profiles);
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn load_nm(&mut self) {
        let general = match nm::run(&["-t", "-e", "yes", "-f", nm::GENERAL_FIELDS, "general"]) {
            Ok(text) => nm::parse_general(&text),
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        self.error = None;
        self.general = general;
        if let Ok(text) = nm::run(&["-t", "-f", nm::DEVICE_FIELDS, "device", "show"]) {
            self.devices = nm::parse_devices(&text);
        }
        if let Ok(text) = nm::run(&["-t", "-e", "yes", "-f", nm::PROFILE_FIELDS, "connection", "show"]) {
            let profiles = nm::parse_profiles(&text);
            let changed = profiles.len() != self.profiles.len()
                || profiles.iter().zip(&self.profiles).any(|(a, b)| a.uuid != b.uuid || a.name != b.name);
            self.profiles = profiles;
            if changed || self.force {
                self.load_settings();
            }
        }
        if self.general.wifi {
            if let Ok(text) = nm::run(&["-t", "-e", "yes", "-f", nm::AP_FIELDS, "device", "wifi", "list", "--rescan", "no"]) {
                self.aps = nm::parse_aps(&text);
            }
        } else {
            self.aps.clear();
        }
    }

    /// One `nmcli` call reads the settings of every profile.
    #[cfg(not(target_os = "macos"))]
    fn load_settings(&mut self) {
        if self.profiles.is_empty() {
            self.settings.clear();
            return;
        }
        let mut args = vec!["-t", "-f", nm::SETTINGS_FIELDS, "connection", "show"];
        for p in &self.profiles {
            args.push("uuid");
            args.push(&p.uuid);
        }
        if let Ok(text) = nm::run(&args) {
            self.settings = nm::parse_settings(&text);
        }
    }

    fn sample(&mut self) -> Snapshot {
        if self.force || self.tick.is_multiple_of(NM_EVERY) {
            self.load_nm();
            self.force = false;
        }
        if self.last_scan.elapsed() > RESCAN_EVERY {
            self.rescan();
        }
        let (rx_rate, tx_rate) = self.traffic.update();
        let system_theme = self.tick.is_multiple_of(THEME_EVERY).then(theme::detect_system);
        self.tick = self.tick.wrapping_add(1);
        Snapshot {
            general: self.general.clone(),
            devices: self.devices.clone(),
            profiles: self.profiles.clone(),
            settings: self.settings.clone(),
            aps: self.aps.clone(),
            scanning: self.scan.as_ref().is_some_and(|h| !h.is_finished()),
            rx_rate,
            tx_rate,
            rx_total: self.traffic.rx,
            tx_total: self.traffic.tx,
            hostname: self.hostname.clone(),
            error: self.error.clone(),
            system_theme,
        }
    }
}

/// Byte counters of the physical devices. Loopback, VPN tunnels and container bridges would count the same bytes twice.
#[derive(Default)]
struct Traffic {
    rx: u64,
    tx: u64,
    at: Option<Instant>,
}

impl Traffic {
    fn update(&mut self) -> (f64, f64) {
        let (rx, tx) = read_counters();
        let now = Instant::now();
        let rates = match self.at {
            Some(at) => {
                let dt = now.duration_since(at).as_secs_f64().max(0.001);
                // A device that goes away lowers the sum. That is not negative traffic.
                (rx.saturating_sub(self.rx) as f64 / dt, tx.saturating_sub(self.tx) as f64 / dt)
            }
            None => (0.0, 0.0),
        };
        self.rx = rx;
        self.tx = tx;
        self.at = Some(now);
        rates
    }
}

#[cfg(target_os = "macos")]
fn read_counters() -> (u64, u64) {
    crate::mac::counters()
}

#[cfg(target_os = "macos")]
fn hostname() -> String {
    crate::mac::hostname()
}

#[cfg(not(target_os = "macos"))]
fn read_counters() -> (u64, u64) {
    let Ok(dir) = std::fs::read_dir("/sys/class/net") else { return (0, 0) };
    let mut sum = (0, 0);
    for e in dir.flatten() {
        let path = e.path();
        if !path.join("device").exists() {
            continue;
        }
        let read = |f: &str| {
            std::fs::read_to_string(path.join("statistics").join(f)).ok().and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(0)
        };
        sum.0 += read("rx_bytes");
        sum.1 += read("tx_bytes");
    }
    sum
}

#[cfg(not(target_os = "macos"))]
fn hostname() -> String {
    std::fs::read_to_string("/proc/sys/kernel/hostname")
        .or_else(|_| std::fs::read_to_string("/etc/hostname"))
        .map(|s| s.trim().to_string())
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "localhost".into())
}
