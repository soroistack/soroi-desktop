use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use eframe::egui;

use crate::demo;
use crate::hypr::ctl::{self, Provider};
use crate::hypr::model::Monitor;
use crate::hypr::ports::{self, Port};
use crate::hypr::sidecar::{self, Remembered};
use crate::theme::{self, Palette};

/// Plugging a screen in also sends an event, so this only catches changes made elsewhere.
const TICK: Duration = Duration::from_secs(2);
const THEME_EVERY: u32 = 5;

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub monitors: Vec<Monitor>,
    pub ports: Vec<Port>,
    pub remembered: Vec<Remembered>,
    pub provider: Provider,
    pub saved_file: Option<&'static str>,
    pub error: Option<String>,
    /// Some when this tick checked the GTK theme.
    pub system_theme: Option<Option<Palette>>,
}

pub enum Cmd {
    Refresh,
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
            system_theme: None,
        };
    }
    let (monitors, error) = match ctl::monitors() {
        Ok(m) => (m, None),
        Err(e) => (Vec::new(), Some(e)),
    };
    let dir = sidecar::hypr_dir();
    Snapshot {
        remembered: sidecar::remembered(&dir, &monitors),
        saved_file: sidecar::active_file(&dir),
        monitors,
        ports: ports::scan(),
        provider: ctl::provider(),
        error,
        system_theme: None,
    }
}

pub fn spawn(ctx: egui::Context, demo: Option<demo::Shared>) -> (Receiver<Snapshot>, Sender<Cmd>) {
    let (tx, rx) = mpsc::channel();
    let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();
    if demo.is_none() {
        let events = cmd_tx.clone();
        ctl::listen(move || {
            let _ = events.send(Cmd::Refresh);
        });
    }
    std::thread::spawn(move || {
        let mut last: Option<Snapshot> = None;
        let mut tick = 0u32;
        loop {
            let mut snap = read(demo.as_ref());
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
                    while cmd_rx.try_recv().is_ok() {}
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    (rx, cmd_tx)
}
