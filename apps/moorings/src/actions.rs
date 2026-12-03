use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::format::tilde;
use crate::model::{Proc, Server};
use crate::scan::procs;

/// A server gets this long to end after SIGTERM.
const GRACE: Duration = Duration::from_secs(5);

#[derive(Clone, Debug)]
pub enum Action {
    Open(String),
    Folder(PathBuf),
    Terminal(PathBuf),
    /// SIGTERM to the whole tree, or SIGKILL with `force`.
    Stop {
        key: String,
        name: String,
        procs: Vec<Proc>,
        container: Option<String>,
        force: bool,
    },
}

impl Action {
    pub fn stop(s: &Server, force: bool) -> Action {
        Action::Stop {
            key: s.key.clone(),
            name: s.main_port().map_or(s.name().to_string(), |p| format!("{} on {}", s.name(), p.port)),
            procs: s.procs.clone(),
            container: s.container.clone(),
            force,
        }
    }
}

pub struct Outcome {
    pub ok: bool,
    pub title: String,
    pub detail: String,
    /// The server that ignored SIGTERM. Its button now offers a forced stop.
    pub survived: Option<String>,
}

pub fn spawn(ctx: egui::Context, tx: Sender<Outcome>, a: Action, demo: bool) {
    thread::spawn(move || {
        let o = if demo { done("Demo", "Nothing changed") } else { run(a) };
        let _ = tx.send(o);
        ctx.request_repaint();
    });
}

fn done(title: &str, detail: &str) -> Outcome {
    Outcome { ok: true, title: title.into(), detail: detail.into(), survived: None }
}

fn result(r: Result<(), String>, title: &str, detail: &str) -> Outcome {
    match r {
        Ok(()) => done(title, detail),
        Err(e) => Outcome { ok: false, title: "Failed".into(), detail: e, survived: None },
    }
}

fn run(a: Action) -> Outcome {
    match a {
        Action::Open(url) => result(detached(OPENER, &[&url], None), "Opened", &url),
        Action::Folder(dir) => {
            result(detached(OPENER, &[&dir.display().to_string()], None), "Opened", &tilde(&dir))
        }
        Action::Terminal(dir) => result(terminal(&dir), "Terminal opened", &tilde(&dir)),
        Action::Stop { name, container: Some(id), force, .. } => {
            let out = Command::new("docker").args([if force { "kill" } else { "stop" }, &id]).output();
            let r = match out {
                Ok(o) if o.status.success() => Ok(()),
                Ok(o) => Err(String::from_utf8_lossy(&o.stderr).trim().to_string()),
                Err(e) => Err(format!("docker: {e}")),
            };
            result(r, "Stopped", &name)
        }
        Action::Stop { key, name, procs, force, .. } => {
            let left = stop(&procs, force, GRACE);
            if left == 0 {
                return done("Stopped", &name);
            }
            let detail = if force { format!("{name} still runs") } else { format!("{name} ignores the signal") };
            Outcome { ok: false, title: "Still running".into(), detail, survived: (!force).then_some(key) }
        }
    }
}

const OPENER: &str = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };

/// True while this exact process runs. A zombie counts as gone.
#[cfg(target_os = "macos")]
fn alive(p: &Proc) -> bool {
    procs::live_start(p.pid) == Some(p.start)
}

/// True while this exact process runs. A zombie counts as gone.
#[cfg(not(target_os = "macos"))]
fn alive(p: &Proc) -> bool {
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{}/stat", p.pid)) else { return false };
    let Some(i) = stat.rfind(')') else { return false };
    let f: Vec<&str> = stat[i + 1..].split_whitespace().collect();
    f.first().is_some_and(|s| *s != "Z") && f.get(19).and_then(|v| v.parse().ok()) == Some(p.start)
}

/// Signals the tree and the children it got since the last scan. Returns how many still run after `grace`.
fn stop(list: &[Proc], force: bool, grace: Duration) -> usize {
    let all = procs::all();
    let mut targets: Vec<Proc> = list.iter().filter(|p| alive(p)).cloned().collect();
    if let Some(root) = targets.first().map(|p| p.pid) {
        for (pid, depth) in procs::tree(root, &all) {
            if !targets.iter().any(|t| t.pid == pid)
                && let Some(i) = all.get(&pid)
            {
                targets.push(Proc { pid, start: i.start, cmd: String::new(), rss: 0, depth });
            }
        }
    }
    // Root first, so a watcher does not start its child again.
    for p in targets.iter().filter(|p| p.pid > 1) {
        // SAFETY: kill takes plain numbers. `alive` checked that the PID is still this process.
        unsafe { libc::kill(p.pid, if force { libc::SIGKILL } else { libc::SIGTERM }) };
    }
    let end = Instant::now() + grace;
    loop {
        let left = targets.iter().filter(|p| alive(p)).count();
        if left == 0 || Instant::now() > end {
            return left;
        }
        thread::sleep(Duration::from_millis(80));
    }
}

/// Starts a program that outlives this window.
fn detached(bin: &str, args: &[&str], dir: Option<&Path>) -> Result<(), String> {
    let mut c = Command::new(bin);
    c.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
    if let Some(d) = dir {
        c.current_dir(d);
    }
    let mut child = c.spawn().map_err(|e| format!("{bin}: {e}"))?;
    thread::spawn(move || child.wait());
    Ok(())
}

/// Opens the first terminal app found, in `dir`. Terminal ships with macOS.
#[cfg(target_os = "macos")]
fn terminal(dir: &Path) -> Result<(), String> {
    let apps = ["Ghostty", "iTerm", "WezTerm", "kitty", "Alacritty"];
    let app = apps
        .iter()
        .find(|a| Path::new(&format!("/Applications/{a}.app")).exists())
        .copied()
        .unwrap_or("Terminal");
    detached("open", &["-a", app, &dir.display().to_string()], None)
}

#[cfg(not(target_os = "macos"))]
fn terminal(dir: &Path) -> Result<(), String> {
    let own = std::env::var("TERMINAL").unwrap_or_default();
    let known = ["xdg-terminal-exec", own.as_str(), "kitty", "ghostty", "foot", "alacritty", "wezterm", "konsole"];
    let found = known.iter().filter(|b| !b.is_empty()).find(|b| detached(b, &[], Some(dir)).is_ok());
    found.map(|_| ()).ok_or_else(|| "no terminal found, set $TERMINAL".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc_of(pid: i32) -> Proc {
        let i = &procs::all()[&pid];
        Proc { pid, start: i.start, cmd: String::new(), rss: 0, depth: 0 }
    }

    #[test]
    fn stops_its_own_child_tree() {
        let mut c = Command::new("sh").args(["-c", "sleep 60 & sleep 60; true"]).spawn().unwrap();
        thread::sleep(Duration::from_millis(150));
        let pid = c.id() as i32;
        assert!(procs::tree(pid, &procs::all()).len() >= 2);
        let waiter = thread::spawn(move || c.wait());
        assert_eq!(stop(&[proc_of(pid)], false, Duration::from_secs(3)), 0);
        waiter.join().unwrap().unwrap();
    }

    #[test]
    fn a_reused_pid_is_not_signalled() {
        let mut c = Command::new("sleep").arg("60").spawn().unwrap();
        let mut p = proc_of(c.id() as i32);
        p.start += 1;
        assert_eq!(stop(&[p], false, Duration::ZERO), 0);
        assert!(c.try_wait().unwrap().is_none());
        c.kill().unwrap();
        c.wait().unwrap();
    }

    #[test]
    fn force_ends_what_ignores_sigterm() {
        let mut c = Command::new("sh").args(["-c", "trap '' TERM; while :; do sleep 0.1; done"]).spawn().unwrap();
        thread::sleep(Duration::from_millis(150));
        let p = proc_of(c.id() as i32);
        let waiter = thread::spawn(move || c.wait());
        assert!(stop(std::slice::from_ref(&p), false, Duration::from_millis(400)) >= 1);
        assert_eq!(stop(&[p], true, Duration::from_secs(3)), 0);
        waiter.join().unwrap().unwrap();
    }
}
