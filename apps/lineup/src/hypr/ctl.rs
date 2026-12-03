#![cfg_attr(target_os = "macos", allow(dead_code, unused_imports))]

use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use super::model::{Monitor, parse_monitors};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Lua,
    Hyprlang,
    Unknown,
}

/// Runs hyprctl with fixed arguments. Never through a shell.
pub fn hyprctl(args: &[&str]) -> Result<String, String> {
    let out = Command::new("hyprctl").args(args).output().map_err(|e| format!("cannot run hyprctl: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() { stdout } else { err });
    }
    Ok(stdout)
}

#[cfg(target_os = "macos")]
pub fn monitors() -> Result<Vec<Monitor>, String> {
    super::mac::monitors()
}

#[cfg(not(target_os = "macos"))]
pub fn monitors() -> Result<Vec<Monitor>, String> {
    parse_monitors(&hyprctl(&["monitors", "all", "-j"])?)
}

pub fn provider() -> Provider {
    let Ok(out) = hyprctl(&["status", "-j"]) else { return Provider::Unknown };
    let v: serde_json::Value = serde_json::from_str(&out).unwrap_or_default();
    match v.get("configProvider").and_then(|p| p.as_str()) {
        Some("lua") => Provider::Lua,
        Some("hyprlang") => Provider::Hyprlang,
        _ => Provider::Unknown,
    }
}

/// Runs Lua in the compositor. Hyprland answers "ok" when the call worked.
pub fn eval(code: &str) -> Result<(), String> {
    let out = hyprctl(&["eval", code])?;
    if out == "ok" || out.is_empty() { Ok(()) } else { Err(out) }
}

/// Old hyprland.conf setups take `monitor=` keywords instead of Lua.
pub fn keyword(rule: &str) -> Result<(), String> {
    let out = hyprctl(&["keyword", "monitor", rule])?;
    if out == "ok" || out.is_empty() { Ok(()) } else { Err(out) }
}

pub fn reload() -> Result<(), String> {
    hyprctl(&["reload"]).map(|_| ())
}

fn socket2() -> Option<PathBuf> {
    let sig = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok()?;
    let run = std::env::var("XDG_RUNTIME_DIR").ok()?;
    Some(PathBuf::from(run).join("hypr").join(sig).join(".socket2.sock"))
}

/// Calls `on_change` when a screen is plugged, unplugged or the config reloads.
/// Reconnects after Hyprland restarts. The poll still runs, so a lost socket only delays updates.
#[cfg(target_os = "macos")]
pub fn listen(_on_change: impl Fn() + Send + 'static) {
    super::mac::listen_never();
}

#[cfg(not(target_os = "macos"))]
pub fn listen(on_change: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        loop {
            if let Some(stream) = socket2().and_then(|p| UnixStream::connect(p).ok()) {
                for line in BufReader::new(stream).lines() {
                    let Ok(line) = line else { break };
                    let event = line.split(">>").next().unwrap_or_default();
                    if matches!(event, "monitoradded" | "monitoraddedv2" | "monitorremoved" | "monitorremovedv2" | "configreloaded" | "focusedmon")
                    {
                        on_change();
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(5));
        }
    });
}
