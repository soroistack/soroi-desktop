use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use eframe::egui;

use crate::model::Snapshot;
use crate::{archive, client, rules, theme};

/// The daemon signals each change, so this tick only catches a missed signal and the theme.
pub const TICK: Duration = Duration::from_secs(10);
/// A new notification sends several signals at once. The read waits for the burst to end.
const SETTLE: Duration = Duration::from_millis(120);

pub enum Cmd {
    Refresh,
    Changed,
}

pub fn collect() -> Snapshot {
    let mut notes = archive::load();
    notes.reverse();
    // Files from older versions can be out of order.
    notes.sort_by_key(|n| std::cmp::Reverse(n.at));
    Snapshot { notes, rules: rules::load(), daemon: client::status(), system_theme: None }
}

fn wait(rx: &Receiver<Cmd>, tick: Duration) -> bool {
    match rx.recv_timeout(tick) {
        Ok(Cmd::Changed) => {
            thread::sleep(SETTLE);
            while rx.try_recv().is_ok() {}
            true
        }
        Ok(Cmd::Refresh) | Err(RecvTimeoutError::Timeout) => true,
        Err(RecvTimeoutError::Disconnected) => false,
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
                loop {
                    let mut s = d.sample();
                    s.system_theme = Some(theme::detect_system());
                    if tx.send(s).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                    if !wait(&cmd_rx, tick) {
                        return;
                    }
                }
            }
            client::watch(self_tx);
            loop {
                let mut s = collect();
                s.system_theme = Some(theme::detect_system());
                if tx.send(s).is_err() {
                    return;
                }
                ctx.request_repaint();
                if !wait(&cmd_rx, tick) {
                    return;
                }
            }
        })
        .expect("spawn poller thread");
    (rx, cmd_tx)
}
