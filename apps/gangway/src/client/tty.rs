//! The local terminal: raw mode, its size, and questions to the person at it.

use std::fs::File;
use std::io::{BufRead, BufReader, Write};
use std::os::fd::AsRawFd;

/// Questions the client asks while it connects. Tests answer them from a script.
pub trait Ask: Send + Sync {
    fn confirm(&self, question: &str) -> bool;
    /// A line typed without echo, for passwords and passphrases.
    fn secret(&self, prompt: &str) -> Option<String>;
    fn text(&self, prompt: &str) -> Option<String>;
    fn say(&self, line: &str);
}

/// Asks on /dev/tty, like ssh, so piped stdin stays data.
pub struct Terminal;

fn open_tty() -> Option<File> {
    std::fs::OpenOptions::new().read(true).write(true).open("/dev/tty").ok()
}

fn read_line(tty: &File, echo: bool) -> Option<String> {
    let fd = tty.as_raw_fd();
    // SAFETY: termios is plain data. tcgetattr fills it, tcsetattr reads it.
    let old = unsafe {
        let mut t: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(fd, &mut t) != 0 {
            return None;
        }
        t
    };
    if !echo {
        let mut quiet = old;
        quiet.c_lflag &= !libc::ECHO;
        quiet.c_lflag |= libc::ECHONL;
        // SAFETY: as above.
        unsafe { libc::tcsetattr(fd, libc::TCSANOW, &quiet) };
    }
    let mut line = String::new();
    let n = BufReader::new(tty).read_line(&mut line);
    if !echo {
        // SAFETY: as above.
        unsafe { libc::tcsetattr(fd, libc::TCSANOW, &old) };
    }
    match n {
        Ok(0) | Err(_) => None,
        Ok(_) => Some(line.trim_end_matches(['\r', '\n']).to_string()),
    }
}

impl Ask for Terminal {
    fn confirm(&self, question: &str) -> bool {
        loop {
            match self.text(&format!("{question} (yes/no) ")).map(|a| a.trim().to_lowercase()).as_deref() {
                Some("yes" | "y") => return true,
                Some("no" | "n") | None => return false,
                _ => self.say("Please type yes or no."),
            }
        }
    }

    fn secret(&self, prompt: &str) -> Option<String> {
        let mut tty = open_tty()?;
        let _ = write!(tty, "{prompt}");
        let _ = tty.flush();
        read_line(&tty, false)
    }

    fn text(&self, prompt: &str) -> Option<String> {
        let mut tty = open_tty()?;
        let _ = write!(tty, "{prompt}");
        let _ = tty.flush();
        read_line(&tty, true)
    }

    fn say(&self, line: &str) {
        eprintln!("{line}");
    }
}

pub fn is_tty(fd: i32) -> bool {
    // SAFETY: isatty only reads the descriptor number.
    unsafe { libc::isatty(fd) == 1 }
}

/// Columns and rows of the terminal on stdout, or 80 by 24.
pub fn size() -> (u32, u32) {
    // SAFETY: winsize is plain data that the ioctl fills.
    unsafe {
        let mut w: libc::winsize = std::mem::zeroed();
        if libc::ioctl(1, libc::TIOCGWINSZ, &mut w) == 0 && w.ws_col > 0 {
            return (w.ws_col as u32, w.ws_row as u32);
        }
    }
    (80, 24)
}

/// Puts stdin in raw mode while it lives, so keys go to the remote shell as typed.
pub struct Raw {
    old: libc::termios,
}

impl Raw {
    pub fn enter() -> Option<Raw> {
        // SAFETY: termios is plain data. tcgetattr fills it, cfmakeraw and tcsetattr read it.
        unsafe {
            let mut t: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(0, &mut t) != 0 {
                return None;
            }
            let old = t;
            libc::cfmakeraw(&mut t);
            libc::tcsetattr(0, libc::TCSANOW, &t);
            Some(Raw { old })
        }
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        // SAFETY: restores the settings read in `enter`.
        unsafe { libc::tcsetattr(0, libc::TCSANOW, &self.old) };
    }
}

/// Finds `~.` at the start of a line, the ssh way to drop a stuck connection.
/// `~~` sends one `~`.
#[derive(Default)]
pub struct Escape {
    mid_line: bool,
    tilde: bool,
}

impl Escape {
    /// The bytes to send, and whether to disconnect.
    pub fn feed(&mut self, input: &[u8]) -> (Vec<u8>, bool) {
        let mut out = Vec::with_capacity(input.len());
        for &b in input {
            if self.tilde {
                self.tilde = false;
                match b {
                    b'.' => return (out, true),
                    b'~' => out.push(b'~'),
                    _ => out.extend([b'~', b]),
                }
                self.mid_line = !matches!(b, b'\r' | b'\n');
                continue;
            }
            if b == b'~' && !self.mid_line {
                self.tilde = true;
                continue;
            }
            out.push(b);
            self.mid_line = !matches!(b, b'\r' | b'\n');
        }
        (out, false)
    }
}

#[cfg(test)]
mod tests {
    use super::Escape;

    #[test]
    fn escapes() {
        let mut e = Escape::default();
        assert_eq!(e.feed(b"ls ~/x\r"), (b"ls ~/x\r".to_vec(), false));
        assert_eq!(e.feed(b"~"), (Vec::new(), false));
        assert_eq!(e.feed(b"~a\r"), (b"~a\r".to_vec(), false));
        assert_eq!(e.feed(b"~b"), (b"~b".to_vec(), false));
        assert_eq!(e.feed(b"\r~."), (b"\r".to_vec(), true));
    }
}
