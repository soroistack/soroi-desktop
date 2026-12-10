//! One window and one tray at a time. Each writes its process id to a file in the runtime folder.
//! The tray opens a new window only when no live process holds the window's file.

use std::path::PathBuf;

#[derive(Clone, Copy)]
pub enum Kind {
    Window,
    Tray,
}

fn path(kind: Kind) -> Option<PathBuf> {
    let name = match kind {
        Kind::Window => "soroi-photos-window.pid",
        Kind::Tray => "soroi-photos-tray.pid",
    };
    Some(dirs::runtime_dir().or_else(dirs::cache_dir)?.join(name))
}

pub fn is_running(kind: Kind) -> bool {
    let Some(pid) = path(kind).and_then(|p| std::fs::read_to_string(p).ok()).and_then(|s| s.trim().parse::<i32>().ok())
    else {
        return false;
    };
    // SAFETY: signal 0 only checks that the process exists. It sends nothing.
    pid > 0 && pid != std::process::id() as i32 && unsafe { libc::kill(pid, 0) } == 0
}

pub struct Claim(Option<PathBuf>);

impl Drop for Claim {
    fn drop(&mut self) {
        if let Some(p) = &self.0 {
            let _ = std::fs::remove_file(p);
        }
    }
}

pub fn claim(kind: Kind) -> Claim {
    let p = path(kind);
    if let Some(p) = &p {
        let _ = std::fs::write(p, std::process::id().to_string());
    }
    Claim(p)
}

fn spawn(args: &[&str]) {
    use std::os::unix::process::CommandExt;
    // Its own process group: a terminal that closes does not take the tray with it.
    if let Ok(exe) = std::env::current_exe()
        && let Err(e) = std::process::Command::new(exe).args(args).process_group(0).spawn()
    {
        eprintln!("soroi-photos: cannot start {}: {e}", exe_label(args));
    }
}

fn exe_label(args: &[&str]) -> &'static str {
    if args.is_empty() { "the window" } else { "the tray" }
}

/// Opens the window, unless one is open already.
pub fn open_window() {
    if !is_running(Kind::Window) {
        spawn(&[]);
    }
}

/// Starts the tray, which runs the sync, unless it runs already. Through systemd when it keeps the tray running.
pub fn start_tray() {
    if !is_running(Kind::Tray) && !crate::autostart::start_service() {
        spawn(&["--tray"]);
    }
}
