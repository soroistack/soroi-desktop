//! One Swarm per user. A second start (a magnet link from the browser) hands its links to the running window.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::Sender;

use eframe::egui;

fn socket() -> PathBuf {
    let dir = dirs::runtime_dir().unwrap_or_else(std::env::temp_dir);
    dir.join(format!("swarm-{}.sock", unsafe { libc::getuid() }))
}

/// Sends the links to a running Swarm. Returns false when none runs.
pub fn hand_off(links: &[String]) -> bool {
    let Ok(mut s) = UnixStream::connect(socket()) else { return false };
    let mut msg = links.join("\n");
    msg.push('\n');
    s.write_all(msg.as_bytes()).is_ok()
}

/// Listens for links from later starts. An empty message only raises the window.
pub fn listen(ctx: egui::Context, tx: Sender<Vec<String>>) {
    let path = socket();
    let _ = std::fs::remove_file(&path);
    let Ok(listener) = UnixListener::bind(&path) else { return };
    std::thread::spawn(move || {
        for s in listener.incoming().flatten() {
            let links: Vec<String> =
                BufReader::new(s).lines().map_while(Result::ok).filter(|l| !l.trim().is_empty()).collect();
            if tx.send(links).is_err() {
                break;
            }
            ctx.request_repaint();
        }
    });
}

pub fn cleanup() {
    let _ = std::fs::remove_file(socket());
}
