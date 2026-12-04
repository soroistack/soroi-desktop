//! One timer window at a time. The window writes its process id to a file in the runtime folder,
//! and the tray opens a new window only when no live process holds it.

use std::path::PathBuf;

fn path() -> Option<PathBuf> {
    Some(dirs::runtime_dir().or_else(dirs::cache_dir)?.join("soroi-time-window.pid"))
}

pub fn is_open() -> bool {
    let Some(pid) = path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| s.trim().parse::<i32>().ok()) else {
        return false;
    };
    // SAFETY: signal 0 only checks that the process exists. It sends nothing.
    pid > 0 && unsafe { libc::kill(pid, 0) } == 0
}

pub struct Claim(Option<PathBuf>);

impl Drop for Claim {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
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
