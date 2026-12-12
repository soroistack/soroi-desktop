//! The app's local socket. The browser host, `soroi-secrets run` and the fill shortcut send one
//! JSON line and wait for one JSON line back. Anything that hands out a value waits for the person
//! in the app window, except the next fill step, which needs the token from the first answer.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use eframe::egui;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PageFields {
    #[serde(default)]
    pub username: bool,
    #[serde(default)]
    pub password: bool,
    #[serde(default)]
    pub code: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Window {
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub class: String,
    #[serde(default)]
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Ask {
    Focus,
    Status,
    #[serde(rename_all = "camelCase")]
    Fill {
        origin: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        page: PageFields,
        #[serde(default)]
        item_id: Option<String>,
        #[serde(default)]
        after: Option<String>,
        #[serde(default)]
        token: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    Save {
        origin: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        username: String,
        #[serde(default)]
        password: String,
    },
    #[serde(rename_all = "camelCase")]
    Generate {
        origin: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        username: String,
    },
    Run {
        cwd: String,
        command: Vec<String>,
        refs: Vec<String>,
    },
    /// The fill shortcut outside a browser: pick in the app, then type into `window`.
    AutoType {
        window: Window,
    },
    /// A site asks for a new passkey (`navigator.credentials.create`). See PROTOCOL.md.
    #[serde(rename_all = "camelCase")]
    PasskeyCreate {
        request_id: String,
        origin: String,
        rp_id: String,
        #[serde(default)]
        rp_name: String,
        user: PasskeyUser,
        #[serde(default)]
        algorithms: Vec<i64>,
        #[serde(default)]
        exclude: Vec<String>,
        client_data_hash: String,
    },
    /// A site asks to sign in with a passkey (`navigator.credentials.get`).
    #[serde(rename_all = "camelCase")]
    PasskeyGet {
        request_id: String,
        origin: String,
        rp_id: String,
        #[serde(default)]
        allow: Vec<String>,
        client_data_hash: String,
    },
    /// The page gave up on a passkey request: close its window.
    #[serde(rename_all = "camelCase")]
    PasskeyCancel {
        request_id: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PasskeyUser {
    /// The user handle, base64url.
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub display_name: String,
}

impl Ask {
    pub fn passkey_request(&self) -> Option<&str> {
        match self {
            Ask::PasskeyCreate { request_id, .. } | Ask::PasskeyGet { request_id, .. } => {
                Some(request_id)
            }
            _ => None,
        }
    }
}

impl Drop for Ask {
    fn drop(&mut self) {
        if let Ask::Save { password, .. } = self {
            zeroize::Zeroize::zeroize(password);
        }
    }
}

/// One request waiting for the person, and the way back to whoever asked.
pub struct Pending {
    pub ask: Ask,
    pub reply: Sender<Value>,
}

pub fn path() -> PathBuf {
    if let Some(p) = std::env::var_os("SOROI_SECRETS_SOCKET") {
        return PathBuf::from(p);
    }
    dirs::runtime_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("soroi-secrets.sock")
}

pub fn error(text: &str) -> Value {
    json!({ "ok": false, "error": text })
}

pub fn cancelled() -> Value {
    json!({ "ok": false, "error": "Cancelled", "cancelled": true })
}

/// The page should ask the browser instead: its own passkeys, a phone or a security key.
pub fn fallback() -> Value {
    json!({ "ok": false, "error": "Use another passkey app", "fallback": true })
}

/// Sends one request to the running app and waits for the answer. Err when no app listens.
pub fn ask(ask: &Ask) -> Result<Value, String> {
    let mut stream = UnixStream::connect(path()).map_err(|e| e.to_string())?;
    let line = serde_json::to_string(ask).map_err(|e| e.to_string())?;
    writeln!(stream, "{line}").map_err(|e| e.to_string())?;
    let mut answer = String::new();
    BufReader::new(stream)
        .read_line(&mut answer)
        .map_err(|e| e.to_string())?;
    let v = serde_json::from_str(&answer)
        .map_err(|_| "The Secrets app closed without an answer".to_string());
    zeroize::Zeroize::zeroize(&mut answer);
    v
}

/// Like `ask`, but starts the app in the background first when none runs.
pub fn ask_starting(a: &Ask) -> Result<Value, String> {
    if UnixStream::connect(path()).is_err() {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        Command::new(exe)
            .arg("--serve")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("cannot start Secrets: {e}"))?;
        let start = Instant::now();
        while UnixStream::connect(path()).is_err() {
            if start.elapsed() > Duration::from_secs(10) {
                return Err("Secrets did not start".into());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    ask(a)
}

/// True when another Secrets answers on the socket.
pub fn running() -> bool {
    UnixStream::connect(path()).is_ok()
}

/// Takes the socket. Nothing answered on it, so a socket file that is still there is left over
/// from a crash.
pub fn bind() -> Result<UnixListener, String> {
    let p = path();
    let _ = std::fs::remove_file(&p);
    let listener =
        UnixListener::bind(&p).map_err(|e| format!("cannot listen on {}: {e}", p.display()))?;
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600));
    Ok(listener)
}

/// Waits up to `timeout` for one request. Serve mode answers fast ones before any window opens.
/// Skips connections that close without a line: `running()` and `ask_starting` probe that way.
pub fn accept_one(listener: &UnixListener, timeout: Duration) -> Option<(Ask, UnixStream)> {
    listener.set_nonblocking(true).ok()?;
    let start = Instant::now();
    let got = loop {
        let stream = match listener.accept() {
            Ok((s, _)) => s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && start.elapsed() < timeout => {
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
            Err(_) => break None,
        };
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
        let mut line = String::new();
        if BufReader::new(&stream).read_line(&mut line).is_err() || line.trim().is_empty() {
            continue;
        }
        let _ = stream.set_read_timeout(None);
        let ask = serde_json::from_str::<Ask>(&line);
        zeroize::Zeroize::zeroize(&mut line);
        match ask {
            Ok(a) => break Some((a, stream)),
            Err(e) => respond(&stream, &error(&format!("bad request: {e}"))),
        }
    };
    let _ = listener.set_nonblocking(false);
    got
}

pub fn respond(stream: &UnixStream, answer: &Value) {
    let mut out = serde_json::to_string(answer).unwrap_or_default();
    let mut w = stream;
    let _ = writeln!(w, "{out}");
    zeroize::Zeroize::zeroize(&mut out);
}

/// A request whose answer comes later from the UI thread.
pub fn pending(ask: Ask, stream: UnixStream) -> Pending {
    let (reply, rx) = std::sync::mpsc::channel::<Value>();
    std::thread::spawn(move || {
        let answer = rx.recv().unwrap_or_else(|_| cancelled());
        respond(&stream, &answer);
    });
    Pending { ask, reply }
}

/// Serves the socket until the app exits. Each request goes to the UI thread.
pub fn listen(listener: UnixListener, ctx: egui::Context, tx: Sender<Pending>) {
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let tx = tx.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let mut line = String::new();
                if BufReader::new(&stream).read_line(&mut line).is_err() || line.trim().is_empty() {
                    return;
                }
                let parsed = serde_json::from_str::<Ask>(&line);
                zeroize::Zeroize::zeroize(&mut line);
                match parsed {
                    Ok(ask) => {
                        if tx.send(pending(ask, stream)).is_ok() {
                            ctx.request_repaint();
                        }
                    }
                    Err(e) => respond(&stream, &error(&format!("bad request: {e}"))),
                }
            });
        }
    });
}

pub fn release() {
    let _ = std::fs::remove_file(path());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_parse_from_extension_json() {
        let a: Ask = serde_json::from_str(r#"{"type":"fill","origin":"https://x.dev","page":{"password":true},"itemId":"i","after":"username","token":"t"}"#).unwrap();
        assert_eq!(
            a,
            Ask::Fill {
                origin: "https://x.dev".into(),
                title: String::new(),
                page: PageFields {
                    username: false,
                    password: true,
                    code: false
                },
                item_id: Some("i".into()),
                after: Some("username".into()),
                token: Some("t".into()),
            }
        );
        let p: Ask = serde_json::from_str(
            r#"{"type":"passkeyGet","requestId":"r1","origin":"https://webauthn.io","rpId":"webauthn.io","allow":[],"clientDataHash":"h"}"#,
        )
        .unwrap();
        assert_eq!(p.passkey_request(), Some("r1"));
        let c: Ask = serde_json::from_str(
            r#"{"type":"passkeyCreate","requestId":"r2","origin":"https://webauthn.io","rpId":"webauthn.io","user":{"id":"dQ","name":"me"},"algorithms":[-8,-7],"clientDataHash":"h"}"#,
        )
        .unwrap();
        assert!(matches!(c, Ask::PasskeyCreate { .. }));
        let r: Ask = serde_json::from_str(
            r#"{"type":"run","cwd":"/p","command":["npm","start"],"refs":["secret://a/b"]}"#,
        )
        .unwrap();
        assert!(matches!(r, Ask::Run { .. }));
        assert!(
            serde_json::to_string(&Ask::AutoType {
                window: Window {
                    address: "0x1".into(),
                    class: "kitty".into(),
                    title: "t".into()
                }
            })
            .unwrap()
            .contains("\"type\":\"autoType\"")
        );
    }

    #[test]
    fn serve_skips_a_probe_and_takes_the_request() {
        let path =
            std::env::temp_dir().join(format!("soroi-secrets-ipc-{}.sock", std::process::id()));
        let listener = UnixListener::bind(&path).unwrap();
        drop(UnixStream::connect(&path).unwrap());
        let mut real = UnixStream::connect(&path).unwrap();
        writeln!(real, r#"{{"type":"status"}}"#).unwrap();
        let got = accept_one(&listener, Duration::from_secs(2)).map(|(a, _)| a);
        let _ = std::fs::remove_file(&path);
        assert_eq!(got, Some(Ask::Status));
    }
}
