//! Sign-in with PKCE, the flow for apps that cannot keep a secret. The browser asks the person, then sends
//! them back to 127.0.0.1 with a code, and the app trades the code for a token.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use eframe::egui;
use sha2::{Digest, Sha256};

use crate::api::{self, Token, encode};

/// The address the person adds to their Spotify app. It has to match exactly.
pub const REDIRECT: &str = "http://127.0.0.1:47615/callback";
const ADDRESS: &str = "127.0.0.1:47615";
pub const DASHBOARD: &str = "https://developer.spotify.com/dashboard";
const SCOPES: &str = "user-read-playback-state user-modify-playback-state playlist-read-private \
playlist-read-collaborative user-library-read user-library-modify user-read-recently-played user-top-read";
/// Only for a person who lets Jukebox take songs out of playlists.
const EDIT: &str = " playlist-modify-public playlist-modify-private";

pub type Outcome = Result<Token, String>;

/// A sign-in that waits for the browser. Dropping it stops the wait.
pub struct Pending {
    pub url: String,
    cancel: Arc<AtomicBool>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

pub fn open_url(url: &str) {
    let cmd = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    if let Err(e) = std::process::Command::new(cmd).arg(url).spawn() {
        eprintln!("jukebox: cannot open {url}: {e}");
    }
}

fn random() -> Result<String, String> {
    let mut buf = [0u8; 48];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut buf)).map_err(|e| e.to_string())?;
    Ok(base64url(&buf))
}

fn base64url(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            out.push(ABC[(n >> (18 - 6 * i)) as usize & 63] as char);
        }
    }
    out
}

fn challenge(verifier: &str) -> String {
    base64url(&Sha256::digest(verifier.as_bytes()))
}

/// Starts the listener and opens the browser. The token arrives on `tx`. With `edit`, it may change playlists.
pub fn start(client_id: &str, edit: bool, ctx: egui::Context, tx: Sender<Outcome>) -> Result<Pending, String> {
    // A sign-in that was just cancelled needs a moment to let go of the port.
    let listener = (0..5)
        .find_map(|_| {
            TcpListener::bind(ADDRESS).ok().or_else(|| {
                std::thread::sleep(Duration::from_millis(50));
                None
            })
        })
        .ok_or(format!("another program uses {ADDRESS}"))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let (verifier, state) = (random()?, random()?);
    let url = format!(
        "https://accounts.spotify.com/authorize?response_type=code&client_id={}&redirect_uri={}&scope={}&state={state}\
         &code_challenge_method=S256&code_challenge={}",
        encode(client_id),
        encode(REDIRECT),
        encode(&format!("{SCOPES}{}", if edit { EDIT } else { "" })),
        challenge(&verifier),
    );
    let cancel = Arc::new(AtomicBool::new(false));
    let stop = cancel.clone();
    let id = client_id.to_string();
    std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(600);
        while !stop.load(Ordering::Relaxed) {
            let outcome = match listener.accept() {
                Ok((stream, _)) => handle(stream, &state).map(|code| {
                    code.and_then(|c| {
                        api::token(&[
                            ("grant_type", "authorization_code"),
                            ("code", &c),
                            ("redirect_uri", REDIRECT),
                            ("client_id", &id),
                            ("code_verifier", &verifier),
                        ])
                        .map_err(|e| e.to_string())
                    })
                }),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(100));
                    (Instant::now() > deadline).then(|| Err("the sign-in timed out".to_string()))
                }
                Err(e) => Some(Err(e.to_string())),
            };
            if let Some(o) = outcome {
                let _ = tx.send(o);
                ctx.request_repaint();
                return;
            }
        }
    });
    open_url(&url);
    Ok(Pending { url, cancel })
}

fn respond(stream: &mut TcpStream, status: &str, title: &str, text: &str) {
    let body = format!(
        "<!doctype html><meta charset=utf-8><title>{title}</title>\
         <body style=\"font-family:system-ui,sans-serif;max-width:28rem;margin:6rem auto;padding:0 1rem;color:#26233a\">\
         <h1 style=\"font-weight:500\">{title}</h1><p>{text}</p></body>"
    );
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

/// Handles one request. Returns the code, or why there is none, only for a callback with the right state.
fn handle(mut stream: TcpStream, state: &str) -> Option<Result<String, String>> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = [0u8; 8192];
    let n = stream.read(&mut buf).ok()?;
    let head = String::from_utf8_lossy(&buf[..n]);
    let target = head.lines().next()?.strip_prefix("GET ")?.split(' ').next()?.to_string();
    let Some(query) = target.strip_prefix("/callback?") else {
        respond(&mut stream, "404 Not Found", "Not found", "This address only takes the sign-in callback.");
        return None;
    };
    // The code, the state and the error names have only URL-safe characters.
    let get = |key: &str| query.split('&').find_map(|kv| kv.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v));
    if get("state") != Some(state) {
        respond(&mut stream, "400 Bad Request", "Sign-in did not match", "Start again in Jukebox.");
        return None;
    }
    if let Some(code) = get("code") {
        respond(&mut stream, "200 OK", "Connected", "Jukebox has your permission. You can close this tab.");
        return Some(Ok(code.to_string()));
    }
    respond(&mut stream, "200 OK", "Not connected", "Spotify gave no permission. Start again in Jukebox.");
    Some(Err(match get("error") {
        Some("access_denied") => "you did not give permission".into(),
        e => e.unwrap_or("Spotify sent no code").to_string(),
    }))
}

// The refresh token on disk. Only the user can read it.

fn path() -> Option<PathBuf> {
    Some(dirs::data_local_dir()?.join("jukebox").join("token"))
}

pub fn load() -> Option<String> {
    let t = std::fs::read_to_string(path()?).ok()?.trim().to_string();
    (!t.is_empty()).then_some(t)
}

pub fn save(refresh: &str) {
    let write = || -> std::io::Result<()> {
        let p = path().ok_or(std::io::ErrorKind::NotFound)?;
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        opts.open(p)?.write_all(refresh.as_bytes())
    };
    if let Err(e) = write() {
        eprintln!("jukebox: cannot save the sign-in: {e}");
        soroi_desktop_report::capture(&e);
    }
}

pub fn forget() {
    if let Some(p) = path() {
        let _ = std::fs::remove_file(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn challenge_matches_the_rfc() {
        // RFC 7636, appendix B.
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn callback_needs_the_state() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let send = |path: &str| {
            let mut c = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
            write!(c, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            handle(listener.accept().unwrap().0, "right")
        };
        assert_eq!(send("/callback?code=stolen&state=wrong"), None);
        assert_eq!(send("/favicon.ico"), None);
        assert_eq!(send("/callback?code=abc&state=right"), Some(Ok("abc".into())));
        assert!(matches!(send("/callback?error=access_denied&state=right"), Some(Err(_))));
    }
}
