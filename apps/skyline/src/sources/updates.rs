//! Pending package updates. Arch: `checkupdates` for the repositories, `yay -Qua` for the AUR.
//! Debian and Ubuntu: a simulated `apt-get dist-upgrade` on the package lists that apt keeps fresh.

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

/// Counts the packages that the upgrade installs or upgrades. A simulation needs no root and no lock.
fn apt_count() -> Option<u32> {
    let out = Command::new("apt-get")
        .args(["-s", "-o", "Debug::NoLocking=1", "dist-upgrade"])
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    out.status.success().then(|| count_inst(&String::from_utf8_lossy(&out.stdout)))
}

fn count_inst(text: &str) -> u32 {
    text.lines().filter(|l| l.starts_with("Inst ")).count() as u32
}

fn on_path(program: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()))
}

fn check() -> Option<Updates> {
    if !on_path("checkupdates") && on_path("apt-get") {
        return Some(Updates { repo: apt_count()?, aur: 0 });
    }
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

#[cfg(test)]
mod tests {
    use super::count_inst;

    #[test]
    fn counts_only_installs() {
        let sim = "Reading package lists...\nThe following packages will be upgraded:\n  curl libcurl4\n\
                   Inst curl [7.88.1-10+deb12u14] (7.88.1-10+deb12u15 Debian-Security:12/stable-security [amd64])\n\
                   Inst libcurl4 [7.88.1-10+deb12u14] (7.88.1-10+deb12u15 Debian-Security:12/stable-security [amd64])\n\
                   Conf curl (7.88.1-10+deb12u15 Debian-Security:12/stable-security [amd64])\n\
                   Remv oldlib [1.0-1]\n";
        assert_eq!(count_inst(sim), 2);
        assert_eq!(count_inst("0 upgraded, 0 newly installed, 0 to remove and 0 not upgraded.\n"), 0);
    }
}
