//! Live updates: the server sends one event per change. A lost connection opens again by itself.

use std::io::{BufRead, BufReader};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, SystemTime};

use serde_json::Value;

use crate::api::{Api, ApiError, Listener};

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
    /// The connection still works. It ends a connection that nobody listens to any more.
    Ping,
}

/// The server pings every 25 seconds. A longer silence means the connection is dead, like after sleep.
const SILENCE: Duration = Duration::from_secs(70);

fn signal_of(line: &str) -> Option<(Option<String>, Signal)> {
    if line.starts_with(':') {
        return Some((None, Signal::Ping));
    }
    let v: Value = serde_json::from_str(line.strip_prefix("data:")?.trim()).ok()?;
    let s = |k: &str| v[k].as_str().unwrap_or("").to_string();
    let signal = match v["kind"].as_str()? {
        "message" => Signal::Message {
            room: s("channelId"),
            id: s("messageId"),
            parent: v["parentId"].as_str().map(str::to_string),
        },
        "channel" => Signal::Room { room: s("channelId") },
        "read" => Signal::Read,
        "emoji" => Signal::Emojis,
        _ => return None,
    };
    Some((v["workspaceId"].as_str().map(str::to_string), signal))
}

/// Passes signals on until `out` returns false.
pub fn spawn(api: Api, out: Listener) {
    std::thread::spawn(move || {
        let mut wait = 1;
        loop {
            match api.events() {
                Ok(stream) => {
                    wait = 1;
                    if !out(None, Signal::Online) || !follow(stream, &out, SystemTime::now) || !out(None, Signal::Offline) {
                        return;
                    }
                }
                Err(ApiError::Unauthorized) => {
                    out(None, Signal::Unauthorized);
                    return;
                }
                Err(_) => {
                    if !out(None, Signal::Offline) {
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
/// The clock is the one on the wall, because the others stop while the computer sleeps.
fn follow(
    stream: impl std::io::Read + Send + 'static,
    out: &impl Fn(Option<String>, Signal) -> bool,
    now: impl Fn() -> SystemTime,
) -> bool {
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
    let (mut heard, mut quiet) = (now(), 0);
    loop {
        match rx.recv_timeout(Duration::from_secs(1)) {
            Ok(line) => {
                (heard, quiet) = (now(), 0);
                if let Some((space, s)) = signal_of(&line)
                    && !out(space, s)
                {
                    return false;
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                quiet += 1;
                if quiet > SILENCE.as_secs() || now().duration_since(heard).is_ok_and(|d| d > SILENCE) {
                    return true;
                }
            }
            Err(RecvTimeoutError::Disconnected) => return true,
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
            Some((
                Some("w".into()),
                Signal::Message {
                    room: "c".into(),
                    id: "m".into(),
                    parent: None
                }
            ))
        );
        assert_eq!(signal_of(": ping"), Some((None, Signal::Ping)));
        assert_eq!(signal_of("retry: 3000"), None);
        assert_eq!(signal_of(r#"data: {"kind":"elsewhere"}"#), None);
    }

    /// Sends one ping and then nothing, like a connection that died while the computer slept.
    struct Dead(bool);

    impl std::io::Read for Dead {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if std::mem::replace(&mut self.0, true) {
                std::thread::sleep(Duration::from_secs(60));
            }
            buf[..8].copy_from_slice(b": ping\n\n");
            Ok(8)
        }
    }

    #[test]
    fn sleep_ends_the_connection_soon() {
        let clock = std::cell::Cell::new(SystemTime::now());
        let start = std::time::Instant::now();
        let now = || {
            clock.set(clock.get() + Duration::from_secs(3600));
            clock.get()
        };
        assert!(follow(Dead(false), &|_, _| true, now));
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn signing_out_ends_the_connection() {
        assert!(!follow(Dead(false), &|_, _| false, SystemTime::now));
    }
}
