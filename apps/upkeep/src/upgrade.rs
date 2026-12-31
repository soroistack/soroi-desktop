//! Runs a job: the upgrade, an install, an update or a removal. Jobs run in the background with default answers.
//! The terminal stays for people who want to answer pacman's questions themselves.
#![cfg_attr(target_os = "macos", allow(dead_code, unused_imports))]

use std::process::Command;
use std::sync::mpsc::{self, Receiver};

use eframe::egui;


pub struct Terminal {
    pub name: String,
    /// The terminal and its arguments, up to the command.
    argv: Vec<String>,
}

/// macOS: every Homebrew job runs in the background, so Upkeep opens no terminal.
#[cfg(target_os = "macos")]
pub fn find() -> Option<Terminal> {
    None
}

#[cfg(not(target_os = "macos"))]
pub fn find() -> Option<Terminal> {
    let t = soroi_desktop_terminal::find()?;
    let name = t.name().to_string();
    // Without --wait, gnome-terminal returns at once and the check runs too early.
    let extra: &[&str] = match name.as_str() {
        "kitty" | "foot" | "alacritty" => &["--title", "Upkeep"],
        "gnome-terminal" => &["--wait"],
        "xfce4-terminal" => &["--disable-server"],
        _ => &[],
    };
    let mut argv = t.open();
    argv.extend(extra.iter().map(|s| s.to_string()));
    argv.extend(t.flag);
    Some(Terminal { name, argv })
}

/// The shell script the terminal runs. It keeps the window open so the person can read the result.
/// `what` names the job in the last line, like `Install`.
pub fn script(cmd: &str, what: &str) -> String {
    format!(
        "{cmd}; s=$?; echo; if [ $s -eq 0 ]; then echo '{what} finished.'; else echo \"{what} stopped (exit code $s).\"; fi; \
         printf 'Press Enter to close this window. '; read _; exit $s"
    )
}

/// Opens the terminal with `cmd`. The receiver gets the exit code when the window closes.
pub fn run(term: &Terminal, cmd: &str, what: &str, ctx: egui::Context) -> Result<Receiver<Option<i32>>, String> {
    let mut c = Command::new(&term.argv[0]);
    c.args(&term.argv[1..]).arg("sh").arg("-c").arg(script(cmd, what));
    let mut child = c.spawn().map_err(|e| format!("cannot open {}: {e}", term.name))?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let code = child.wait().ok().and_then(|s| s.code());
        let _ = tx.send(code);
        ctx.request_repaint();
    });
    Ok(rx)
}

/// Opens a web page in the default browser.
pub fn open_url(url: &str) -> Result<(), String> {
    let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    Command::new(opener).arg(url).spawn().map(|_| ()).map_err(|e| format!("cannot run {opener}: {e}"))
}

pub enum Out {
    Line(String),
    /// A state of one of pacman's download bars. It redraws in place, so it is no log line.
    Bar(crate::progress::Bar),
    Done(Option<i32>),
}

/// Runs `cmd` in the background and sends each output line. `env` puts Upkeep's `sudo` first on PATH,
/// so root steps ask for the password in the window. Returns the shell's process id too.
/// With `tty`, the output goes to a pseudo terminal, so pacman draws its download bars. Linux only.
pub fn run_background(cmd: &str, env: Vec<(String, String)>, tty: bool, ctx: egui::Context) -> Result<(Receiver<Out>, u32), String> {
    use std::io::Read;
    use std::process::Stdio;
    let pty = if tty && cfg!(target_os = "linux") { open_pty().ok() } else { None };
    let mut command = Command::new("sh");
    command.arg("-c").arg(format!("exec 2>&1; {cmd}")).stdin(Stdio::null()).env("LC_ALL", "C").envs(mac_env()).envs(env);
    let (mut out, mut child): (Box<dyn Read + Send>, _) = match pty {
        Some((master, slave)) => {
            let child = command.stdout(Stdio::from(slave)).spawn().map_err(|e| format!("cannot run sh: {e}"))?;
            (Box::new(master), child)
        }
        None => {
            let mut child = command.stdout(Stdio::piped()).spawn().map_err(|e| format!("cannot run sh: {e}"))?;
            (Box::new(child.stdout.take().ok_or("no output pipe")?), child)
        }
    };
    // The parent's copy of the terminal's other end must close, or the reader never sees the end.
    drop(command);
    let pid = child.id();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut split = Splitter::default();
        let mut buf = [0u8; 16 * 1024];
        // A pseudo terminal reports an error, not 0 bytes, when the job closes it.
        while let Ok(n @ 1..) = out.read(&mut buf) {
            for o in split.feed(&buf[..n]) {
                let _ = tx.send(o);
            }
            ctx.request_repaint();
        }
        for o in split.finish() {
            let _ = tx.send(o);
        }
        let code = child.wait().ok().and_then(|s| s.code());
        let _ = tx.send(Out::Done(code));
        ctx.request_repaint();
    });
    Ok((rx, pid))
}

/// A pseudo terminal so wide that pacman never wraps a line. Both ends close on exec.
#[cfg(target_os = "linux")]
fn open_pty() -> std::io::Result<(std::fs::File, std::os::fd::OwnedFd)> {
    use std::os::fd::{FromRawFd, OwnedFd};
    let (mut m, mut s) = (0, 0);
    let ws = libc::winsize { ws_row: 50, ws_col: 1000, ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: openpty writes two new file descriptors into m and s. Nothing else owns them.
    let r = unsafe { libc::openpty(&mut m, &mut s, std::ptr::null_mut(), std::ptr::null(), &ws) };
    if r != 0 {
        return Err(std::io::Error::last_os_error());
    }
    // SAFETY: m and s are open descriptors from openpty, owned here only.
    let (master, slave) = unsafe { (std::fs::File::from_raw_fd(m), OwnedFd::from_raw_fd(s)) };
    for fd in [m, s] {
        // SAFETY: fd is open. FD_CLOEXEC keeps it out of the job's other processes.
        unsafe { libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) };
    }
    Ok((master, slave))
}

#[cfg(not(target_os = "linux"))]
fn open_pty() -> std::io::Result<(std::fs::File, std::os::fd::OwnedFd)> {
    Err(std::io::Error::other("no pseudo terminal here"))
}

/// Cuts the job's output into log lines and download bars. A line can redraw itself with `\r`, and pacman
/// moves the cursor up to redraw several bars. Only a line's last state becomes a log line.
#[derive(Default)]
struct Splitter {
    seg: Vec<u8>,
    last: String,
    /// Inside an escape sequence: the bytes after ESC.
    esc: Option<Vec<u8>>,
    /// Files whose finished bar went to the log already.
    logged: std::collections::HashSet<String>,
    /// The file of makepkg's last `-> Downloading` line. curl's meter for it follows.
    source: Option<String>,
    step: String,
}

impl Splitter {
    fn feed(&mut self, bytes: &[u8]) -> Vec<Out> {
        let mut out = Vec::new();
        for &b in bytes {
            if let Some(e) = &mut self.esc {
                e.push(b);
                let done = match e.as_slice() {
                    [b'['] => false,
                    [_] => true,
                    [b'[', .., f] => (0x40..=0x7e).contains(f),
                    _ => true,
                };
                if done {
                    // Cursor moves and line erases end a bar. Colors do not end anything.
                    let moves = e.len() > 1 && matches!(e.last(), Some(b'A'..=b'H' | b'J' | b'K' | b'f'));
                    self.esc = None;
                    if moves {
                        self.cut(false, &mut out);
                    }
                }
                continue;
            }
            match b {
                0x1b => self.esc = Some(Vec::new()),
                b'\n' => self.cut(true, &mut out),
                b'\r' => self.cut(false, &mut out),
                _ => self.seg.push(b),
            }
        }
        if let Some(file) = &self.source
            && let Some(bar) = crate::progress::parse_curl(&String::from_utf8_lossy(&self.seg), file)
        {
            out.push(Out::Bar(bar));
        }
        out
    }

    fn finish(&mut self) -> Vec<Out> {
        let mut out = Vec::new();
        self.cut(true, &mut out);
        out
    }

    fn cut(&mut self, newline: bool, out: &mut Vec<Out>) {
        let s = String::from_utf8_lossy(&self.seg).trim_end().to_string();
        self.seg.clear();
        if let Some(file) = s.trim().strip_prefix("-> Downloading ") {
            self.source = Some(file.trim_end_matches("...").to_string());
        }
        let bar = match &self.source {
            Some(file) => crate::progress::parse_curl(&s, file),
            None => None,
        };
        if let Some(bar) = bar.or_else(|| crate::progress::parse_bar(&s)) {
            if bar.pct == 100 && bar.of.is_none() && self.logged.insert(bar.name.clone()) {
                out.push(Out::Line(format!(" {} downloaded, {}", bar.name, crate::format::size(bar.done))));
            }
            out.push(Out::Bar(bar));
        } else if let Some(step) = crate::progress::before_meter(&s) {
            if step != self.step {
                self.step = step.to_string();
                out.push(Out::Line(self.step.clone()));
            }
        } else if !s.trim().is_empty() {
            self.last = s;
        }
        if newline && !self.last.is_empty() {
            out.push(Out::Line(std::mem::take(&mut self.last)));
        }
    }
}

/// macOS: an app started from Finder or the Dock gets a short PATH without Homebrew's folder,
/// and Homebrew must not update its lists in the middle of a job. Linux keeps its environment.
fn mac_env() -> Vec<(String, String)> {
    if !cfg!(target_os = "macos") {
        return Vec::new();
    }
    let path = std::env::var("PATH").unwrap_or_default();
    let mut dirs = vec!["/opt/homebrew/bin", "/usr/local/bin"];
    dirs.extend(path.split(':').filter(|d| !d.is_empty()));
    dirs.dedup();
    let mut env = vec![("PATH".to_string(), dirs.join(":"))];
    env.extend(crate::check::brew::ENV.iter().map(|(k, v)| (k.to_string(), v.to_string())));
    env
}

/// pkexec exits 126 when the person closes the password dialog, and 127 when polkit refuses.
pub fn auth_failed(code: Option<i32>) -> bool {
    matches!(code, Some(126 | 127))
}

/// pkexec prints one of these when no polkit agent runs, so no password dialog can open.
/// yay and paru then exit 1, so the exit code alone does not tell.
pub fn no_agent(lines: &[String]) -> bool {
    lines.iter().any(|l| {
        l.contains("No authentication agent found") || l.contains("Error creating textual authentication agent")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_missing_polkit_agent() {
        let tty = "Error creating textual authentication agent: Error opening current controlling terminal";
        assert!(no_agent(&["==> Finished making: x".into(), tty.into()]));
        assert!(!no_agent(&["error: failed to commit transaction".into()]));
    }

    fn lines(out: Vec<Out>) -> Vec<String> {
        out.into_iter().filter_map(|o| if let Out::Line(l) = o { Some(l) } else { None }).collect()
    }

    #[test]
    fn strips_colors() {
        let mut s = Splitter::default();
        assert_eq!(lines(s.feed(b"\x1b[1;32m::\x1b[0m Synchronizing\r\n")), [":: Synchronizing"]);
    }

    #[test]
    fn keeps_the_last_state_of_a_line() {
        let mut s = Splitter::default();
        let mut got = lines(s.feed(b"Cloning 10%\rCloning 50%\rCloning 100%\r\n  indented\n"));
        got.extend(lines(s.finish()));
        assert_eq!(got, ["Cloning 100%", "  indented"]);
    }

    #[test]
    fn splits_redrawn_bars() {
        let mut s = Splitter::default();
        let bars = b" a-1-1-x86_64  1.0 MiB  1.0 MiB/s 00:01 [##--]  50%\n Total ( 0/2)  1.0 MiB  1.0 MiB/s 00:03 [#---]  25%\x1b[1A\x1b[K\r a-1-1-x86_64  2.0 MiB  1.0 MiB/s 00:00 [####] 100%\r\n";
        let out = s.feed(bars);
        let names: Vec<(String, u8)> = out.iter().filter_map(|o| if let Out::Bar(b) = o { Some((b.name.clone(), b.pct)) } else { None }).collect();
        assert_eq!(names, [("a-1-1-x86_64".to_string(), 50), ("Total ( 0/2)".to_string(), 25), ("a-1-1-x86_64".to_string(), 100)]);
        assert_eq!(lines(out), [" a-1-1-x86_64 downloaded, 2.0 MiB"]);
        assert!(lines(s.finish()).is_empty());
    }

    #[test]
    fn curl_states_come_at_once() {
        let mut s = Splitter::default();
        s.feed(b"  -> Downloading nib.tar.gz...\r\n");
        let out = s.feed(b"\r 71  8.02M  71  5.75M   0      0  5.69M      0   00:01   00:01              5.69M");
        assert!(matches!(out.as_slice(), [Out::Bar(b)] if b.pct == 71));
    }

    #[test]
    fn install_steps_come_without_their_bars() {
        let mut s = Splitter::default();
        let out = s.feed(b"(1/2) installing glib2   [----]   0%\r(1/2) installing glib2   [##--]  50%\r(1/2) installing glib2   [####] 100%\r\r\n(2/2) installing lsof   [----]   0%\r");
        assert_eq!(lines(out), ["(1/2) installing glib2", "(2/2) installing lsof"]);
    }

    /// makepkg's own output, from a pseudo terminal, with curl 8.23's meter.
    #[test]
    fn reads_curl_under_makepkg() {
        let mut s = Splitter::default();
        let raw = b"\x1b[1m\x1b[34m  ->\x1b[0m\x1b[1m Downloading headroom-0.5.1-x86_64.tar.gz...\x1b[0m\r\n  % Total    % Received % Xferd  Average Speed  Time    Time    Time   Current\r\n                                 Dload  Upload  Total   Spent   Left   Speed\r\n\r  0      0   0      0   0      0      0      0                              0\r 41  6.03M  41  2.49M   0      0  2.40M      0   00:02   00:01   00:01   2.45M\r100  6.03M 100  6.03M   0      0  4.89M      0   00:01   00:01              0\r\n";
        let out = s.feed(raw);
        let bars: Vec<(String, u8, u64)> = out.iter().filter_map(|o| if let Out::Bar(b) = o { Some((b.name.clone(), b.pct, b.rate)) } else { None }).collect();
        let file = "headroom-0.5.1-x86_64.tar.gz".to_string();
        let mib = |x: f64| (x * 1024.0 * 1024.0) as u64;
        assert_eq!(bars, [(file.clone(), 0, 0), (file.clone(), 41, mib(2.45)), (file.clone(), 100, mib(4.89))]);
        assert!(lines(out).contains(&" headroom-0.5.1-x86_64.tar.gz downloaded, 6.0 MiB".to_string()));
    }
}
