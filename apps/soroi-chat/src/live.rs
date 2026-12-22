//! Live updates: the server sends one event per change. A lost connection opens again by itself.

use std::io::{BufRead, BufReader};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use serde_json::Value;

use crate::api::{Api, ApiError};

#[derive(Clone, Debug, PartialEq)]
pub enum Signal {
    /// Connected. Changes from before are unknown, so the app loads everything again.
    Online,
    Offline,
    Unauthorized,
    /// A new, edited, deleted or reacted message.
    Message {
        room: String,
        id: String,
        parent: Option<String>,
    },
    Room {
        room: String,
    },
    /// Another device read a channel.
    Read,
    Emojis,
}

/// The server pings every 25 seconds. A longer silence means the connection is dead, like after sleep.
const SILENCE: Duration = Duration::from_secs(70);

fn signal_of(line: &str) -> Option<Signal> {
    let v: Value = serde_json::from_str(line.strip_prefix("data:")?.trim()).ok()?;
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    Some(match v["kind"].as_str()? {
        "message" => Signal::Message {
            room: s("channelId"),
            id: s("messageId"),
            parent: v["parentId"].as_str().map(str::to_string),
        },
        "channel" => Signal::Room { room: s("channelId") },
        "read" => Signal::Read,
        "emoji" => Signal::Emojis,
        _ => return None,
    })
}

/// Passes signals on until `out` returns false.
pub fn spawn(api: Api, out: impl Fn(Signal) -> bool + Send + 'static) {
    std::thread::spawn(move || {
        let mut wait = 1;
        loop {
            match api.events() {
                Ok(stream) => {
                    wait = 1;
                    if !out(Signal::Online) || !follow(stream, &out) || !out(Signal::Offline) {
                        return;
                    }
                }
                Err(ApiError::Unauthorized) => {
                    out(Signal::Unauthorized);
                    return;
                }
                Err(_) => {
                    if !out(Signal::Offline) {
                        return;
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(wait));
            wait = (wait * 2).min(30);
        }
    });
}

/// Reads one connection to its end. False when the app does not listen any more.
fn follow(stream: impl std::io::Read + Send + 'static, out: &impl Fn(Signal) -> bool) -> bool {
    let (tx, rx) = channel();
    // A dead connection can block a read for hours, so the read has a thread of its own.
    std::thread::spawn(move || {
        for line in BufReader::new(stream).lines() {
            let Ok(line) = line else { return };
            if tx.send(line).is_err() {
                return;
            }
        }
    });
    loop {
        match rx.recv_timeout(SILENCE) {
            Ok(line) => {
                if let Some(s) = signal_of(&line)
                    && !out(s)
                {
                    return false;
                }
            }
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_events() {
        let line = r#"data: {"workspaceId":"w","channelId":"c","audience":null,"kind":"message","messageId":"m","parentId":null}"#;
        assert_eq!(
            signal_of(line),
            Some(Signal::Message {
                room: "c".into(),
                id: "m".into(),
                parent: None
            })
        );
        assert_eq!(signal_of(": ping"), None);
        assert_eq!(signal_of("retry: 3000"), None);
        assert_eq!(signal_of(r#"data: {"kind":"elsewhere"}"#), None);
    }
}
