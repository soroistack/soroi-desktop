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
            let mut scanner = Scanner::new();
            let mut cpu = CpuReader::default();
            let machine = system::machine();
            let mut n: u32 = 0;
            loop {
                let raws = scanner.scan();
                let c = cpu.read();
                let snap = Snapshot {
                    devices: build::devices(&raws, &c),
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
                    }
                    Ok(Cmd::Refresh) | Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            }
        })
        .expect("spawn poller thread");
    (rx, cmd_tx)
}
