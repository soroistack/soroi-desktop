//! Runs the apps and games of the panes.

use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::review::ProgramSpec;

const LAST_WORDS: usize = 4000;
const PROGRAM_GRACE: Duration = Duration::from_millis(200);
const SERVER_GRACE: Duration = Duration::from_secs(3);

pub struct Program {
    child: Child,
    said: Arc<Mutex<Vec<u8>>>,
    grace: Duration,
}

fn shell(run: &str, dir: &Path) -> Command {
    let mut command = Command::new("sh");
    command.arg("-c").arg(run).current_dir(dir);
    command
}

impl Program {
    pub fn start(spec: &ProgramSpec, display: &str) -> Result<Program, String> {
        let mut command = shell(&spec.run, &spec.dir);
        // Without these, some toolkits open their window on the desktop and not in the pane.
        command.env("WAYLAND_DISPLAY", display).env_remove("WAYLAND_SOCKET").env_remove("DISPLAY");
        command.env("XDG_SESSION_TYPE", "wayland").env("SDL_VIDEODRIVER", "wayland").env("SDL_VIDEO_DRIVER", "wayland");
        command.env("GDK_BACKEND", "wayland").env("QT_QPA_PLATFORM", "wayland").envs(spec.env.iter().cloned());
        Program::spawn(command, &spec.dir, PROGRAM_GRACE)
    }

    pub fn serve(run: &str, dir: &Path) -> Result<Program, String> {
        Program::spawn(shell(run, dir), dir, SERVER_GRACE)
    }

    fn spawn(mut command: Command, dir: &Path, grace: Duration) -> Result<Program, String> {
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).process_group(0);
        let mut child = command.spawn().map_err(|e| format!("cannot run it in {}: {e}", dir.display()))?;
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
        Ok(Program { child, said, grace })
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
        let since = Instant::now();
        while since.elapsed() < self.grace {
            // SAFETY: signal 0 only asks if the group still has a process.
            if self.ended().is_some() && unsafe { libc::killpg(group, 0) } != 0 {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        // SAFETY: as above.
        unsafe { libc::killpg(group, libc::SIGKILL) };
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_gets_time_to_clean_up() {
        let dir = std::env::temp_dir().join(format!("twofold-serve-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let script = "trap 'sleep 0.5; touch cleaned; exit' TERM; touch up; while :; do sleep 0.05; done";
        std::fs::write(dir.join("start.sh"), script).unwrap();
        let server = Program::serve("sh start.sh; true", &dir).unwrap();
        let since = Instant::now();
        while !dir.join("up").exists() && since.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(server);
        assert!(dir.join("cleaned").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
