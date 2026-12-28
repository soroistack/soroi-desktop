//! `soroi-dispatch --runner <dir>`: runs one turn of Claude Code apart from the window, so the
//! turn goes on when Dispatch closes. The window starts it and talks to it through files in `dir`:
//!
//! - `spec.json`: the program, folder, arguments, login and first message.
//! - `in`: a named pipe. Each line goes to Claude Code's stdin.
//! - `out.jsonl`: every line Claude Code writes, `dispatch_closed` when the runner closes Claude
//!   Code's stdin, `dispatch_dropped` for a message that came after that, and one `dispatch_exit` line.
//! - `runner.pid`, `claude.pid`: for the window to see if the turn still runs and to stop it.

use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// How long Claude Code waits for another message after its last result. A message in this time
/// goes on in the same process. Background commands keep it waiting longer, see `main`.
const IDLE: Duration = Duration::from_secs(60);
/// Claude Code takes a message that comes during a turn into that turn, with no result of its own.
/// So a result that leaves messages counted, with no new turn in this time, took them all.
pub const MERGE_WAIT: Duration = Duration::from_secs(3);

/// Lowers a count by `n`, not below zero. Gives the count before.
pub fn take(count: &AtomicUsize, n: usize) -> usize {
    count.try_update(Ordering::SeqCst, Ordering::SeqCst, |c| Some(c.saturating_sub(n))).unwrap_or(0)
}

/// True for a `cancelled` line of a message Claude Code had not started: you took it back, so it
/// gets no result. A stop also cancels the message of the turn it stops, but that turn has its result.
pub fn withdrawn(v: &Value, started: &mut HashSet<String>) -> bool {
    if v.get("type").and_then(Value::as_str) != Some("command_lifecycle") {
        return false;
    }
    let uuid = v.get("command_uuid").and_then(Value::as_str).unwrap_or_default();
    match v.get("state").and_then(Value::as_str) {
        Some("started") => {
            started.insert(uuid.to_string());
            false
        }
        Some("completed") => {
            started.remove(uuid);
            false
        }
        Some("cancelled") => !started.remove(uuid),
        _ => false,
    }
}

/// Claude Code starts a turn with an init line.
/// A result that answers none of your messages. On `--resume` Claude Code first takes in the
/// notice of a background command the last process left, and ends that turn with an empty
/// result and no model call. Your message starts after it.
pub fn empty_result(v: &Value) -> bool {
    v.get("type").and_then(Value::as_str) == Some("result")
        && v.get("num_turns").and_then(Value::as_u64) == Some(0)
        && v.get("is_error").and_then(Value::as_bool) != Some(true)
        && v.get("result").and_then(Value::as_str).unwrap_or_default().trim().is_empty()
}

pub fn turn_start(v: &Value) -> bool {
    v.get("type").and_then(Value::as_str) == Some("system") && v.get("subtype").and_then(Value::as_str) == Some("init")
}

pub fn main(dir: &Path) -> i32 {
    let _ = std::fs::write(dir.join("runner.pid"), std::process::id().to_string());
    let Ok(mut out) = OpenOptions::new().create(true).append(true).open(dir.join("out.jsonl")) else { return 1 };
    let mut finish = |ok: bool, detail: &str| {
        let line = json!({ "type": "dispatch_exit", "ok": ok, "detail": detail });
        let _ = out.write_all(format!("{line}\n").as_bytes());
        let _ = std::fs::remove_file(dir.join("in"));
    };
    let spec: Value = std::fs::read_to_string(dir.join("spec.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let s = |k: &str| spec.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let program = s("program");
    let args: Vec<String> = spec
        .get("args")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default();

    let mut cmd = Command::new(&program);
    match s("config_dir").as_str() {
        "" => cmd.env_remove("CLAUDE_CONFIG_DIR"),
        d => cmd.env("CLAUDE_CONFIG_DIR", d),
    };
    let err = File::create(dir.join("err.txt")).map(Stdio::from).unwrap_or_else(|_| Stdio::null());
    // Claude Code prefers an API key over the subscription login. Dispatch runs on the subscription only.
    cmd.env_remove("ANTHROPIC_API_KEY")
        .env_remove("ANTHROPIC_AUTH_TOKEN")
        // Claude Code refuses to start inside another Claude Code session.
        .env_remove("CLAUDECODE")
        .env_remove("CLAUDE_CODE_ENTRYPOINT")
        // Waits for the MCP servers before the first request. A server that connects late changes
        // the tool list, and then the whole resumed context is written to the prompt cache again.
        .env("MCP_CONNECTION_NONBLOCKING", "0")
        // `soroi-dispatch --spawn` reads them, so a chat Claude makes runs on the same login.
        .env("DISPATCH_TASK", s("task"))
        .env("DISPATCH_LOGIN", s("account"))
        .args(&args)
        .current_dir(s("cwd"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(err)
        // Its own process group, so Stop also ends the commands Claude started.
        .process_group(0);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            finish(false, &format!("cannot start {program}: {e}"));
            return 1;
        }
    };
    let _ = std::fs::write(dir.join("claude.pid"), child.id().to_string());
    let stdin = Arc::new(Mutex::new(child.stdin.take()));
    let open = Arc::new(AtomicUsize::new(0));
    let idle = Arc::new(Mutex::new(None::<Instant>));
    // A result that left messages counted: when it came and how many.
    let merge = Arc::new(Mutex::new(None::<(Instant, usize)>));
    let send = |line: &str| {
        let Ok(mut slot) = stdin.lock() else { return };
        if let Some(w) = slot.as_mut()
            && writeln!(w, "{line}").and_then(|_| w.flush()).is_err()
        {
            *slot = None;
        }
    };
    if let Some(first) = spec.get("message") {
        open.fetch_add(1, Ordering::SeqCst);
        send(&first.to_string());
    }

    let done = Arc::new(AtomicBool::new(false));
    // Claude Code's background commands. While one runs, Claude Code stays and goes on by itself
    // when it ends, so a new message must go to this process and not to a second one.
    let background = Arc::new(AtomicUsize::new(0));
    let stdout = child.stdout.take();
    let reader = {
        let (open, idle, done, background, merge) =
            (open.clone(), idle.clone(), done.clone(), background.clone(), merge.clone());
        let mut out = OpenOptions::new().append(true).open(dir.join("out.jsonl")).ok();
        let stdin = stdin.clone();
        std::thread::spawn(move || {
            let mut started = HashSet::new();
            for line in stdout.into_iter().flat_map(|s| BufReader::new(s).lines()) {
                let Ok(line) = line else { break };
                if let Some(o) = out.as_mut() {
                    let _ = o.write_all(format!("{line}\n").as_bytes());
                }
                let v = serde_json::from_str::<Value>(&line).unwrap_or_default();
                let result = v.get("type").and_then(Value::as_str) == Some("result") && !empty_result(&v);
                if withdrawn(&v, &mut started) {
                    take(&open, 1);
                }
                if v.get("subtype").and_then(Value::as_str) == Some("background_tasks_changed") {
                    let n = v.get("tasks").and_then(Value::as_array).map_or(0, Vec::len);
                    background.store(n, Ordering::SeqCst);
                    // A finished command starts a new turn just after this line. Its permission
                    // questions need stdin, so the quiet time starts again here.
                    let mut idle = idle.lock().unwrap();
                    *idle = idle.map(|_| Instant::now());
                }
                if turn_start(&v) {
                    *merge.lock().unwrap() = None;
                    // Claude Code starts turns by itself too (a finished command, a message from
                    // another session). Stdin stays open until that turn's result.
                    *idle.lock().unwrap() = None;
                }
                if result {
                    // The answer has the size at which Claude Code compacts, from its settings and defaults.
                    if let Some(w) = stdin.lock().unwrap().as_mut() {
                        let ask = json!({ "type": "control_request", "request_id": "context",
                            "request": { "subtype": "get_context_usage", "detail": "summary" } });
                        let _ = writeln!(w, "{ask}");
                    }
                    let before = take(&open, 1);
                    match before.saturating_sub(1) {
                        0 => *idle.lock().unwrap() = Some(Instant::now()),
                        left => *merge.lock().unwrap() = Some((Instant::now(), left)),
                    }
                }
            }
            done.store(true, Ordering::SeqCst);
        })
    };

    // Read and write, so the pipe never reads as closed while no window has it open.
    let pipe = OpenOptions::new().read(true).write(true).custom_flags(libc::O_NONBLOCK).open(dir.join("in"));
    let mut buf = Vec::new();
    let note = |v: Value| {
        if let Ok(mut o) = OpenOptions::new().append(true).open(dir.join("out.jsonl")) {
            let _ = o.write_all(format!("{v}\n").as_bytes());
        }
    };
    let mut closed = false;
    while !done.load(Ordering::SeqCst) {
        if let Ok(p) = &pipe {
            let mut fds = libc::pollfd { fd: p.as_raw_fd(), events: libc::POLLIN, revents: 0 };
            // SAFETY: poll reads one pollfd that lives on this stack frame.
            unsafe { libc::poll(&mut fds, 1, 200) };
            let mut chunk = [0u8; 65536];
            while let Ok(n) = (&*p).read(&mut chunk) {
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
            }
        } else {
            std::thread::sleep(Duration::from_millis(200));
        }
        while let Some(i) = buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buf.drain(..=i).collect();
            let line = String::from_utf8_lossy(&line).trim().to_string();
            let kind = serde_json::from_str::<Value>(&line)
                .ok()
                .and_then(|v| v.get("type").and_then(Value::as_str).map(str::to_string));
            match kind.as_deref() {
                // Older windows sent this after each result. The runner now decides when to close.
                Some("dispatch_close") => {}
                // Too late for this process: the window starts a new one with this message.
                Some("user") if closed => {
                    let message = serde_json::from_str::<Value>(&line).unwrap_or_default();
                    note(json!({ "type": "dispatch_dropped", "message": message }));
                }
                Some("user") => {
                    open.fetch_add(1, Ordering::SeqCst);
                    *idle.lock().unwrap() = None;
                    send(&line);
                }
                Some(_) => send(&line),
                None => {}
            }
        }
        let merged = merge.lock().unwrap().take_if(|(at, _)| at.elapsed() > MERGE_WAIT);
        if let Some((_, left)) = merged {
            let before = take(&open, left);
            if before <= left {
                *idle.lock().unwrap() = Some(Instant::now());
            }
        }
        let quiet = idle.lock().unwrap().is_some_and(|at| at.elapsed() > IDLE);
        if !closed && quiet && open.load(Ordering::SeqCst) == 0 && background.load(Ordering::SeqCst) == 0 {
            closed = true;
            *stdin.lock().unwrap() = None;
            note(json!({ "type": "dispatch_closed" }));
        }
    }
    let _ = reader.join();
    let status = child.wait();
    let ok = status.as_ref().is_ok_and(|s| s.success());
    let detail = if ok {
        String::new()
    } else {
        let err = std::fs::read_to_string(dir.join("err.txt")).unwrap_or_default();
        let last = err.lines().map(str::trim).rfind(|l| !l.is_empty()).map(|l| crate::format::line(l, 240));
        last.unwrap_or_else(|| match &status {
            Ok(s) => format!("Claude Code ended with {s}"),
            Err(e) => e.to_string(),
        })
    };
    finish(ok, &detail);
    0
}

/// Starts a runner in its own session, so closing the window does not end it.
pub fn spawn(dir: &Path) -> Result<(), String> {
    let mut cmd = Command::new(program());
    cmd.arg("--runner").arg(dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // SAFETY: setsid only changes the session of the new child before exec.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = cmd.spawn().map_err(|e| format!("cannot start the Dispatch runner: {e}"))?;
    // Reaps the runner when it ends while the window is open.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// This program's file. An update replaces the file while the window runs, and Linux then
/// names the old one "<path> (deleted)", so take the new file at the same path.
pub fn program() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    if exe.exists() {
        return exe;
    }
    let path = exe.to_string_lossy();
    let new = PathBuf::from(path.strip_suffix(" (deleted)").unwrap_or(&path));
    if new.exists() { new } else { PathBuf::from("soroi-dispatch") }
}

/// Where the runners of all tasks keep their files.
pub fn runs_dir() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("soroi-dispatch").join("runs"))
}

/// True while the process in `dir/<file>` runs.
pub fn alive(dir: &Path, file: &str) -> bool {
    let pid: i32 = std::fs::read_to_string(dir.join(file)).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
    // SAFETY: kill with signal 0 only checks that the process exists.
    pid > 0 && unsafe { libc::kill(pid, 0) } == 0
}

pub fn mkfifo(path: &Path) -> Result<(), String> {
    let c = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).map_err(|e| e.to_string())?;
    // SAFETY: mkfifo reads the C string we own.
    if unsafe { libc::mkfifo(c.as_ptr(), 0o600) } == 0 {
        Ok(())
    } else {
        Err(format!("cannot make {}: {}", path.display(), std::io::Error::last_os_error()))
    }
}
