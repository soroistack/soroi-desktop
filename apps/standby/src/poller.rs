#![cfg_attr(target_os = "macos", allow(dead_code, unused_imports))]

use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use eframe::egui;

use crate::demo;
use crate::model::Config;
use crate::sys::battery::{self, Battery};
use crate::sys::{awake, cpu, hypridle, logind, memory, tlp};
use crate::theme::{self, Palette};

/// Battery numbers change slowly. Settings change only through Standby or by hand.
const TICK: Duration = Duration::from_secs(2);
const SLOW_EVERY: u32 = 5;

#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub battery: Option<Battery>,
    pub on_ac: Option<bool>,
    pub tlp: tlp::State,
    pub logind: logind::State,
    pub idle_file: bool,
    pub idle_running: bool,
    pub awake: bool,
    pub platform_profile: Option<String>,
    pub cpu: Option<cpu::State>,
    pub memory: Option<memory::State>,
    /// The settings in force now.
    pub config: Config,
    /// Some when this tick checked the GTK theme.
    pub system_theme: Option<Option<Palette>>,
}

pub enum Cmd {
    Refresh,
}

#[cfg(not(target_os = "macos"))]
fn hypridle_running() -> bool {
    Command::new("pgrep").args(["-x", "hypridle"]).stdout(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// macOS: `pmset` and `ioreg` are quick, so every read is a full one.
#[cfg(target_os = "macos")]
fn read(_slow: Option<&Snapshot>) -> Snapshot {
    crate::sys::mac::read()
}

/// Reads everything. `slow` is the last full read; the D-Bus and process checks come from it between full reads.
#[cfg(not(target_os = "macos"))]
fn read(slow: Option<&Snapshot>) -> Snapshot {
    let (battery, on_ac) = battery::scan();
    let tlp = tlp::read(battery.as_ref().map(|b| b.name.as_str()));
    let cpu = cpu::read();
    let file = hypridle::read();
    let (logind, idle_running, awake) = match slow {
        Some(s) => (s.logind.clone(), s.idle_running, s.awake),
        None => (logind::read(), hypridle_running(), awake::is_on()),
    };
    let config = Config {
        profile_ac: tlp.profile_ac,
        profile_bat: tlp.profile_bat,
        limit: battery.as_ref().and_then(Battery::live_limit),
        cpu_watts: cpu.and_then(|c| c.chosen),
        zram_tuned: memory::is_tuned(),
        idle: file.idle,
        lid: logind.lid.clone().unwrap_or_default(),
    };
    Snapshot {
        platform_profile: std::fs::read_to_string("/sys/firmware/acpi/platform_profile").ok().map(|s| s.trim().to_string()),
        cpu,
        memory: memory::read(),
        battery,
        on_ac,
        tlp,
        logind,
        idle_file: file.exists,
        idle_running,
        awake,
        config,
        system_theme: None,
    }
}

pub fn spawn(ctx: egui::Context, demo: Option<demo::Shared>) -> (Receiver<Snapshot>, Sender<Cmd>) {
    let (tx, rx) = mpsc::channel();
    let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();
    std::thread::spawn(move || {
        let mut last: Option<Snapshot> = None;
        let mut tick = 0u32;
        let mut full = true;
        loop {
            let mut snap = match &demo {
                Some(d) => d.lock().unwrap_or_else(|e| e.into_inner()).clone(),
                None => read(if full { None } else { last.as_ref() }),
            };
            if tick.is_multiple_of(SLOW_EVERY) {
                snap.system_theme = Some(theme::detect_system());
            }
            tick += 1;
            if last.as_ref() != Some(&snap) {
                if tx.send(snap.clone()).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            last = Some(snap);
            full = tick.is_multiple_of(SLOW_EVERY);
            match cmd_rx.recv_timeout(TICK) {
                Ok(Cmd::Refresh) => {
                    while cmd_rx.try_recv().is_ok() {}
                    full = true;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    (rx, cmd_tx)
}
