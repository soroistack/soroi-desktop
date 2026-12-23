//! Runs the git program. Reads and writes both go through it, so the person's hooks, credentials,
//! SSH config, signing and settings work as in a terminal.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

/// The most output one read keeps. A larger diff is cut.
pub const READ_CAP: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Git {
    /// The top folder of the work tree.
    pub root: PathBuf,
}

pub struct Output {
    pub bytes: Vec<u8>,
    /// True when the output was longer than the cap.
    pub cut: bool,
}

impl Git {
    fn command(&self) -> Command {
        let mut c = Command::new("git");
        c.current_dir(&self.root);
        // Set when a git alias or hook starts the app. They would point every command at another repository.
        for k in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX", "GIT_COMMON_DIR"] {
            c.env_remove(k);
        }
        // Error messages stay English, because the app looks for a few of them.
        c.env("LANGUAGE", "en");
        c.stdin(Stdio::null());
        c
    }

    /// A command that only reads. It never takes the index lock, so it cannot get in the way of git in a terminal.
    pub fn reader(&self, args: &[&str]) -> Command {
        let mut c = self.command();
        c.env("GIT_OPTIONAL_LOCKS", "0");
        c.args(["--literal-pathspecs", "-c", "core.quotePath=false", "-c", "log.showSignature=false"]).args(args);
        c
    }

    pub fn read(&self, args: &[&str]) -> Result<Vec<u8>, String> {
        self.read_ok(args, &[0], usize::MAX).map(|o| o.bytes)
    }

    pub fn read_text(&self, args: &[&str]) -> Result<String, String> {
        self.read(args).map(|b| String::from_utf8_lossy(&b).trim_end_matches('\n').to_string())
    }

    /// Reads at most `cap` bytes and stops git there. `codes` are the exit codes that mean success.
    pub fn read_ok(&self, args: &[&str], codes: &[i32], cap: usize) -> Result<Output, String> {
        let mut child = self
            .reader(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot run git: {e}"))?;
        let err = drain(child.stderr.take());
        let mut bytes = Vec::new();
        if let Some(out) = child.stdout.take() {
            let limit = (cap as u64).saturating_add(1);
            out.take(limit).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        }
        if bytes.len() > cap {
            let _ = child.kill();
            let _ = child.wait();
            bytes.truncate(cap);
            return Ok(Output { bytes, cut: true });
        }
        let status = child.wait().map_err(|e| e.to_string())?;
        if status.code().is_some_and(|c| codes.contains(&c)) {
            return Ok(Output { bytes, cut: false });
        }
        Err(message(&collect(&err)).unwrap_or_else(|| format!("git {} failed", args.first().unwrap_or(&""))))
    }

    /// Runs a command that changes the repository. Returns what git printed.
    pub fn write(&self, args: &[&str], stdin: Option<&[u8]>, cancel: &AtomicBool) -> Result<String, String> {
        let mut cmd = self.command();
        // No terminal and no editor here: git must fail instead of waiting for one.
        cmd.env("GIT_TERMINAL_PROMPT", "0").env("GIT_EDITOR", "true").args(args);
        cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
        if stdin.is_some() {
            cmd.stdin(Stdio::piped());
        }
        let mut child = cmd.spawn().map_err(|e| format!("cannot run git: {e}"))?;
        let (out, err) = (drain(child.stdout.take()), drain(child.stderr.take()));
        if let (Some(mut pipe), Some(data)) = (child.stdin.take(), stdin) {
            // A failed write means git stopped early. Its exit code and message tell why.
            let _ = pipe.write_all(data);
        }
        let ok = wait(&mut child, cancel)?;
        let text = [collect(&err), collect(&out)].concat();
        let text = message(&text).unwrap_or_default();
        if ok { Ok(text) } else { Err(if text.is_empty() { "git failed without a message".into() } else { text }) }
    }
}

fn wait(child: &mut Child, cancel: &AtomicBool) -> Result<bool, String> {
    loop {
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
            return Ok(st.success());
        }
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Stopped".into());
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

/// Reads a pipe on its own thread, so git never blocks on a full one.
fn drain(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    if let Some(mut pipe) = pipe {
        std::thread::spawn(move || {
            let mut buf = [0; 8192];
            while let Ok(n) = pipe.read(&mut buf) {
                if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
    }
    rx
}

/// Everything the pipe gave. A helper that outlives git, like the credential cache, can keep the pipe
/// open, so this waits only a moment for more.
fn collect(rx: &mpsc::Receiver<Vec<u8>>) -> Vec<u8> {
    let mut out = Vec::new();
    while let Ok(part) = rx.recv_timeout(Duration::from_millis(500)) {
        out.extend(part);
    }
    out
}

/// Git's words for a person: no progress lines, and only what stays after a carriage return.
fn message(bytes: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let lines: Vec<&str> = text
        .lines()
        .map(|l| l.trim_end_matches('\r').rsplit('\r').next().unwrap_or("").trim_end())
        .filter(|l| !l.is_empty())
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Finds the repository that holds `path`.
pub fn open(path: &Path) -> Result<Git, String> {
    let dir = if path.is_file() { path.parent().unwrap_or(path) } else { path };
    if !dir.is_dir() {
        return Err(format!("There is no folder {}", path.display()));
    }
    let at = Git { root: dir.to_path_buf() };
    let top = at.read(&["rev-parse", "--show-toplevel"]).map_err(|e| {
        if e.contains("not a git repository") { format!("{} is not in a git repository", dir.display()) } else { e }
    })?;
    let top = String::from_utf8_lossy(&top);
    Ok(Git { root: PathBuf::from(top.strip_suffix('\n').unwrap_or(&top)) })
}
