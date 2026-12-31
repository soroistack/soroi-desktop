use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use latch::password::Password;

const SOCKET: &str = "/run/polkit/agent-helper.socket";
const SETUID_HELPER: &str = "/usr/lib/polkit-1/polkit-agent-helper-1";

#[derive(Debug, PartialEq)]
pub enum Event {
    Prompt(String),
    Info(String),
    Passed,
    Failed(Option<String>),
}

enum Link {
    Socket(UnixStream),
    Setuid(Child),
}

pub struct Session {
    passwords: Sender<Password>,
    link: Link,
}

impl Session {
    pub fn start(user: &str, cookie: &str, send: impl Fn(Event) + Send + 'static) -> io::Result<Session> {
        let (read, mut write, link) = connect(user)?;
        writeln!(write, "{cookie}")?;
        write.flush()?;
        let (passwords, rx) = channel();
        std::thread::spawn(move || talk(read, write, rx, send));
        Ok(Session { passwords, link })
    }

    pub fn answer(&self, password: Password) {
        let _ = self.passwords.send(password);
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        match &mut self.link {
            Link::Socket(s) => {
                let _ = s.shutdown(Shutdown::Both);
            }
            Link::Setuid(child) => {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

type Pipes = (Box<dyn Read + Send>, Box<dyn Write + Send>, Link);

fn connect(user: &str) -> io::Result<Pipes> {
    if let Ok(mut s) = UnixStream::connect(SOCKET) {
        writeln!(s, "{user}")?;
        return Ok((Box::new(s.try_clone()?), Box::new(s.try_clone()?), Link::Socket(s)));
    }
    let mut child = Command::new(SETUID_HELPER).arg(user).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let (stdin, stdout) = (child.stdin.take().expect("piped"), child.stdout.take().expect("piped"));
    Ok((Box::new(stdout), Box::new(stdin), Link::Setuid(child)))
}

fn talk(read: impl Read, mut write: impl Write, passwords: Receiver<Password>, send: impl Fn(Event)) {
    let mut message = None;
    for line in BufReader::new(read).lines() {
        let Ok(line) = line else { break };
        let (kind, text) = line.split_once(' ').unwrap_or((&line, ""));
        let text = unescape(text);
        match kind {
            "PAM_PROMPT_ECHO_OFF" | "PAM_PROMPT_ECHO_ON" => {
                let password = match passwords.try_recv() {
                    Ok(p) => p,
                    Err(TryRecvError::Disconnected) => return,
                    Err(TryRecvError::Empty) => {
                        send(Event::Prompt(text));
                        let Ok(p) = passwords.recv() else { return };
                        p
                    }
                };
                let sent = write.write_all(password.as_str().as_bytes()).and_then(|_| write.write_all(b"\n"));
                if sent.and_then(|_| write.flush()).is_err() {
                    break;
                }
            }
            "PAM_ERROR_MSG" | "PAM_TEXT_INFO" => {
                message = Some(text.clone());
                send(Event::Info(text));
            }
            "SUCCESS" => return send(Event::Passed),
            "FAILURE" => break,
            _ => {}
        }
    }
    send(Event::Failed(message));
}

fn unescape(text: &str) -> String {
    let mut out = Vec::new();
    let mut bytes = text.bytes().peekable();
    while let Some(b) = bytes.next() {
        if b != b'\\' {
            out.push(b);
            continue;
        }
        match bytes.next() {
            Some(d @ b'0'..=b'7') => {
                let mut n = u32::from(d - b'0');
                for _ in 0..2 {
                    let Some(d) = bytes.next_if(|d| (b'0'..=b'7').contains(d)) else { break };
                    n = n * 8 + u32::from(d - b'0');
                }
                out.push(n as u8);
            }
            Some(b'n' | b't' | b'r' | b'b' | b'f' | b'v') => out.push(b' '),
            Some(c) => out.push(c),
            None => {}
        }
    }
    String::from_utf8_lossy(&out).trim().to_string()
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    fn password(text: &str) -> Password {
        let mut p = Password::new();
        p.push(text);
        p
    }

    fn run(script: &'static str, passwords: &[&str]) -> (String, Vec<Event>) {
        let (tx, rx) = channel();
        for p in passwords {
            tx.send(password(p)).unwrap();
        }
        let events = Arc::new(Mutex::new(Vec::new()));
        let seen = events.clone();
        let mut written = Vec::new();
        talk(script.as_bytes(), &mut written, rx, move |e| seen.lock().unwrap().push(e));
        let events = std::mem::take(&mut *events.lock().unwrap());
        (String::from_utf8(written).unwrap(), events)
    }

    #[test]
    fn a_typed_password_answers_the_prompt() {
        let (written, events) = run("PAM_PROMPT_ECHO_OFF Password: \nSUCCESS\n", &["hõbe"]);
        assert_eq!(written, "hõbe\n");
        assert_eq!(events, [Event::Passed]);
    }

    #[test]
    fn a_failure_carries_the_last_message() {
        let script = "PAM_PROMPT_ECHO_OFF Password: \nPAM_ERROR_MSG Konto on lukus \\303\\265htuni\\n\nFAILURE\n";
        let (_, events) = run(script, &["x"]);
        let text = "Konto on lukus õhtuni".to_string();
        assert_eq!(events, [Event::Info(text.clone()), Event::Failed(Some(text))]);
    }

    #[test]
    fn a_helper_that_dies_is_a_failure() {
        assert_eq!(run("", &[]).1, [Event::Failed(None)]);
    }
}
