//! One popover at a time. `--toggle` closes the running window, or opens a new one.

use std::path::PathBuf;

fn pid_path() -> PathBuf {
    let dir = dirs::runtime_dir().unwrap_or_else(std::env::temp_dir);
    dir.join("dayglass.pid")
}

/// The PID of a running Dayglass window. A stale file, or a PID that now belongs to another program, gives `None`.
pub fn running() -> Option<i32> {
    let pid: i32 = std::fs::read_to_string(pid_path())
        .ok()?
        .trim()
        .parse()
        .ok()?;
    if pid == std::process::id() as i32 {
        return None;
    }
    #[cfg(target_os = "linux")]
    {
        // A reused PID can belong to a short `dayglass --waybar` run, which has no window.
        let cmd = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
        let args: Vec<&[u8]> = cmd.split(|b| *b == 0).collect();
        let is_app = args.first().is_some_and(|a| a.ends_with(b"dayglass"));
        let no_window = args
            .iter()
            .any(|a| matches!(*a, b"--waybar" | b"--remind" | b"--sync" | b"--hyprland"));
        (is_app && !no_window).then_some(pid)
    }
    #[cfg(not(target_os = "linux"))]
    {
        // SAFETY: signal 0 only checks that the process exists.
        (unsafe { libc::kill(pid, 0) } == 0).then_some(pid)
    }
}

/// Closes the running window. Returns false when none runs.
pub fn close_running() -> bool {
    let Some(pid) = running() else { return false };
    // SAFETY: plain kill(2) with a PID that `running` checked.
    let ok = unsafe { libc::kill(pid, libc::SIGTERM) == 0 };
    // SIGTERM ends the window without cleanup, so the file goes here.
    let _ = std::fs::remove_file(pid_path());
    ok
}

/// Takes a lock that only one process can hold. The kernel drops it when the file closes.
fn lock(name: &str) -> Option<std::fs::File> {
    use std::os::fd::AsRawFd;
    let dir = dirs::runtime_dir().unwrap_or_else(std::env::temp_dir);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join(name))
        .ok()?;
    // SAFETY: flock(2) on a descriptor that `file` keeps open.
    let held = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
    held.then_some(file)
}

/// Holds the lock for the life of this process. False when another process holds it,
/// for example one started at login next to one started by hand.
pub fn claim_lock(name: &str) -> bool {
    lock(name).map(std::mem::forget).is_some()
}

/// True when no process holds the lock.
pub fn lock_free(name: &str) -> bool {
    lock(name).is_some()
}

pub fn claim() {
    let _ = std::fs::write(pid_path(), std::process::id().to_string());
}

pub fn release() {
    let p = pid_path();
    if std::fs::read_to_string(&p)
        .ok()
        .is_some_and(|s| s.trim() == std::process::id().to_string())
    {
        let _ = std::fs::remove_file(p);
    }
}
