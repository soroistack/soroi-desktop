//! Sign-in through the browser. The app listens on a random port of 127.0.0.1 and opens
//! `<server>/desktop`. There the person confirms, the web app makes an API token and sends the
//! browser back to `http://127.0.0.1:<port>/callback` with a one-time code. The app swaps the code
//! and its PKCE verifier for the token, so the token never gets into the browser history.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use eframe::egui;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::account::Account;

/// What the person reads when a sign-out does not reach the server.
pub const NOT_SIGNED_OUT: &str =
    "Soroi did not answer. To finish the sign-out, revoke Photos desktop on the Security page of your Soroi account.";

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
    let verifier: String = (0..4).map(|_| format!("{:016x}", random_u64())).collect();
    let server = server.trim_end_matches('/').to_string();
    let url = format!("{server}/desktop?port={port}&state={state}&challenge={}", challenge(&verifier));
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
                    if let Some(event) = handle(stream, &state, &verifier, &server) {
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

fn challenge(verifier: &str) -> String {
    BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(verifier))
}

fn agent(timeout: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(timeout)))
        .http_status_as_error(false)
        .build()
        .new_agent()
}

/// Deletes the token on the server. True when it is gone.
fn revoke(a: &Account) -> bool {
    let sent = agent(5)
        .post(format!("{}/api/mobile/sign-out", a.server))
        .header("Authorization", format!("Bearer {}", a.token))
        .send_empty();
    sent.is_ok_and(|r| matches!(r.status().as_u16(), 200 | 401))
}

/// Ends the sign-in on the server too. The token is no longer on this computer, so it tries only
/// now. False when the server did not end it.
pub fn sign_out(a: Account, ctx: egui::Context) -> JoinHandle<bool> {
    std::thread::spawn(move || {
        let gone = revoke(&a) || revoke(&a);
        ctx.request_repaint_after(Duration::from_millis(100));
        gone
    })
}

/// True once, when a sign-out ended without an answer from the server.
pub fn sign_out_failed(signing_out: &mut Option<JoinHandle<bool>>) -> bool {
    signing_out.take_if(|t| t.is_finished()).is_some_and(|t| !t.join().unwrap_or(false))
}

/// Swaps the one-time code for the account.
fn exchange(server: &str, code: &str, verifier: &str) -> Result<Account, String> {
    let mut resp = agent(30)
        .post(format!("{server}/api/mobile/token"))
        .header("Content-Type", "application/json")
        .send(json!({ "code": code, "verifier": verifier }).to_string())
        .map_err(|_| "Soroi did not answer. Try again.")?;
    let text = resp.body_mut().read_to_string().map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&text).unwrap_or_default();
    let get = |key: &str| v[key].as_str().unwrap_or_default().to_string();
    let token = get("token");
    if !token.starts_with("ph_") {
        return Err(v["error"].as_str().unwrap_or("The sign-in did not finish. Try again.").to_string());
    }
    Ok(Account {
        server: server.to_string(),
        token,
        workspace: get("workspace"),
        email: get("email"),
    })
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
fn handle(mut stream: TcpStream, state: &str, verifier: &str, server: &str) -> Option<Event> {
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
    match exchange(server, &get("code").unwrap_or_default(), verifier) {
        Ok(account) => {
            respond(
                &mut stream,
                "200 OK",
                &page(
                    "Connected",
                    "Photos backs up your folders to Soroi Photos now. You can close this tab.",
                ),
            );
            Some(Event::Done(account))
        }
        Err(e) => {
            respond(
                &mut stream,
                "400 Bad Request",
                &page("Sign-in failed", "Start again from Settings in the Photos app."),
            );
            Some(Event::Failed(e))
        }
    }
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
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos()),
    );
    h.finish()
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::Receiver;

    use super::*;

    #[test]
    fn decodes_search_params() {
        assert_eq!(percent_decode("Acme+Inc%C3%A4%2B"), "Acme Incä+");
        assert_eq!(percent_decode("50%"), "50%");
    }

    /// A server that gives one answer. Gives its address and the request it gets.
    fn serve(status: &str, answer: &str, end: &'static str) -> (String, Receiver<String>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.local_addr().unwrap());
        let answer = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
            answer.len()
        );
        let (tx, got) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (mut s, _) = server.accept().unwrap();
            let (mut request, mut buf) = (String::new(), [0u8; 4096]);
            while !request.ends_with(end) {
                let n = s.read(&mut buf).unwrap();
                request.push_str(&String::from_utf8_lossy(&buf[..n]));
            }
            tx.send(request).unwrap();
            s.write_all(answer.as_bytes()).unwrap();
        });
        (base, got)
    }

    /// Calls the app like the browser does, with a server that answers the exchange with `answer`.
    /// Gives the event and the request the server got.
    fn callback(path: &str, answer: &str) -> (Option<Event>, String) {
        let (base, got) = serve("200 OK", answer, "}");
        let app = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut browser = TcpStream::connect(app.local_addr().unwrap()).unwrap();
        write!(browser, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let event = handle(app.accept().unwrap().0, "abcdefabcdefabcd", "v3rifier", &base);
        (event, got.try_recv().unwrap_or_default())
    }

    #[test]
    fn callback_needs_the_state() {
        for path in ["/callback?state=wrong&code=one-time", "/callback?code=one-time", "/favicon.ico"] {
            let (event, request) = callback(path, "{}");
            assert!(event.is_none() && request.is_empty(), "{path}");
        }
    }

    #[test]
    fn a_code_becomes_the_account() {
        let answer = r#"{"token":"ph_1","email":"a@b.c","workspace":"Stuudio Põhi"}"#;
        let (event, request) = callback("/callback?state=abcdefabcdefabcd&code=one-time", answer);
        assert!(request.starts_with("POST /api/mobile/token ") && request.contains("one-time") && request.contains("v3rifier"));
        let Some(Event::Done(a)) = event else { panic!("no sign-in") };
        assert_eq!(
            (a.token.as_str(), a.email.as_str(), a.workspace.as_str()),
            ("ph_1", "a@b.c", "Stuudio Põhi")
        );
    }

    #[test]
    fn a_token_in_the_address_does_not_sign_in() {
        let (event, _) = callback(
            "/callback?state=abcdefabcdefabcd&token=ph_1",
            r#"{"error":"This sign-in expired."}"#,
        );
        assert!(matches!(event, Some(Event::Failed(e)) if e == "This sign-in expired."));
    }

    #[test]
    fn signing_out_deletes_the_token_on_the_server() {
        let run = |status: &str| {
            let (server, got) = serve(status, "{}", "\r\n\r\n");
            let account = Account {
                server,
                token: "ph_1".into(),
                ..Default::default()
            };
            let gone = sign_out(account, egui::Context::default()).join().unwrap();
            (got.recv().unwrap().to_lowercase(), gone)
        };
        let (request, gone) = run("200 OK");
        assert!(request.starts_with("post /api/mobile/sign-out ") && request.contains("authorization: bearer ph_1"));
        assert!(gone);
        assert!(run("401 Unauthorized").1, "the token was gone already");
        assert!(!run("500 Internal Server Error").1, "the person hears about it");
    }

    #[test]
    fn makes_s256_challenges() {
        // The example of RFC 7636.
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }
}
