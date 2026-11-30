//! Pending package updates: `checkupdates` for the repositories, `yay -Qua` for the AUR.

use std::process::Command;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use super::Tx;
use crate::model::{Update, Updates};

const EVERY: Duration = Duration::from_secs(3600);

fn count(cmd: &str, args: &[&str]) -> Option<u32> {
    let out = Command::new(cmd).args(args).output().ok()?;
    // checkupdates exits with 2 when there is nothing to update.
    if !out.status.success() && out.status.code() != Some(2) && out.stdout.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).lines().filter(|l| !l.trim().is_empty()).count() as u32)
}

fn check() -> Option<Updates> {
    let repo = count("checkupdates", &[])?;
    let aur = count("yay", &["-Qua"]).unwrap_or(0);
    Some(Updates { repo, aur })
}

/// Checks once an hour, and at once for each message on `again`.
pub fn run(tx: Tx, again: Receiver<()>) {
    loop {
        if tx.send(Update::Updates(check())).is_err() {
            return;
        }
        match again.recv_timeout(EVERY) {
            Ok(()) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => std::thread::sleep(EVERY),
        }
        while again.try_recv().is_ok() {}
    }
}
