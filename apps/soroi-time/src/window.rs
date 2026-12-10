//! One timer window at a time. The window writes its process id to a file in the runtime folder.
//! The tray and `--popover` open a new window only when no live window holds it, and close it otherwise.

use std::path::PathBuf;

fn path() -> Option<PathBuf> {
    Some(dirs::runtime_dir().or_else(dirs::cache_dir)?.join("soroi-time-window.pid"))
}

/// The process id of the open window. A stale file, or an id that now belongs to another program, gives None.
fn running() -> Option<i32> {
    let pid = path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| s.trim().parse::<i32>().ok())?;
    if pid <= 0 || pid == std::process::id() as i32 {
        return None;
    }
    #[cfg(target_os = "linux")]
    {
        // A reused id can belong to `soroi-time --tray` or another program. Only a window counts.
        let cmd = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
        let args: Vec<&[u8]> = cmd.split(|b| *b == 0).collect();
        let is_app = args.first().is_some_and(|a| a.ends_with(b"soroi-time"));
        let no_window = args.iter().any(|a| matches!(*a, b"--tray" | b"--status" | b"--toggle" | b"--start" | b"--projects"));
        (is_app && !no_window).then_some(pid)
    }
    #[cfg(not(target_os = "linux"))]
    {
        // SAFETY: signal 0 only checks that the process exists. It sends nothing.
        (unsafe { libc::kill(pid, 0) } == 0).then_some(pid)
    }
}

pub fn is_open() -> bool {
    running().is_some()
}

pub struct Claim(Option<PathBuf>);

impl Drop for Claim {
    fn drop(&mut self) {
        if let Some(p) = &self.0
            && std::fs::read_to_string(p).ok().is_some_and(|s| s.trim() == std::process::id().to_string())
        {
            let _ = std::fs::remove_file(p);
        }
    }
}

pub fn claim() -> Claim {
    let p = path();
    if let Some(p) = &p {
        let _ = std::fs::write(p, std::process::id().to_string());
    }
    Claim(p)
}

/// Closes the open window. Returns false when none is open.
pub fn close() -> bool {
    let Some(pid) = running() else { return false };
    // SAFETY: plain kill(2) with an id that `running` checked.
    let ok = unsafe { libc::kill(pid, libc::SIGTERM) } == 0;
    // SIGTERM skips the window's cleanup, so the file goes here.
    if let Some(p) = path() {
        let _ = std::fs::remove_file(p);
    }
    ok
}

/// Opens the timer as a popover, or closes the open window. A tray click and `--popover` call it.
pub fn toggle() {
    if close() {
        return;
    }
    if let Ok(exe) = std::env::current_exe()
        && let Err(e) = std::process::Command::new(exe).arg("--popover").spawn()
    {
        eprintln!("soroi-time: cannot open the window: {e}");
    }
}

/// Opens the timer window, unless one is open already.
pub fn open() {
    if is_open() {
        return;
    }
    if let Ok(exe) = std::env::current_exe()
        && let Err(e) = std::process::Command::new(exe).spawn()
    {
        eprintln!("soroi-time: cannot open the window: {e}");
    }
}
