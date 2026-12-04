//! Reads the hosts in the background: the SSH config at once, discovery and port checks as they finish.
//! A changed config file reloads within two seconds.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use eframe::egui;

use crate::config::Config;
use crate::model::{Host, Probe, Reach, Snapshot};
use crate::{demo, probe, sources};

/// A refresh does not ask a host again sooner than this.
const FRESH: Duration = Duration::from_secs(15);

pub enum Cmd {
    Refresh,
}

#[derive(Clone, Copy)]
pub struct Opts {
    pub demo: bool,
    pub check: bool,
    pub tailscale: bool,
    pub lan: bool,
}

enum Event {
    Cmd(Cmd),
    Probed(String, Probe),
    Found(Vec<Host>),
}

pub fn spawn(ctx: egui::Context, opts: Opts) -> (Receiver<Snapshot>, Sender<Cmd>) {
    let (snap_tx, snap_rx) = mpsc::channel();
    let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();
    let (ev_tx, ev_rx) = mpsc::channel::<Event>();
    let fwd = ev_tx.clone();
    thread::spawn(move || {
        while let Ok(c) = cmd_rx.recv() {
            if fwd.send(Event::Cmd(c)).is_err() {
                break;
            }
        }
    });
    thread::spawn(move || {
        if opts.demo {
            let _ = snap_tx.send(demo::snapshot());
            ctx.request_repaint();
            while ev_rx.recv().is_ok() {
                let _ = snap_tx.send(demo::snapshot());
                ctx.request_repaint();
            }
            return;
        }
        Poller::new(opts, ctx, snap_tx, ev_tx).run(ev_rx);
    });
    (snap_rx, cmd_tx)
}

struct Poller {
    opts: Opts,
    ctx: egui::Context,
    out: Sender<Snapshot>,
    events: Sender<Event>,
    config: Vec<Host>,
    found: Vec<Host>,
    problems: Vec<String>,
    path: PathBuf,
    /// Files the config came from, with their change time, to notice edits.
    files: Vec<(PathBuf, Option<SystemTime>)>,
    /// "hostname:port" to its last answer.
    probes: HashMap<String, (Probe, Instant)>,
    asking: Vec<String>,
    discovering: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Opts { demo: false, check: true, tailscale: true, lan: true }
    }
}

fn target(h: &Host) -> String {
    format!("{}:{}", h.hostname, h.port)
}

fn mtime(p: &PathBuf) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

impl Poller {
    fn new(opts: Opts, ctx: egui::Context, out: Sender<Snapshot>, events: Sender<Event>) -> Poller {
        Poller {
            opts,
            ctx,
            out,
            events,
            config: Vec::new(),
            found: Vec::new(),
            problems: Vec::new(),
            path: PathBuf::new(),
            files: Vec::new(),
            probes: HashMap::new(),
            asking: Vec::new(),
            discovering: false,
        }
    }

    fn run(mut self, rx: Receiver<Event>) {
        self.load();
        self.discover();
        self.ask(false);
        self.send();
        loop {
            match rx.recv_timeout(Duration::from_secs(2)) {
                Ok(Event::Cmd(Cmd::Refresh)) => {
                    self.load();
                    self.discover();
                    self.ask(true);
                }
                Ok(Event::Probed(key, p)) => {
                    self.asking.retain(|k| k != &key);
                    self.probes.insert(key, (p, Instant::now()));
                }
                Ok(Event::Found(hosts)) => {
                    self.found = hosts;
                    self.discovering = false;
                    self.ask(false);
                }
                Err(RecvTimeoutError::Timeout) => {
                    if self.files.iter().any(|(p, t)| mtime(p) != *t) {
                        self.load();
                        self.ask(false);
                    } else {
                        continue;
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.send();
        }
    }

    fn load(&mut self) {
        let c = Config::load();
        self.config = Host::from_config(&c);
        self.problems = c.problems.clone();
        self.path = c.path.clone();
        let mut files: Vec<PathBuf> = vec![c.path.clone()];
        for b in &c.blocks {
            if !files.contains(&b.file) {
                files.push(b.file.clone());
            }
        }
        self.files = files.into_iter().map(|p| (p.clone(), mtime(&p))).collect();
    }

    fn discover(&mut self) {
        if self.discovering || !(self.opts.tailscale || self.opts.lan) {
            return;
        }
        self.discovering = true;
        let (tx, opts) = (self.events.clone(), self.opts);
        thread::spawn(move || {
            let (ts, lan) = thread::scope(|s| {
                let ts = s.spawn(|| if opts.tailscale { sources::tailscale::hosts() } else { Vec::new() });
                let lan = s.spawn(|| if opts.lan { sources::lan::hosts() } else { Vec::new() });
                (ts.join().unwrap_or_default(), lan.join().unwrap_or_default())
            });
            let _ = tx.send(Event::Found(ts.into_iter().chain(lan).collect()));
        });
    }

    /// Checks the hosts that have no recent answer. `force` asks again after FRESH.
    fn ask(&mut self, force: bool) {
        if !self.opts.check {
            return;
        }
        let hosts: Vec<Host> = self.hosts();
        for h in hosts.iter().filter(|h| h.direct() && h.online != Some(false)) {
            let key = target(h);
            let old = self.probes.get(&key).map(|(_, at)| at.elapsed());
            let stale = old.is_none_or(|age| force && age > FRESH);
            if !stale || self.asking.contains(&key) {
                continue;
            }
            self.asking.push(key.clone());
            let (tx, host, port) = (self.events.clone(), h.hostname.clone(), h.port);
            thread::spawn(move || {
                let _ = tx.send(Event::Probed(key, probe::probe(&host, port)));
            });
        }
    }

    /// Config hosts, then discovered hosts that the config does not already name.
    fn hosts(&self) -> Vec<Host> {
        let names: Vec<String> =
            self.config.iter().flat_map(|h| [h.alias.to_lowercase(), h.hostname.to_lowercase()]).collect();
        let mut out = self.config.clone();
        for h in &self.found {
            let dup = names.contains(&h.alias.to_lowercase()) || names.contains(&h.hostname.to_lowercase());
            if !dup && !out.iter().any(|o| o.key == h.key) {
                out.push(h.clone());
            }
        }
        let known_hosts = dirs::home_dir().unwrap_or_default().join(".ssh").join("known_hosts");
        let known_text = std::fs::read_to_string(&known_hosts).unwrap_or_default();
        for h in &mut out {
            if let Some((p, _)) = self.probes.get(&target(h)) {
                h.probe = Some(p.clone());
            } else if h.online == Some(false) {
                h.probe = Some(Probe {
                    reach: Reach::Down("Offline".into()),
                    ms: 0,
                    software: String::new(),
                    os: String::new(),
                    addr: String::new(),
                });
            }
            h.known = !known_text.is_empty()
                && russh::keys::known_hosts::known_host_keys_path(&h.hostname, h.port, &known_hosts)
                    .is_ok_and(|k| !k.is_empty());
        }
        out
    }

    fn send(&self) {
        let snap = Snapshot {
            hosts: self.hosts(),
            problems: self.problems.clone(),
            config_path: self.path.clone(),
            discovering: self.discovering,
        };
        let _ = self.out.send(snap);
        self.ctx.request_repaint();
    }
}

/// One pass without the window, for `--list` and `--json`.
pub fn once(opts: Opts) -> Snapshot {
    if opts.demo {
        return demo::snapshot();
    }
    let (tx, rx) = mpsc::channel();
    let (ev_tx, ev_rx) = mpsc::channel();
    let mut p = Poller::new(opts, egui::Context::default(), tx, ev_tx);
    p.load();
    if opts.tailscale || opts.lan {
        p.discover();
        if let Ok(Event::Found(h)) = ev_rx.recv_timeout(Duration::from_secs(8)) {
            p.found = h;
        }
        p.discovering = false;
    }
    p.ask(false);
    while !p.asking.is_empty() {
        match ev_rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Event::Probed(k, pr)) => {
                p.asking.retain(|x| x != &k);
                p.probes.insert(k, (pr, Instant::now()));
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    p.send();
    rx.try_recv().unwrap_or_default()
}
