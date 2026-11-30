use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use eframe::egui;

use crate::model::{Note, Snapshot};
use crate::{archive, dunst, rules, theme};

/// Dunst signals each change, so this tick only catches a missed signal and the theme.
pub const TICK: Duration = Duration::from_secs(10);
/// A new notification sends several signals at once. The read waits for the burst to end.
const SETTLE: Duration = Duration::from_millis(120);

pub enum Cmd {
    Refresh,
    Changed,
}

/// Reads dunst, saves notes that are new to the archive and returns the merged list.
pub struct Collector {
    boot: String,
    /// The first wall time seen for each live key. Dunst time stamps stop during suspend, so a later read maps them later.
    first_at: HashMap<String, i64>,
}

impl Collector {
    pub fn new() -> Collector {
        Collector { boot: dunst::boot_id(), first_at: HashMap::new() }
    }

    pub fn collect(&mut self) -> Snapshot {
        let server = dunst::server();
        let (live, error) = if server.is_dunst() {
            match dunst::history(&self.boot) {
                Ok(v) => (v, None),
                Err(e) => (Vec::new(), Some(e)),
            }
        } else {
            (Vec::new(), None)
        };
        let (notes, fresh) = self.merge(archive::load(), live);
        if let Err(e) = archive::append(&fresh) {
            eprintln!("tidings: cannot save history: {e}");
        }
        Snapshot { notes, rules: rules::load(), server, error, system_theme: None }
    }

    /// Returns the merged list, newest first, and the live notes the archive does not have yet, oldest first.
    fn merge(&mut self, saved: Vec<Note>, live: Vec<Note>) -> (Vec<Note>, Vec<Note>) {
        let known: HashSet<&str> = saved.iter().map(|n| n.key.as_str()).collect();
        let mut fresh: Vec<Note> = Vec::new();
        let mut live_by_key: HashMap<String, Note> = HashMap::new();
        for mut n in live {
            n.at = *self.first_at.entry(n.key.clone()).or_insert(n.at);
            if !known.contains(n.key.as_str()) {
                fresh.push(n.clone());
            }
            live_by_key.insert(n.key.clone(), n);
        }
        // Dunst lists newest first. The archive is oldest first.
        fresh.reverse();
        let mut out: Vec<Note> = saved
            .into_iter()
            .chain(fresh.iter().cloned())
            .map(|n| match live_by_key.remove(&n.key) {
                Some(mut l) => {
                    l.at = n.at;
                    l
                }
                None => n,
            })
            .collect();
        out.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.key.cmp(&a.key)));
        (out, fresh)
    }
}

/// Sends `Changed` each time dunst signals a change. Restarts busctl when dunst restarts.
fn watch(tx: Sender<Cmd>) {
    thread::Builder::new()
        .name("dunst-signals".into())
        .spawn(move || {
            loop {
                let child = Command::new("busctl")
                    .args([
                        "--user",
                        "monitor",
                        "--json=short",
                        "--match=type='signal',sender='org.freedesktop.Notifications'",
                    ])
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn();
                if let Ok(mut child) = child {
                    if let Some(out) = child.stdout.take() {
                        for line in BufReader::new(out).lines() {
                            if line.is_err() || tx.send(Cmd::Changed).is_err() {
                                let _ = child.kill();
                                let _ = child.wait();
                                return;
                            }
                        }
                    }
                    let _ = child.wait();
                }
                // busctl ends when dunst goes away. Tell the reader, then try again.
                if tx.send(Cmd::Changed).is_err() {
                    return;
                }
                thread::sleep(Duration::from_secs(3));
            }
        })
        .expect("spawn signal thread");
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
            watch(self_tx);
            let mut c = Collector::new();
            loop {
                let mut s = c.collect();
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

/// `tidings --record`: saves notifications to the archive while no window is open.
pub fn record() {
    let (tx, rx) = mpsc::channel();
    watch(tx);
    let mut c = Collector::new();
    loop {
        let s = c.collect();
        if let Some(e) = s.error {
            eprintln!("tidings: {e}");
        }
        if !wait(&rx, Duration::from_secs(60)) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Urgency;

    fn note(key: &str, at: i64, live: bool) -> Note {
        Note {
            key: key.into(),
            dunst_id: 1,
            app: "A".into(),
            summary: key.into(),
            body: String::new(),
            urgency: Urgency::Normal,
            category: String::new(),
            icon: String::new(),
            stack_tag: String::new(),
            urls: String::new(),
            at,
            live,
        }
    }

    #[test]
    fn merge_keeps_saved_time_and_marks_live() {
        let mut c = Collector { boot: String::new(), first_at: HashMap::new() };
        // The saved note keeps its time. The live copy of it marks it live.
        let saved = vec![note("old", 10, false), note("both", 20, false)];
        let live = vec![note("new2", 40, true), note("both", 25, true), note("new1", 30, true)];
        let (out, fresh) = c.merge(saved, live);
        let rows: Vec<_> = out.iter().map(|n| (n.key.as_str(), n.at, n.live)).collect();
        assert_eq!(rows, vec![("new2", 40, true), ("new1", 30, true), ("both", 20, true), ("old", 10, false)]);
        assert_eq!(fresh.iter().map(|n| n.key.as_str()).collect::<Vec<_>>(), vec!["new1", "new2"]);
        // A later read after suspend maps the same note later. The first time stays.
        let (out, _) = c.merge(Vec::new(), vec![note("new2", 99, true)]);
        assert_eq!(out[0].at, 40);
    }
}
