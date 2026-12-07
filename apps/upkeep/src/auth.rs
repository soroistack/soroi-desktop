//! Asks for the root password in the Upkeep window, not in a terminal.
//!
//! A job runs with Upkeep's own `sudo` first on PATH. It runs the real sudo with `-A`, so sudo starts
//! `upkeep --askpass` when it needs the password. That process gets the password from the window over a socket.
//! The socket answers only processes of the running job. The window keeps the password until the job ends,
//! so yay, makepkg and pacman ask once per job.
#![cfg_attr(target_os = "macos", allow(dead_code))]

use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use eframe::egui;

/// How a job gets root.
#[derive(Clone, Debug, PartialEq)]
pub enum Root {
    /// The real sudo. Upkeep asks for the password.
    Sudo(PathBuf),
    /// No sudo: the desktop's polkit agent asks.
    Pkexec,
}

impl Root {
    /// `None` on macOS, where Homebrew needs no root, and when this machine has neither sudo nor pkexec.
    pub fn detect(apt_without_sudo: bool) -> Option<Root> {
        if cfg!(target_os = "macos") {
            return None;
        }
        if !apt_without_sudo && let Some(p) = which("sudo") {
            return Some(Root::Sudo(p));
        }
        which("pkexec").map(|_| Root::Pkexec)
    }
}

fn which(prog: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths).map(|d| d.join(prog)).find(|p| p.is_file())
}

/// A password request from sudo, waiting for the person.
pub struct Ask {
    /// The last password was wrong.
    pub retry: bool,
    reply: Sender<Option<String>>,
}

impl Ask {
    /// A request nobody waits for, for `--demo --password` screenshots.
    pub fn demo() -> Ask {
        Ask { retry: false, reply: mpsc::channel().0 }
    }

    /// `None` when the person cancels. sudo then stops and the job fails.
    pub fn answer(self, password: Option<String>) {
        let _ = self.reply.send(password);
    }
}

#[derive(Default)]
struct Shared {
    /// The process id of the running job's shell. Only its children get an answer.
    job: Option<i32>,
    password: Option<String>,
    /// sudo processes that got the password. A second request from one of them means the password was wrong.
    answered: Vec<i32>,
    cancelled: bool,
}

pub struct Auth {
    dir: PathBuf,
    shared: Arc<Mutex<Shared>>,
    pub asks: Receiver<Ask>,
}

impl Auth {
    /// Writes the `sudo` and `askpass` scripts to a private folder and listens on its socket.
    pub fn start(root: &Root, ctx: egui::Context) -> Result<Auth, String> {
        // After Upkeep updates itself, Linux names the old file "upkeep (deleted)". The new file sits at the old path.
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe = PathBuf::from(exe.display().to_string().trim_end_matches(" (deleted)"));
        Auth::start_with(root, &exe, true, ctx)
    }

    /// `sudo_only` answers only when the asker's parent runs as root. Tests turn it off for their fake sudo.
    fn start_with(root: &Root, exe: &Path, sudo_only: bool, ctx: egui::Context) -> Result<Auth, String> {
        let base = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let dir = base.join(format!("upkeep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::DirBuilder::new().mode(0o700).create(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let shim = match root {
            Root::Sudo(real) => format!("exec {} -A \"$@\"", quote(real)),
            // pkexec takes no sudo options. yay, paru, makepkg and Upkeep pass none.
            Root::Pkexec => "exec pkexec \"$@\"".to_string(),
        };
        script(&dir.join("sudo"), &shim)?;
        script(&dir.join("askpass"), &format!("exec {} --askpass \"$@\"", quote(exe)))?;
        let listener = UnixListener::bind(dir.join("sock")).map_err(|e| format!("cannot open the password socket: {e}"))?;
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (tx, asks) = mpsc::channel();
        let s = shared.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().map_while(Result::ok) {
                let (s, tx, ctx) = (s.clone(), tx.clone(), ctx.clone());
                std::thread::spawn(move || serve(stream, &s, &tx, &ctx, sudo_only));
            }
        });
        Ok(Auth { dir, shared, asks })
    }

    /// What the job's shell needs: Upkeep's `sudo` first on PATH, and the askpass for sudo.
    pub fn env(&self) -> Vec<(String, String)> {
        let path = std::env::var("PATH").unwrap_or_default();
        vec![
            ("PATH".into(), format!("{}:{path}", self.dir.display())),
            ("SUDO_ASKPASS".into(), self.dir.join("askpass").display().to_string()),
            ("UPKEEP_ASKPASS".into(), self.dir.join("sock").display().to_string()),
        ]
    }

    pub fn begin(&self, job: u32) {
        let mut s = lock(&self.shared);
        forget(&mut s);
        s.job = Some(job as i32);
    }

    /// Forgets the password. Returns true when the person cancelled a password request.
    pub fn end(&self) -> bool {
        let mut s = lock(&self.shared);
        let cancelled = s.cancelled;
        forget(&mut s);
        cancelled
    }
}

impl Drop for Auth {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn lock(m: &Mutex<Shared>) -> std::sync::MutexGuard<'_, Shared> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn forget(s: &mut Shared) {
    if let Some(p) = s.password.take() {
        wipe(p);
    }
    *s = Shared::default();
}

/// Overwrites the password bytes before the memory goes back to the allocator.
fn wipe(s: String) {
    let mut b = s.into_bytes();
    for x in b.iter_mut() {
        // SAFETY: x is a valid, aligned byte of b. The volatile write stops the compiler from dropping it.
        unsafe { std::ptr::write_volatile(x, 0) };
    }
}

fn quote(p: &Path) -> String {
    format!("'{}'", p.display().to_string().replace('\'', "'\\''"))
}

fn script(path: &Path, body: &str) -> Result<(), String> {
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())
}

/// Answers one `upkeep --askpass`: the kept password, or the person's answer in the window.
fn serve(mut stream: UnixStream, shared: &Mutex<Shared>, tx: &Sender<Ask>, ctx: &egui::Context, sudo_only: bool) {
    let reply = |stream: &mut UnixStream, pw: &str| {
        let _ = stream.write_all(format!("{pw}\n").as_bytes());
    };
    let job = lock(shared).job;
    let Some((pid, uid)) = peer(&stream) else { return reply(&mut stream, "") };
    // SAFETY: getuid has no preconditions.
    let me = unsafe { libc::getuid() };
    if uid != me || !job.is_some_and(|j| descends(pid, j)) {
        return reply(&mut stream, "");
    }
    let sudo = ppid(pid).unwrap_or(pid);
    // An AUR build also runs inside the job. Only the real sudo, which runs as root, gets the password.
    if sudo_only && euid(sudo) != Some(0) {
        return reply(&mut stream, "");
    }
    let retry = {
        let mut s = lock(shared);
        let retry = s.answered.contains(&sudo);
        if retry {
            if let Some(p) = s.password.take() {
                wipe(p);
            }
        } else if let Some(p) = &s.password {
            let p = p.clone();
            s.answered.push(sudo);
            drop(s);
            reply(&mut stream, &p);
            return wipe(p);
        }
        retry
    };
    let (rtx, rrx) = mpsc::channel();
    if tx.send(Ask { retry, reply: rtx }).is_err() {
        return reply(&mut stream, "");
    }
    ctx.request_repaint();
    match rrx.recv().ok().flatten() {
        Some(p) => {
            let mut s = lock(shared);
            if s.job != job {
                return reply(&mut stream, "");
            }
            s.answered.push(sudo);
            s.password = Some(p.clone());
            drop(s);
            reply(&mut stream, &p);
            wipe(p);
        }
        None => {
            lock(shared).cancelled = true;
            reply(&mut stream, "");
        }
    }
}

/// The process id and user id on the other end of the socket.
#[cfg(target_os = "linux")]
fn peer(s: &UnixStream) -> Option<(i32, u32)> {
    use std::os::fd::AsRawFd;
    let mut c = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: c and len are valid for writes and len holds the size of c.
    let r = unsafe {
        libc::getsockopt(s.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut c).cast(), &mut len)
    };
    (r == 0).then_some((c.pid, c.uid))
}

#[cfg(not(target_os = "linux"))]
fn peer(_: &UnixStream) -> Option<(i32, u32)> {
    None
}

fn ppid(pid: i32) -> Option<i32> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    s[s.rfind(')')? + 1..].split_whitespace().nth(1)?.parse().ok()
}

fn euid(pid: i32) -> Option<u32> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    s.lines().find_map(|l| l.strip_prefix("Uid:"))?.split_whitespace().nth(1)?.parse().ok()
}

fn descends(mut pid: i32, root: i32) -> bool {
    for _ in 0..64 {
        if pid == root {
            return true;
        }
        if pid <= 1 {
            return false;
        }
        match ppid(pid) {
            Some(p) => pid = p,
            None => return false,
        }
    }
    false
}

/// `upkeep --askpass`, run by sudo: prints the password from the window. Exit code 1 when there is none.
pub fn askpass() -> i32 {
    let Some(path) = std::env::var_os("UPKEEP_ASKPASS") else {
        eprintln!("upkeep: --askpass runs only inside an Upkeep job");
        return 1;
    };
    let Ok(stream) = UnixStream::connect(path) else { return 1 };
    let mut line = String::new();
    if BufReader::new(stream).read_line(&mut line).is_err() {
        return 1;
    }
    let pw = line.trim_end_matches('\n');
    if pw.is_empty() {
        return 1;
    }
    println!("{pw}");
    wipe(line);
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_own_children() {
        let me = std::process::id() as i32;
        let child = std::process::Command::new("sleep").arg("5").spawn().unwrap();
        assert!(descends(child.id() as i32, me));
        assert!(!descends(me, child.id() as i32));
        let mut child = child;
        let _ = child.kill();
        let _ = child.wait();
    }

    /// Runs a job through a fake sudo that prints the password it gets. Needs `cargo build` first for the askpass binary.
    #[test]
    fn answers_job_sudo_only() {
        let exe = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/debug/upkeep");
        if !exe.is_file() {
            return;
        }
        let tmp = std::env::temp_dir().join(format!("upkeep-auth-test-{}", std::process::id()));
        std::fs::create_dir_all(&tmp).unwrap();
        let fake = tmp.join("sudo");
        script(&fake, "shift; pw=$(\"$SUDO_ASKPASS\" '[sudo] password: ') || { echo refused; exit 1; }; echo \"got:$pw\"").unwrap();
        let auth = Auth::start_with(&Root::Sudo(fake), &exe, false, egui::Context::default()).unwrap();
        // Two sudo calls in one job: the window asks once.
        let cmd = "sudo true; sudo true";
        let (rx, pid) = crate::upgrade::run_background(cmd, auth.env(), false, egui::Context::default()).unwrap();
        auth.begin(pid);
        let ask = auth.asks.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        assert!(!ask.retry);
        ask.answer(Some("hunter2".into()));
        let mut lines = Vec::new();
        while let Ok(crate::upgrade::Out::Line(l)) = rx.recv_timeout(std::time::Duration::from_secs(10)) {
            lines.push(l);
        }
        assert_eq!(lines, ["got:hunter2", "got:hunter2"]);
        assert!(auth.asks.try_recv().is_err());
        // A process outside the job gets nothing.
        let out = std::process::Command::new(&exe).arg("--askpass").envs(auth.env()).output().unwrap();
        assert!(!out.status.success() && out.stdout.is_empty());
        assert!(!auth.end());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn reads_effective_uid() {
        // SAFETY: geteuid has no preconditions.
        assert_eq!(euid(std::process::id() as i32), Some(unsafe { libc::geteuid() }));
        assert_eq!(euid(1), Some(0));
    }

    #[test]
    fn quotes_paths() {
        assert_eq!(quote(Path::new("/usr/bin/sudo")), "'/usr/bin/sudo'");
        assert_eq!(quote(Path::new("/a'b")), "'/a'\\''b'");
    }
}
