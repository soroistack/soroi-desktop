//! One window at a time. A second `beacon` tells the first one to close, like a toggle key.

use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};

use eframe::egui;

pub fn socket_path() -> PathBuf {
    match dirs::runtime_dir() {
        Some(d) => d.join("beacon.sock"),
        None => std::env::temp_dir().join(format!("beacon-{}.sock", unsafe { libc::getuid() })),
    }
}

/// Returns a listener when no other Beacon runs. Otherwise it asks the running one to close and returns None.
pub fn claim() -> Option<UnixListener> {
    let path = socket_path();
    if let Ok(mut s) = UnixStream::connect(&path) {
        let _ = s.write_all(b"toggle\n");
        return None;
    }
    // Nobody answers, so the file is left over from a crash.
    let _ = std::fs::remove_file(&path);
    match UnixListener::bind(&path) {
        Ok(l) => Some(l),
        Err(e) => {
            eprintln!("beacon: cannot listen on {}: {e}", path.display());
            None
        }
    }
}

/// Forwards each message from the socket to the app and wakes the UI.
pub fn listen(listener: UnixListener, ctx: egui::Context) -> Receiver<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut msg = String::new();
            let _ = stream.read_to_string(&mut msg);
            if tx.send(msg.trim().to_string()).is_err() {
                break;
            }
            ctx.request_repaint();
        }
    });
    rx
}

pub fn release() {
    let _ = std::fs::remove_file(socket_path());
}
