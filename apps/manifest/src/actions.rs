//! Runs device actions in a thread. They shell out to udisksctl, rfkill, bluetoothctl and xdg-open.
#![cfg_attr(target_os = "macos", allow(dead_code, unused_imports))]

use std::process::Command;
use std::sync::mpsc::Sender;
use std::time::Duration;

use eframe::egui;

use crate::hw::Action;

pub struct Outcome {
    pub ok: bool,
    pub title: String,
    pub detail: String,
    pub busy_key: Option<String>,
}

impl Action {
    /// The row key that shows a spinner while the action runs.
    pub fn busy_key(&self) -> Option<String> {
        match self {
            Action::Eject { disk, .. } => Some(disk.clone()),
            Action::Mount { part } | Action::Unmount { part } => Some(part.clone()),
            Action::Radio { idx, .. } => Some(format!("rfkill{idx}")),
            Action::Bluetooth { address, .. } => Some(address.clone()),
            Action::Open(_) => None,
        }
    }

    pub fn busy_label(&self) -> &'static str {
        match self {
            Action::Eject { .. } => "Ejecting",
            Action::Mount { .. } => "Mounting",
            Action::Unmount { .. } => "Unmounting",
            Action::Radio { on: true, .. } => "Turning on",
            Action::Radio { on: false, .. } => "Turning off",
            Action::Bluetooth { connect: true, .. } => "Connecting",
            Action::Bluetooth { connect: false, .. } => "Disconnecting",
            Action::Open(_) => "Opening",
        }
    }
}

pub fn spawn(ctx: egui::Context, tx: Sender<Outcome>, action: Action, demo: bool) {
    std::thread::spawn(move || {
        let busy_key = action.busy_key();
        let (ok, title, detail) = if demo {
            std::thread::sleep(Duration::from_millis(700));
            (true, done_title(&action), String::new())
        } else {
            match run(&action) {
                Ok(detail) => (true, done_title(&action), detail),
                Err(e) => (false, fail_title(&action), e),
            }
        };
        let _ = tx.send(Outcome { ok, title, detail, busy_key });
        ctx.request_repaint();
    });
}

fn done_title(a: &Action) -> String {
    match a {
        Action::Eject { title, .. } => format!("{title} can be unplugged"),
        Action::Mount { .. } => "Mounted".into(),
        Action::Unmount { .. } => "Unmounted".into(),
        Action::Radio { on, name, .. } => format!("{name} {}", if *on { "on" } else { "off" }),
        Action::Bluetooth { connect, name, .. } => format!("{name} {}", if *connect { "connected" } else { "disconnected" }),
        Action::Open(_) => String::new(),
    }
}

fn fail_title(a: &Action) -> String {
    match a {
        Action::Eject { title, .. } => format!("Cannot eject {title}"),
        Action::Mount { .. } => "Cannot mount".into(),
        Action::Unmount { .. } => "Cannot unmount".into(),
        Action::Radio { name, .. } => format!("Cannot switch {name}"),
        Action::Bluetooth { connect, name, .. } => format!("Cannot {} {name}", if *connect { "connect" } else { "disconnect" }),
        Action::Open(_) => "Cannot open the folder".into(),
    }
}

#[cfg(target_os = "macos")]
fn run(a: &Action) -> Result<String, String> {
    crate::hw::mac::live::act(a)
}

#[cfg(not(target_os = "macos"))]
fn run(a: &Action) -> Result<String, String> {
    match a {
        Action::Eject { disk, .. } => {
            // udisks refuses to power off a disk with mounted partitions, so those unmount first.
            for part in mounted_parts(disk) {
                cmd("udisksctl", &["unmount", "--no-user-interaction", "-b", &part])?;
            }
            cmd("udisksctl", &["power-off", "--no-user-interaction", "-b", &format!("/dev/{disk}")]).map(|_| String::new())
        }
        Action::Mount { part } => {
            let out = cmd("udisksctl", &["mount", "--no-user-interaction", "-b", part])?;
            Ok(out.split(" at ").nth(1).unwrap_or_default().trim().trim_end_matches('.').to_string())
        }
        Action::Unmount { part } => cmd("udisksctl", &["unmount", "--no-user-interaction", "-b", part]).map(|_| String::new()),
        Action::Radio { idx, on, .. } => cmd("rfkill", &[if *on { "unblock" } else { "block" }, &idx.to_string()]).map(|_| String::new()),
        Action::Bluetooth { address, connect, .. } => {
            let out = cmd("bluetoothctl", &["--timeout", "15", if *connect { "connect" } else { "disconnect" }, address])?;
            // bluetoothctl exits 0 on some failures. Its last line says what happened.
            if out.contains("Failed") || out.contains("not available") {
                return Err(out.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("Failed").trim().to_string());
            }
            Ok(String::new())
        }
        Action::Open(path) => Command::new("xdg-open").arg(path).spawn().map(|_| String::new()).map_err(|e| e.to_string()),
    }
}

fn mounted_parts(disk: &str) -> Vec<String> {
    let text = std::fs::read_to_string("/proc/self/mounts").unwrap_or_default();
    let prefix = format!("/dev/{disk}");
    let mut v: Vec<String> =
        text.lines().filter_map(|l| l.split_whitespace().next()).filter(|d| d.starts_with(&prefix)).map(str::to_string).collect();
    v.sort();
    v.dedup();
    v
}

fn cmd(bin: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(bin).args(args).env("LC_ALL", "C").output().map_err(|e| format!("{bin}: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        return Ok(stdout);
    }
    let err = String::from_utf8_lossy(&out.stderr);
    let line = err.lines().chain(stdout.lines()).map(str::trim).find(|l| !l.is_empty()).unwrap_or("failed");
    // udisks prefixes errors with a D-Bus error name. The text after the last colon is the readable part.
    Err(line.rsplit(": ").next().unwrap_or(line).to_string())
}
