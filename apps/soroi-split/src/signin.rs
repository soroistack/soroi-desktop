//! Sign-in through the browser with PKCE. The app listens on a random port of 127.0.0.1 and opens
//! `<server>/desktop?challenge=…&state=…&port=…`. There the person confirms, and the browser comes
//! back to `http://127.0.0.1:<port>/callback` with a one-time code. The app swaps the code and its
//! verifier for a workspace-bound API token at `/api/connect/token`, so the token never sits in a URL.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use data_encoding::BASE64;
use eframe::egui;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::account::Account;
use crate::ids::random_u64;
use crate::theme::{self, Theme, W};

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
        eprintln!("soroi-split: cannot open {url}: {e}");
    }
}

/// Starts the listener and opens the browser. Events arrive on `tx`.
pub fn start(server: &str, theme: Theme, ctx: egui::Context, tx: Sender<Event>) -> Result<Pending, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("Cannot listen for the browser: {e}"))?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let state = format!("{:016x}{:016x}", random_u64(), random_u64());
    let verifier = base64url(&(0..6).flat_map(|_| random_u64().to_le_bytes()).collect::<Vec<u8>>());
    let server = server.trim_end_matches('/').to_string();
    let url = format!("{server}/desktop?challenge={}&state={state}&port={port}", challenge_of(&verifier));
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
                    if let Some(code) = handle(stream, &state, &theme) {
                        let event = match code {
                            Ok(code) => exchange(&server, &code, &verifier),
                            Err(e) => Event::Failed(e),
                        };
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

fn hex(c: egui::Color32) -> String {
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}

fn font_face(name: &str, w: W) -> String {
    format!("@font-face{{font-family:{name};src:url(data:font/ttf;base64,{}) format('truetype')}}", BASE64.encode(theme::font_bytes(w)))
}

/// The page the browser shows after the callback, in the app's palette and font.
/// `ok` draws a check, else a cross.
fn page(t: &Theme, ok: bool, title: &str, text: &str) -> String {
    let accent = hex(if ok { t.iris } else { t.love });
    let mark = if ok { "<path class=mark d='M25 41l10 10 20-22'/>" } else { "<path class=mark d='M29 29l22 22M51 29L29 51'/>" };
    format!(
        r#"<!doctype html><html lang=en><meta charset=utf-8>
<meta name=viewport content="width=device-width,initial-scale=1">
<title>{title} · Split</title>
<style>
{regular}{medium}
:root{{color-scheme:{scheme}}}
*{{box-sizing:border-box;margin:0}}
body{{min-height:100vh;display:grid;place-items:center;padding:1.5rem;background:{base};color:{fg};
font:15px/1.55 GeistR,system-ui,sans-serif;-webkit-font-smoothing:antialiased}}
.card{{width:100%;max-width:24rem;padding:2.5rem 2rem 2rem;border-radius:1.25rem;background:{surface};
text-align:center;box-shadow:0 24px 60px -30px rgba(0,0,0,{shadow});animation:rise .6s cubic-bezier(.2,.8,.2,1) both}}
.icon{{position:relative;width:5rem;height:5rem;margin:0 auto 1.5rem}}
.icon::before{{content:"";position:absolute;inset:0;border-radius:50%;background:{accent};opacity:0;
animation:pulse 1.4s .75s ease-out both}}
svg{{position:relative;width:100%;height:100%;fill:none;stroke:{accent};stroke-width:4;stroke-linecap:round;stroke-linejoin:round}}
.disc{{fill:{overlay};stroke:none;transform-origin:center;animation:pop .45s .1s cubic-bezier(.3,1.5,.5,1) both}}
.ring{{stroke-dasharray:214;stroke-dashoffset:214;transform:rotate(-90deg);transform-origin:center;
animation:draw .7s .2s cubic-bezier(.65,0,.35,1) forwards}}
.mark{{stroke-dasharray:60;stroke-dashoffset:60;animation:draw .4s .75s cubic-bezier(.65,0,.35,1) forwards}}
h1{{font:500 1.375rem/1.3 GeistM,system-ui,sans-serif;letter-spacing:-.01em;animation:fade .5s .55s both}}
p{{margin-top:.5rem;color:{subtle};text-wrap:balance;animation:fade .5s .7s both}}
.brand{{margin-top:2rem;font-size:.8125rem;color:{muted};animation:fade .5s .9s both}}
@keyframes rise{{from{{opacity:0;transform:translateY(12px) scale(.98)}}}}
@keyframes pop{{from{{transform:scale(.4);opacity:0}}}}
@keyframes draw{{to{{stroke-dashoffset:0}}}}
@keyframes pulse{{0%{{opacity:.35;transform:scale(1)}}100%{{opacity:0;transform:scale(1.9)}}}}
@keyframes fade{{from{{opacity:0;transform:translateY(6px)}}}}
@media (prefers-reduced-motion:reduce){{*,*::before{{animation:none!important}}.ring,.mark{{stroke-dashoffset:0}}}}
</style>
<main class=card>
<div class=icon><svg viewBox="0 0 80 80" aria-hidden=true>
<circle class=disc cx=40 cy=40 r=34 /><circle class=ring cx=40 cy=40 r=34 />{mark}</svg></div>
<h1>{title}</h1><p>{text}</p><div class=brand>Split</div>
</main></html>"#,
        regular = font_face("GeistR", W::Regular),
        medium = font_face("GeistM", W::Medium),
        scheme = if t.dark { "dark" } else { "light" },
        shadow = if t.dark { ".45" } else { ".14" },
        base = hex(t.base),
        surface = hex(t.surface),
        overlay = hex(t.overlay),
        fg = hex(t.text),
        subtle = hex(t.subtle),
        muted = hex(t.muted),
    )
}

fn respond(stream: &mut TcpStream, status: &str, body: &str) {
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

/// Handles one request. Returns the code, or why it failed, only for a callback with the right state.
fn handle(mut stream: TcpStream, state: &str, t: &Theme) -> Option<Result<String, String>> {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let mut buf = [0u8; 8192];
    let n = stream.read(&mut buf).ok()?;
    let head = String::from_utf8_lossy(&buf[..n]);
    let target = head.lines().next()?.strip_prefix("GET ")?.split(' ').next()?.to_string();
    let Some(query) = target.strip_prefix("/callback?") else {
        respond(&mut stream, "404 Not Found", &page(t, false, "Not found", "This address only takes the sign-in callback."));
        return None;
    };
    let get = |key: &str| query.split('&').find_map(|kv| kv.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| percent_decode(v)));
    if get("state").as_deref() != Some(state) {
        respond(&mut stream, "400 Bad Request", &page(t, false, "Sign-in did not match", "Start again in the Split app."));
        return None;
    }
    let code = get("code").unwrap_or_default();
    if code.is_empty() {
        respond(&mut stream, "400 Bad Request", &page(t, false, "Sign-in failed", "The browser sent no code. Start again in the Split app."));
        return Some(Err("The browser sent no sign-in code.".into()));
    }
    respond(&mut stream, "200 OK", &page(t, true, "Connected", "Split syncs with Soroi Split now. You can close this tab."));
    Some(Ok(code))
}

/// Swaps the one-time code and the verifier for the API token.
fn exchange(server: &str, code: &str, verifier: &str) -> Event {
    let config = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(30))).http_status_as_error(false).build();
    let agent = ureq::Agent::new_with_config(config);
    let sent = agent
        .post(&format!("{server}/api/connect/token"))
        .header("Content-Type", "application/json")
        .send(json!({ "code": code, "verifier": verifier }).to_string());
    let mut resp = match sent {
        Ok(r) => r,
        Err(e) => return Event::Failed(format!("Cannot reach {server}: {e}")),
    };
    let body = resp.body_mut().read_to_string().unwrap_or_default();
    let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let token = s("token");
    if !token.starts_with("sp_") {
        let why = v["error"].as_str().unwrap_or("The server sent no token. Try again.");
        return Event::Failed(why.to_string());
    }
    Event::Done(Account { server: server.to_string(), token, workspace: s("workspace"), email: s("email") })
}

/// base64url without padding, as PKCE wants it.
pub fn base64url(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            out.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

/// The S256 challenge of a verifier.
pub fn challenge_of(verifier: &str) -> String {
    base64url(&Sha256::digest(verifier.as_bytes()))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_search_params() {
        assert_eq!(percent_decode("Acme+Inc%C3%A4%2B"), "Acme Incä+");
        assert_eq!(percent_decode("50%"), "50%");
    }

    #[test]
    fn makes_pkce_challenges() {
        assert_eq!(challenge_of("dBjftJeZ4CVP-mJ92ZEu5zN3sLjUBOd9aQwfEDhWGZ8"), "Yom1BpzdWDUKYig0E8bsTwRq_FSu2KQ66cRDeKdfgWU");
        assert_eq!(base64url(b"ab"), "YWI");
        assert_eq!(base64url(&[0u8; 48]).len(), 64);
    }

    #[test]
    fn callback_needs_the_state() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let send = |path: &str| {
            let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(c, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let (s, _) = listener.accept().unwrap();
            handle(s, "abcdefabcdefabcd", &Theme::MAIN)
        };
        assert!(send("/callback?state=wrong&code=c1").is_none());
        assert!(send("/favicon.ico").is_none());
        assert_eq!(send("/callback?state=abcdefabcdefabcd&code=c%2D1"), Some(Ok("c-1".to_string())));
        assert!(matches!(send("/callback?state=abcdefabcdefabcd"), Some(Err(_))));
    }
}
