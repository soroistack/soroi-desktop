//! The browser extension's native messaging host (`dev.soroi.secrets`). The browser starts this
//! binary; it relays each message to the app's socket and writes the answer back. See
//! extension/PROTOCOL.md.

use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::ipc::{self, Ask};

pub const HOST: &str = "dev.soroi.secrets";
pub const CHROME_ID: &str = "cccodoadeljjojfgdmmmhmpoglmhblol";
pub const FIREFOX_ID: &str = "secrets@soroi.dev";

/// Chrome passes `chrome-extension://<id>/`. Firefox passes the manifest path and the add-on id.
pub fn is_host_call(args: &[String]) -> bool {
    args.first()
        .is_some_and(|a| a.starts_with("chrome-extension://"))
        || args.get(1).is_some_and(|a| a == FIREFOX_ID)
}

fn read_message(input: &mut impl Read) -> Option<Vec<u8>> {
    let mut len = [0u8; 4];
    input.read_exact(&mut len).ok()?;
    let len = u32::from_ne_bytes(len) as usize;
    // Chrome caps messages to the host at 4 GB; ours are small. Refuse anything odd.
    if len > 1 << 20 {
        return None;
    }
    let mut buf = vec![0u8; len];
    input.read_exact(&mut buf).ok()?;
    Some(buf)
}

fn write_message(out: &Mutex<std::io::Stdout>, v: &Value) {
    let mut bytes = serde_json::to_vec(v).unwrap_or_default();
    let mut out = out.lock().unwrap_or_else(|e| e.into_inner());
    let _ = out.write_all(&(bytes.len() as u32).to_ne_bytes());
    let _ = out.write_all(&bytes);
    let _ = out.flush();
    zeroize::Zeroize::zeroize(&mut bytes);
}

fn answer(msg: &Value) -> Value {
    let kind = msg.get("type").and_then(Value::as_str).unwrap_or("");
    if kind == "status" && !ipc::running() {
        return json!({ "ok": true, "app": env!("CARGO_PKG_VERSION"), "locked": true, "running": false });
    }
    // Nothing runs, so no window waits for this request.
    if kind == "passkeyCancel" && !ipc::running() {
        return json!({ "ok": true });
    }
    if !matches!(
        kind,
        "status" | "fill" | "save" | "generate" | "passkeyCreate" | "passkeyGet" | "passkeyCancel"
    ) {
        return ipc::error("Unknown request");
    }
    let ask: Ask = match serde_json::from_value(msg.clone()) {
        Ok(a) => a,
        Err(e) => return ipc::error(&format!("bad request: {e}")),
    };
    ipc::ask_starting(&ask).unwrap_or_else(|e| ipc::error(&e))
}

/// Runs until the browser closes the port. Each message gets its own thread, so a picker that
/// stays open does not hold up a `status`.
pub fn run() {
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let mut input = std::io::stdin();
    while let Some(bytes) = read_message(&mut input) {
        let out = out.clone();
        std::thread::spawn(move || {
            let msg: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            let id = msg.get("id").cloned().unwrap_or(Value::Null);
            let mut reply = answer(&msg);
            if let Some(o) = reply.as_object_mut() {
                o.insert("id".into(), id);
            }
            write_message(&out, &reply);
        });
    }
}

fn host_dirs() -> Vec<(PathBuf, bool)> {
    let Some(home) = dirs::home_dir() else {
        return vec![];
    };
    let chrome = |p: &str| (home.join(p), false);
    let firefox = |p: &str| (home.join(p), true);
    if cfg!(target_os = "macos") {
        vec![
            chrome("Library/Application Support/Google/Chrome/NativeMessagingHosts"),
            chrome("Library/Application Support/Chromium/NativeMessagingHosts"),
            chrome("Library/Application Support/BraveSoftware/Brave-Browser/NativeMessagingHosts"),
            chrome("Library/Application Support/Microsoft Edge/NativeMessagingHosts"),
            chrome("Library/Application Support/Vivaldi/NativeMessagingHosts"),
            firefox("Library/Application Support/Mozilla/NativeMessagingHosts"),
        ]
    } else {
        vec![
            chrome(".config/google-chrome/NativeMessagingHosts"),
            chrome(".config/chromium/NativeMessagingHosts"),
            chrome(".config/BraveSoftware/Brave-Browser/NativeMessagingHosts"),
            chrome(".config/microsoft-edge/NativeMessagingHosts"),
            chrome(".config/vivaldi/NativeMessagingHosts"),
            firefox(".mozilla/native-messaging-hosts"),
            firefox(".librewolf/native-messaging-hosts"),
            firefox(".zen/native-messaging-hosts"),
        ]
    }
}

pub fn manifest(exe: &std::path::Path, firefox: bool) -> Value {
    let mut m = json!({
        "name": HOST,
        "description": "Secrets fills passwords when you ask",
        "path": exe.to_string_lossy(),
        "type": "stdio",
    });
    if firefox {
        m["allowed_extensions"] = json!([FIREFOX_ID]);
    } else {
        m["allowed_origins"] = json!([format!("chrome-extension://{CHROME_ID}/")]);
    }
    m
}

/// Writes the host manifest for every browser whose profile folder exists. Returns the folders.
pub fn install() -> Result<Vec<PathBuf>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut done = vec![];
    for (dir, firefox) in host_dirs() {
        // The browser's own folder (for example ~/.config/chromium) shows it is installed.
        if !dir.parent().is_some_and(|p| p.exists()) {
            continue;
        }
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let file = dir.join(format!("{HOST}.json"));
        let text =
            serde_json::to_string_pretty(&manifest(&exe, firefox)).map_err(|e| e.to_string())?;
        std::fs::write(&file, text).map_err(|e| format!("{}: {e}", file.display()))?;
        done.push(file);
    }
    Ok(done)
}

/// Host manifests that are in place now.
pub fn installed() -> Vec<PathBuf> {
    host_dirs()
        .into_iter()
        .map(|(d, _)| d.join(format!("{HOST}.json")))
        .filter(|p| p.exists())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_calls_are_detected() {
        assert!(is_host_call(&["chrome-extension://abc/".into()]));
        assert!(is_host_call(&[
            "/home/x/.mozilla/native-messaging-hosts/dev.soroi.secrets.json".into(),
            FIREFOX_ID.into()
        ]));
        assert!(!is_host_call(&["--demo".into()]));
    }

    #[test]
    fn messages_round_trip() {
        let body = br#"{"id":1}"#;
        let mut framed = (body.len() as u32).to_ne_bytes().to_vec();
        framed.extend_from_slice(body);
        assert_eq!(read_message(&mut &framed[..]).unwrap(), body);
        let m = manifest(std::path::Path::new("/usr/bin/soroi-secrets"), false);
        assert_eq!(
            m["allowed_origins"][0],
            format!("chrome-extension://{CHROME_ID}/")
        );
    }
}
