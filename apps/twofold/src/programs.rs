//! Runs the apps and games of the panes.

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::review::ProgramSpec;

const LAST_WORDS: usize = 4000;

pub struct Program {
    child: Child,
    said: Arc<Mutex<Vec<u8>>>,
}

impl Program {
    pub fn start(spec: &ProgramSpec, display: &str) -> Result<Program, String> {
        let mut command = Command::new("sh");
        command.arg("-c").arg(&spec.run).current_dir(&spec.dir);
        // Without these, some toolkits open their window on the desktop and not in the pane.
        command.env("WAYLAND_DISPLAY", display).env_remove("WAYLAND_SOCKET").env_remove("DISPLAY");
        command.env("XDG_SESSION_TYPE", "wayland").env("SDL_VIDEODRIVER", "wayland").env("SDL_VIDEO_DRIVER", "wayland");
        command.env("GDK_BACKEND", "wayland").env("QT_QPA_PLATFORM", "wayland").envs(spec.env.iter().cloned());
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).process_group(0);
        let mut child = command.spawn().map_err(|e| format!("cannot run it in {}: {e}", spec.dir.display()))?;
        let said = Arc::new(Mutex::new(Vec::new()));
        if let Some(mut errors) = child.stderr.take() {
            let said = said.clone();
            std::thread::spawn(move || {
                let mut part = [0; 1024];
                while let Ok(n @ 1..) = errors.read(&mut part) {
                    let Ok(mut said) = said.lock() else { return };
                    said.extend(&part[..n]);
                    let extra = said.len().saturating_sub(LAST_WORDS);
                    said.drain(..extra);
                }
            });
        }
        Ok(Program { child, said })
    }

    pub fn ended(&mut self) -> Option<ExitStatus> {
        self.child.try_wait().ok().flatten()
    }

    /// The end of what it wrote to its error output.
    pub fn last_words(&self) -> String {
        let said = self.said.lock().map(|s| s.clone()).unwrap_or_default();
        let text = String::from_utf8_lossy(&said).trim().to_string();
        let lines: Vec<&str> = text.lines().collect();
        lines[lines.len().saturating_sub(8)..].join("\n")
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        // The shell and everything it started are one group.
        let group = self.child.id() as libc::pid_t;
        // SAFETY: the group is ours. It keeps its number until the wait at the end.
        unsafe { libc::killpg(group, libc::SIGTERM) };
        for _ in 0..20 {
            if self.ended().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        // SAFETY: as above.
        unsafe { libc::killpg(group, libc::SIGKILL) };
        let _ = self.child.wait();
    }
}
