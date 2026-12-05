use std::os::fd::AsRawFd;
use std::path::PathBuf;
#[cfg(target_os = "macos")]
use std::time::Duration;

use chrono::{DateTime, Local};

use crate::backend::{self, Effect};
use crate::library;
use crate::settings::{Mode, Settings};

/// What should show at `now`, and when that changes.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub image: PathBuf,
    pub next: Option<DateTime<Local>>,
}

pub fn plan(s: &Settings, now: DateTime<Local>) -> Result<Plan, String> {
    if s.mode == Mode::Picture {
        return Ok(Plan {
            image: s.picture.path(),
            next: None,
        });
    }
    if s.set.is_empty() {
        return Err(format!("no set chosen in {}", s.library.display()));
    }
    let set = library::find(&s.library, &s.set)
        .ok_or_else(|| format!("no images in {}", s.library.join(&s.set).display()))?;
    Ok(Plan {
        image: set.images[set.index_at(now, s.every)].path.clone(),
        next: set.next_change(now, s.every),
    })
}

/// Shows the planned image now.
pub fn apply_now(now: DateTime<Local>) -> Result<PathBuf, String> {
    let s = Settings::load();
    let p = plan(&s, now)?;
    backend::apply(&p.image, s.link.as_deref(), Effect::Fade)?;
    Ok(p.image)
}

/// Starts `backdrop --daemon` in its own process group, so it outlives the caller.
#[cfg(not(target_os = "macos"))]
pub fn spawn_daemon() -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("backdrop"));
    std::process::Command::new(exe)
        .arg("--daemon")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .process_group(0)
        .spawn()
        .map(|_| ())
}

fn lock_path() -> PathBuf {
    dirs::runtime_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("backdrop.lock")
}

/// Takes the rotation lock. None when another `backdrop --daemon` holds it.
pub fn take_lock() -> Option<std::fs::File> {
    let f = std::fs::File::create(lock_path()).ok()?;
    let ok = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
    ok.then_some(f)
}

/// True when a `backdrop --daemon` runs for this user.
pub fn daemon_running() -> bool {
    // The lock goes free again when this probe's file closes.
    take_lock().is_none()
}

/// Draws the wallpaper and keeps it in step with the clock.
#[cfg(not(target_os = "macos"))]
pub fn daemon() -> Result<(), String> {
    crate::wall::run()
}

/// Keeps the planned image on screen. It reads the settings on every check, so changes from the
/// app show at once. It checks at least every 30 seconds, which also covers suspend and resume.
#[cfg(target_os = "macos")]
pub fn daemon() -> Result<(), String> {
    let Some(_lock) = take_lock() else {
        eprintln!("backdrop: the rotation already runs");
        return Ok(());
    };
    let mut last_error = String::new();
    loop {
        let now = Local::now();
        let s = Settings::load();
        let wait = match plan(&s, now) {
            Ok(p) => {
                let shown = backend::query();
                let stale = shown.is_empty() || shown.iter().any(|i| *i != p.image);
                if stale && backend::running() {
                    match backend::apply(&p.image, s.link.as_deref(), Effect::Fade) {
                        Ok(()) => last_error.clear(),
                        Err(e) => report(&mut last_error, e),
                    }
                }
                // Wakes one second after the change, so the clock has passed the boundary.
                p.next
                    .and_then(|n| (n - now).to_std().ok())
                    .map(|d| d + Duration::from_secs(1))
                    .unwrap_or(Duration::MAX)
                    .min(Duration::from_secs(30))
            }
            Err(e) => {
                report(&mut last_error, e);
                Duration::from_secs(30)
            }
        };
        std::thread::sleep(wait);
    }
}

/// Prints an error once, not on every check.
#[cfg(target_os = "macos")]
fn report(last: &mut String, e: String) {
    if *last != e {
        eprintln!("backdrop: {e}");
        *last = e;
    }
}
