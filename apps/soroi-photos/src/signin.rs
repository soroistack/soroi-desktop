//! Sign-in through the browser. The app listens on a random port of 127.0.0.1 and opens
//! `<server>/desktop`. There the person confirms, Soroi Photos makes an API token
//! and sends the browser back to `http://127.0.0.1:<port>/callback` with it.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::account::Account;


pub enum Event {
    Done(Account),
    Failed(String),
}

pub struct Pending {
    pub url: String,
    cancel: Arc<AtomicBool>,
}

impl Pending {
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel();
    }
}

pub fn open_url(url: &str) {
    let cmd = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    if let Err(e) = std::process::Command::new(cmd).arg(url).spawn() {
        eprintln!("soroi-photos: cannot open {url}: {e}");
    }
}

/// Starts the listener and opens the browser. Events arrive on `tx`.
pub fn start(server: &str, ctx: egui::Context, tx: Sender<Event>) -> Result<Pending, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("Cannot listen for the browser: {e}"))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let state = format!("{:016x}{:016x}", random_u64(), random_u64());
    let server = server.trim_end_matches('/').to_string();
    let url = format!("{server}/desktop?port={port}&state={state}");
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = cancel.clone();
    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(600);
        while !stop.load(Ordering::Relaxed) {
            if Instant::now() > deadline {
                let _ = tx.send(Event::Failed("Sign-in timed out. Try again.".into()));
                break;
            }
            match listener.accept() {
                Ok((stream, _)) => {
                    if let Some(event) = handle(stream, &state, &server) {
                        let _ = tx.send(event);
                        ctx.request_repaint();
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(100)),
                Err(e) => {
                    let _ = tx.send(Event::Failed(e.to_string()));
                    break;
                }
            }
        }
    });
    open_url(&url);
    Ok(Pending { url, cancel })
}

fn page(title: &str, text: &str) -> String {
    format!(
        "<!doctype html><meta charset=utf-8><title>{title}</title>\
         <body style=\"font-family:system-ui,sans-serif;max-width:28rem;margin:6rem auto;padding:0 1rem;color:#26233a\">\
         <h1 style=\"font-weight:500\">{title}</h1><p>{text}</p></body>"
    )
}

fn respond(stream: &mut TcpStream, status: &str, body: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

/// Handles one request. Returns an event only for a callback with the right state.
fn handle(mut stream: TcpStream, state: &str, server: &str) -> Option<Event> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = [0u8; 8192];
    let n = stream.read(&mut buf).ok()?;
    let head = String::from_utf8_lossy(&buf[..n]);
    let target = head.lines().next()?.strip_prefix("GET ")?.split(' ').next()?.to_string();
    let Some(query) = target.strip_prefix("/callback?") else {
        respond(
            &mut stream,
            "404 Not Found",
            &page("Not found", "This address only takes the sign-in callback."),
        );
        return None;
    };
    let get = |key: &str| {
        query
            .split('&')
            .find_map(|kv| kv.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| percent_decode(v)))
    };
    if get("state").as_deref() != Some(state) {
        respond(
            &mut stream,
            "400 Bad Request",
            &page("Sign-in did not match", "Start again from Settings in the Photos app."),
        );
        return None;
    }
    let token = get("token").unwrap_or_default();
    if !token.starts_with("ph_") {
        respond(
            &mut stream,
            "400 Bad Request",
            &page(
                "Sign-in failed",
                "The browser sent no token. Start again from Settings in the Photos app.",
            ),
        );
        return Some(Event::Failed("The browser sent no token.".into()));
    }
    respond(
        &mut stream,
        "200 OK",
        &page("Connected", "Photos backs up your folders to Soroi Photos now. You can close this tab."),
    );
    Some(Event::Done(Account {
        server: server.to_string(),
        token,
        workspace: get("workspace").unwrap_or_default(),
        email: get("email").unwrap_or_default(),
    }))
}

/// Decodes a URLSearchParams value: `+` is a space, `%XX` a byte.
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                let hex = |c: u8| (c as char).to_digit(16);
                match (hex(b[i + 1]), hex(b[i + 2])) {
                    (Some(h), Some(l)) => {
                        out.push((h * 16 + l) as u8);
                        i += 2;
                    }
                    _ => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn random_u64() -> u64 {
    use std::io::Read;
    let mut buf = [0u8; 8];
    if std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut buf)).is_ok() {
        return u64::from_le_bytes(buf);
    }
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_search_params() {
        assert_eq!(percent_decode("Acme+Inc%C3%A4%2B"), "Acme Incä+");
        assert_eq!(percent_decode("50%"), "50%");
    }

    #[test]
    fn callback_needs_the_state() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let send = |path: &str| {
            let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(c, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let (s, _) = listener.accept().unwrap();
            handle(s, "abcdefabcdefabcd", "http://x")
        };
        assert!(send("/callback?state=wrong&token=ph_1").is_none());
        assert!(send("/favicon.ico").is_none());
        match send("/callback?state=abcdefabcdefabcd&token=ph_1&workspace=Acme+Inc&email=a%40b.c") {
            Some(Event::Done(a)) => {
                assert_eq!(a.token, "ph_1");
                assert_eq!(a.workspace, "Acme Inc");
                assert_eq!(a.email, "a@b.c");
            }
            _ => panic!("expected sign-in"),
        }
    }
}

