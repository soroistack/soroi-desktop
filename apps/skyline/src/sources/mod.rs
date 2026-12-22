//! Background readers. Each runs on its own thread and sends `Update`s to the bar's event loop.

pub mod agenda;
pub mod audio;
pub mod hypr;
pub mod mac;
pub mod net;
#[cfg(not(target_os = "macos"))]
pub mod notify;
#[cfg(not(target_os = "macos"))]
pub mod online;
pub mod system;
pub mod updates;

use std::process::{Command, Stdio};
use std::sync::mpsc;

use crate::model::Update;
use crate::settings::{Module, Settings};

#[cfg(not(target_os = "macos"))]
pub type Tx = smithay_client_toolkit::reexports::calloop::channel::Sender<Update>;
/// The macOS bar reads updates on each frame, so a plain channel is enough.
#[cfg(target_os = "macos")]
pub type Tx = mpsc::Sender<Update>;

/// Senders that make a slow source check again at once.
pub struct Refresh {
    pub updates: mpsc::Sender<()>,
    pub agenda: mpsc::Sender<()>,
}

/// macOS has no Hyprland, no tray bus and no sysfs. The macOS readers stand in for the rest.
#[cfg(target_os = "macos")]
pub fn start(settings: &Settings, tx: &Tx) -> Refresh {
    let (up_tx, up_rx) = mpsc::channel();
    let (ag_tx, ag_rx) = mpsc::channel();
    let spawn = |name: &str, f: Box<dyn FnOnce() + Send>| {
        let _ = std::thread::Builder::new().name(format!("skyline-{name}")).spawn(f);
    };
    let t = tx.clone();
    if settings.shows(Module::Network) {
        spawn("net", Box::new(move || mac::net(t)));
    }
    let t = tx.clone();
    if settings.shows(Module::Volume) {
        spawn("audio", Box::new(move || mac::volume(t)));
    }
    let t = tx.clone();
    if settings.shows(Module::Notifications) {
        spawn("notify", Box::new(move || mac::notify(t)));
    }
    let t = tx.clone();
    if settings.shows(Module::Updates) {
        spawn("updates", Box::new(move || mac::updates(t, up_rx)));
    }
    let t = tx.clone();
    if settings.shows(Module::Calendar) {
        spawn("agenda", Box::new(move || agenda::run(t, ag_rx)));
    }
    Refresh { updates: up_tx, agenda: ag_tx }
}

#[cfg(not(target_os = "macos"))]
pub fn start(settings: &Settings, tx: &Tx) -> Refresh {
    let spawn = |name: &str, f: Box<dyn FnOnce() + Send>| {
        let _ = std::thread::Builder::new().name(format!("skyline-{name}")).spawn(f);
    };
    let (up_tx, up_rx) = mpsc::channel();
    let (ag_tx, ag_rx) = mpsc::channel();
    if settings.shows(Module::Workspaces) || settings.shows(Module::Window) {
        let tx = tx.clone();
        spawn("hypr", Box::new(move || hypr::run(tx)));
    }
    if settings.shows(Module::Network) {
        let tx = tx.clone();
        spawn("net", Box::new(move || net::run(tx)));
        spawn("online", Box::new(online::run));
    }
    if settings.shows(Module::Volume) {
        let tx = tx.clone();
        spawn("audio", Box::new(move || audio::run(tx)));
    }
    if settings.shows(Module::Notifications) {
        let tx = tx.clone();
        spawn("notify", Box::new(move || notify::run(tx)));
    }
    if settings.shows(Module::Updates) {
        let tx = tx.clone();
        spawn("updates", Box::new(move || updates::run(tx, up_rx)));
    }
    if settings.shows(Module::Calendar) {
        let tx = tx.clone();
        spawn("agenda", Box::new(move || agenda::run(tx, ag_rx)));
    }
    if settings.shows(Module::Tray) {
        let tx = tx.clone();
        spawn("tray", Box::new(move || crate::tray::run(tx)));
    }
    Refresh { updates: up_tx, agenda: ag_tx }
}

/// Runs a program without waiting. A helper thread reaps it, so no zombie stays.
pub fn spawn_quiet(cmd: &str, args: &[&str]) {
    let child = Command::new(cmd).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    if let Ok(mut c) = child {
        std::thread::spawn(move || {
            let _ = c.wait();
        });
    }
}

/// Runs a user command with `sh -c`. `done` runs after it exits, for example to check updates again.
pub fn run_shell(cmd: &str, done: Option<Box<dyn FnOnce() + Send>>) {
    let child =
        Command::new("sh").args(["-c", cmd]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    match child {
        Ok(mut c) => {
            std::thread::spawn(move || {
                let _ = c.wait();
                if let Some(f) = done {
                    f();
                }
            });
        }
        Err(e) => eprintln!("skyline: cannot run {cmd}: {e}"),
    }
}
