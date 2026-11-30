use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use eframe::egui;

use crate::model::{Health, Kind, Probe, Server, Snapshot};
use crate::scan::Scanner;
use crate::{demo, probe, theme};

const TICK: Duration = Duration::from_secs(2);
/// While the window has the focus, pages are asked again after this time.
const FRESH: Duration = Duration::from_secs(60);
/// A server that starts up does not answer yet, so it is asked again sooner.
const RETRY: Duration = Duration::from_secs(8);

pub enum Cmd {
    Refresh,
    Probed(Id, Probe),
}

/// The server's key and the port.
type Id = (String, u16);

struct Probes {
    known: HashMap<Id, Probe>,
    running: HashSet<Id>,
    /// Ask every port again, but keep the old answers until the new ones come.
    stale: HashSet<Id>,
}

impl Probes {
    /// Copies the answers into the servers and starts the probes that are due.
    fn apply(&mut self, servers: &mut [Server], tx: &Sender<Cmd>, focused: bool) {
        let mut alive = HashSet::new();
        for s in servers.iter_mut().filter(|s| s.kind != Kind::Other) {
            for p in &mut s.ports {
                let id = (s.key.clone(), p.port);
                alive.insert(id.clone());
                p.probe = self.known.get(&id).cloned();
                let due = match &p.probe {
                    None => true,
                    Some(_) if self.stale.contains(&id) => true,
                    Some(x) if x.health == Health::Silent || x.incomplete => x.at.elapsed() > RETRY,
                    Some(x) => focused && x.at.elapsed() > FRESH,
                };
                if due && self.running.insert(id.clone()) {
                    self.stale.remove(&id);
                    start(id, p.host.clone(), tx.clone());
                }
            }
            s.sort_ports();
        }
        self.known.retain(|id, _| alive.contains(id));
        self.stale.retain(|id| alive.contains(id));
    }
}

fn start(id: Id, host: String, tx: Sender<Cmd>) {
    thread::spawn(move || {
        let r = probe::probe(&host, id.1);
        let _ = tx.send(Cmd::Probed(id, r));
    });
}

pub fn spawn(ctx: egui::Context, demo: bool, focused: Arc<AtomicBool>) -> (Receiver<Snapshot>, Sender<Cmd>) {
    let (tx, rx) = mpsc::channel();
    let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();
    let own = cmd_tx.clone();
    thread::Builder::new()
        .name("poller".into())
        .spawn(move || {
            let mut scanner = Scanner::new();
            let mut probes = Probes { known: HashMap::new(), running: HashSet::new(), stale: HashSet::new() };
            loop {
                let mut servers = if demo { demo::servers() } else { scanner.scan() };
                if !demo {
                    probes.apply(&mut servers, &own, focused.load(Ordering::Relaxed));
                }
                let s = Snapshot { servers, system_theme: Some(theme::detect_system()) };
                if tx.send(s).is_err() {
                    return;
                }
                ctx.request_repaint();
                let mut next = cmd_rx.recv_timeout(if demo { Duration::from_millis(80) } else { TICK });
                if matches!(next, Err(RecvTimeoutError::Disconnected)) {
                    return;
                }
                while let Ok(c) = next {
                    match c {
                        Cmd::Refresh => {
                            scanner.forget();
                            probes.stale = probes.known.keys().cloned().collect();
                        }
                        Cmd::Probed(id, mut p) => {
                            probes.running.remove(&id);
                            // A slow page keeps the title and icon it had.
                            if let Some(old) = probes.known.get(&id).filter(|_| p.incomplete) {
                                (p.title, p.icon) = (old.title.clone(), old.icon.clone());
                            }
                            probes.known.insert(id, p);
                        }
                    }
                    next = cmd_rx.try_recv().map_err(|_| RecvTimeoutError::Timeout);
                }
            }
        })
        .expect("spawn poller thread");
    (rx, cmd_tx)
}

/// One scan with every page asked, for `--list` and `--json`.
pub fn once() -> Vec<Server> {
    let mut servers = Scanner::new().scan();
    thread::scope(|sc| {
        for s in servers.iter_mut().filter(|s| s.kind != Kind::Other) {
            for p in &mut s.ports {
                sc.spawn(|| p.probe = Some(probe::probe(&p.host, p.port)));
            }
        }
    });
    servers.iter_mut().for_each(Server::sort_ports);
    servers
}
