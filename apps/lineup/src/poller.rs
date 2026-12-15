use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use eframe::egui;
use soroi_desktop_brightness as brightness;

use crate::demo;
use crate::hypr::ctl::{self, Provider};
use crate::hypr::model::Monitor;
use crate::hypr::ports::{self, Port};
use crate::hypr::sidecar::{self, Remembered};
use crate::screens::{self, Backend};
use crate::theme::{self, Palette};

/// Plugging a screen in also sends an event, so this only catches changes made elsewhere.
const TICK: Duration = Duration::from_secs(2);
const THEME_EVERY: u32 = 5;
/// DDC/CI reads are slow and busy the screen's bus, so brightness is read once a minute,
/// and at once when a screen comes or goes.
const BRIGHTNESS_EVERY: Duration = Duration::from_secs(60);
const RECHECK_AFTER: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub monitors: Vec<Monitor>,
    pub ports: Vec<Port>,
    pub remembered: Vec<Remembered>,
    pub provider: Provider,
    pub saved_file: Option<&'static str>,
    pub error: Option<String>,
    pub brightness: Vec<(String, brightness::State)>,
    /// Some when this tick checked the GTK theme.
    pub system_theme: Option<Option<Palette>>,
}

pub enum Cmd {
    Refresh,
    /// Reads brightness again, after Lineup changed it.
    Light,
}

fn read(demo: Option<&demo::Shared>) -> Snapshot {
    if let Some(d) = demo {
        let d = d.lock().unwrap_or_else(|e| e.into_inner());
        return Snapshot {
            monitors: d.monitors.clone(),
            ports: demo::ports(&d),
            remembered: d.remembered.clone(),
            provider: Provider::Lua,
            saved_file: Some(sidecar::FILE),
            error: None,
            brightness: d.monitors.iter().filter(|m| !m.disabled).map(|m| (m.name.clone(), demo::brightness(&d, m))).collect(),
            system_theme: None,
        };
    }
    let backend = screens::current();
    let (monitors, error) = match backend.monitors() {
        Ok(m) => (m, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    let hypr = backend == Backend::Hyprland;
    let dir = sidecar::hypr_dir();
    Snapshot {
        remembered: if hypr { sidecar::remembered(&dir, &monitors) } else { Vec::new() },
        saved_file: if hypr { sidecar::active_file(&dir) } else { None },
        monitors,
        ports: ports::scan(),
        provider: if hypr { ctl::provider() } else { Provider::Unknown },
        error,
        brightness: Vec::new(),
        system_theme: None,
    }
}

fn read_brightness(monitors: &[Monitor]) -> Vec<(String, brightness::State)> {
    if cfg!(target_os = "macos") {
        return Vec::new();
    }
    monitors.iter().filter(|m| !m.disabled).map(|m| (m.name.clone(), brightness::read(&m.name, m.internal()))).collect()
}

pub fn spawn(ctx: egui::Context, demo: Option<demo::Shared>) -> (Receiver<Snapshot>, Sender<Cmd>) {
    let (tx, rx) = mpsc::channel();
    let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();
    if demo.is_none() && screens::current() == Backend::Hyprland {
        let events = cmd_tx.clone();
        ctl::listen(move || {
            let _ = events.send(Cmd::Refresh);
        });
    }
    std::thread::spawn(move || {
        let mut last: Option<Snapshot> = None;
        let mut tick = 0u32;
        let mut light: (Vec<String>, Vec<(String, brightness::State)>) = (Vec::new(), Vec::new());
        let mut light_at = Instant::now();
        let mut force_light = false;
        // A desktop can put its own value back after Lineup set one. A second read shows that.
        let mut recheck: Option<Instant> = None;
        loop {
            if recheck.is_some_and(|at| at.elapsed() >= RECHECK_AFTER) {
                recheck = None;
                force_light = true;
            }
            let mut snap = read(demo.as_ref());
            if demo.is_none() {
                let names: Vec<String> = snap.monitors.iter().filter(|m| !m.disabled).map(|m| m.name.clone()).collect();
                if names != light.0 || force_light || light_at.elapsed() >= BRIGHTNESS_EVERY {
                    force_light = false;
                    light = (names, read_brightness(&snap.monitors));
                    light_at = Instant::now();
                }
                snap.brightness = light.1.clone();
            }
            if tick.is_multiple_of(THEME_EVERY) {
                snap.system_theme = Some(theme::detect_system());
            }
            tick += 1;
            if last.as_ref() != Some(&snap) {
                if tx.send(snap.clone()).is_err() {
                    return;
                }
                ctx.request_repaint();
                last = Some(snap);
            }
            match cmd_rx.recv_timeout(TICK) {
                Ok(Cmd::Refresh) => {
                    // Events come in bursts when a dock connects. One read covers them.
                    std::thread::sleep(Duration::from_millis(150));
                    while let Ok(c) = cmd_rx.try_recv() {
                        if matches!(c, Cmd::Light) {
                            force_light = true;
                            recheck = Some(Instant::now());
                        }
                    }
                }
                Ok(Cmd::Light) => {
                    force_light = true;
                    recheck = Some(Instant::now());
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    (rx, cmd_tx)
}
