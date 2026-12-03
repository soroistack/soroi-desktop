#![cfg_attr(target_os = "macos", allow(dead_code, unused_imports))]
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use eframe::egui;

use crate::hw::system::{self, CpuReader};
use crate::hw::{Snapshot, build, scan::Scanner};
use crate::theme;

/// Live values (clock, load, battery charge) update on this tick. A uevent rescans at once.
pub const TICK: Duration = Duration::from_secs(2);
/// Theme checks spawn `gsettings`, so they run less often.
const THEME_EVERY: u32 = 3;
/// A plug makes a burst of uevents. The scan waits for the burst to end.
const SETTLE: Duration = Duration::from_millis(350);

pub enum Cmd {
    /// Scan now, for example after an action.
    Refresh,
    Uevent,
}

/// Linux reads sysfs on every tick.
#[cfg(not(target_os = "macos"))]
struct Source {
    scanner: Scanner,
    cpu: CpuReader,
}

#[cfg(not(target_os = "macos"))]
impl Source {
    fn new() -> Source {
        Source { scanner: Scanner::new(), cpu: CpuReader::default() }
    }

    fn machine(&self) -> crate::hw::Machine {
        system::machine()
    }

    fn devices(&mut self, _force: bool) -> Vec<crate::hw::Device> {
        let raws = self.scanner.scan();
        build::devices(&raws, &self.cpu.read())
    }
}

/// macOS: system_profiler takes seconds, so its list is reused between full scans. The processor updates on every tick.
#[cfg(target_os = "macos")]
struct Source {
    cached: Vec<crate::hw::Device>,
    ticks: u32,
}

#[cfg(target_os = "macos")]
impl Source {
    const SCAN_EVERY: u32 = 15;

    fn new() -> Source {
        Source { cached: Vec::new(), ticks: 0 }
    }

    fn machine(&self) -> crate::hw::Machine {
        crate::hw::mac::live::machine()
    }

    fn devices(&mut self, force: bool) -> Vec<crate::hw::Device> {
        if force || self.ticks.is_multiple_of(Self::SCAN_EVERY) {
            self.cached = crate::hw::mac::live::scan();
            self.ticks = 0;
        }
        self.ticks += 1;
        let mut all = vec![build::processor(&crate::hw::mac::live::cpu())];
        all.extend(self.cached.iter().cloned());
        build::finish(all)
    }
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
            crate::uevent::listen(self_tx);
            let mut source = Source::new();
            let machine = source.machine();
            let mut n: u32 = 0;
            let mut force = true;
            loop {
                let snap = Snapshot {
                    devices: source.devices(force),
                    machine: machine.clone(),
                    system_theme: n.is_multiple_of(THEME_EVERY).then(theme::detect_system),
                };
                n = n.wrapping_add(1);
                if tx.send(snap).is_err() {
                    return;
                }
                ctx.request_repaint();
                match cmd_rx.recv_timeout(tick) {
                    Ok(Cmd::Uevent) => {
                        thread::sleep(SETTLE);
                        while cmd_rx.try_recv().is_ok() {}
                        force = true;
                    }
                    Ok(Cmd::Refresh) => force = true,
                    Err(RecvTimeoutError::Timeout) => force = false,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        })
        .expect("spawn poller thread");
    (rx, cmd_tx)
}
