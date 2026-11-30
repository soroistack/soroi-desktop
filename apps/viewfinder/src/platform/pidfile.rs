//! Pid files in the runtime folder. They let a second `viewfinder` find the recorder or the open overlay.

use std::path::PathBuf;

fn path(name: &str) -> PathBuf {
    super::paths::runtime().join(format!("{name}.pid"))
}

/// The pid in the file, when that process still runs.
pub fn alive(name: &str) -> Option<i32> {
    let pid: i32 = std::fs::read_to_string(path(name))
        .ok()?
        .trim()
        .parse()
        .ok()?;
    // SAFETY: signal 0 only checks that the process exists.
    (pid > 0 && unsafe { libc::kill(pid, 0) } == 0).then_some(pid)
}

pub fn write(name: &str, pid: u32) {
    let _ = std::fs::write(path(name), pid.to_string());
}

pub fn remove(name: &str) {
    let _ = std::fs::remove_file(path(name));
}
