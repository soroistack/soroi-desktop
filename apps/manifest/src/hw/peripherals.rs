//! Devices the kernel does not list as hardware of this computer: paired Bluetooth devices (from BlueZ)
//! and headphones in an audio jack (from PipeWire or PulseAudio).

use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::raw::{BtDev, Jack};

/// Runs a command and gives up after `limit`, so a stuck daemon cannot stop the scan.
pub fn run(cmd: &str, args: &[&str], limit: Duration) -> Option<String> {
    let mut child = Command::new(cmd).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait().ok()? {
            Some(status) => {
                let mut out = String::new();
                child.stdout.take()?.read_to_string(&mut out).ok()?;
                return status.success().then_some(out);
            }
            None if start.elapsed() > limit => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

/// Paired Bluetooth devices, connected or not.
pub fn bluetooth() -> Vec<BtDev> {
    let args = ["--json=short", "call", "org.bluez", "/", "org.freedesktop.DBus.ObjectManager", "GetManagedObjects"];
    run("busctl", &args, Duration::from_millis(1500)).map(|t| parse_bluez(&t)).unwrap_or_default()
}

pub fn parse_bluez(text: &str) -> Vec<BtDev> {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let Some(objects) = v["data"][0].as_object() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (path, ifaces) in objects {
        let d = &ifaces["org.bluez.Device1"];
        if !d.is_object() || d["Paired"]["data"].as_bool() != Some(true) {
            continue;
        }
        let s = |k: &str| d[k]["data"].as_str().unwrap_or_default().to_string();
        let adapter = path.split('/').nth(3).unwrap_or("hci0").to_string();
        out.push(BtDev {
            address: s("Address"),
            name: if s("Alias").is_empty() { s("Name") } else { s("Alias") },
            icon: s("Icon"),
            connected: d["Connected"]["data"].as_bool().unwrap_or(false),
            battery: ifaces["org.bluez.Battery1"]["Percentage"]["data"].as_u64().map(|p| p.min(100) as u8),
            adapter,
        });
    }
    out.sort_by(|a, b| b.connected.cmp(&a.connected).then_with(|| a.name.cmp(&b.name)));
    out
}

/// Headphones, headsets and line outputs that something is plugged into.
pub fn jacks() -> Vec<Jack> {
    run("pactl", &["-f", "json", "list", "sinks"], Duration::from_millis(1500)).map(|t| parse_sinks(&t)).unwrap_or_default()
}

pub fn parse_sinks(text: &str) -> Vec<Jack> {
    let Ok(Value::Array(sinks)) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for s in &sinks {
        let props = &s["properties"];
        // Bluetooth sinks come from BlueZ already.
        if props["device.api"].as_str() == Some("bluez5") || props["api.bluez5.address"].is_string() {
            continue;
        }
        let active = s["active_port"].as_str().unwrap_or_default();
        for p in s["ports"].as_array().into_iter().flatten() {
            let kind = p["type"].as_str().unwrap_or_default();
            let name = p["name"].as_str().unwrap_or_default();
            let lower = format!("{kind} {name}").to_lowercase();
            let port = if lower.contains("headset") {
                "Headset"
            } else if lower.contains("headphone") {
                "Headphones"
            } else if lower.contains("line") {
                "Line out"
            } else {
                continue;
            };
            if p["availability"].as_str() != Some("available") {
                continue;
            }
            let bus_path = props["device.bus_path"].as_str().unwrap_or_default();
            out.push(Jack {
                port: port.to_string(),
                description: p["description"].as_str().unwrap_or(port).to_string(),
                sink: s["name"].as_str().unwrap_or_default().to_string(),
                card_slot: card_slot(bus_path),
                active: active == name,
            });
        }
    }
    out
}

/// "pci-0000:00:1f.3-platform-sof_sdw" becomes "0000:00:1f.3". "usb-0000:00:14.0-3.2" becomes "3-3.2".
fn card_slot(bus_path: &str) -> Option<String> {
    let rest = bus_path.strip_prefix("pci-")?;
    let slot: String = rest.chars().take(12).collect();
    match rest.get(13..).and_then(|r| r.strip_prefix("usb-0:")) {
        Some(u) => {
            let port = u.split(':').next()?;
            Some(format!("usb:{port}"))
        }
        None => Some(slot),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_paired_bluez_devices() {
        let text = r#"{"type":"a{oa{sa{sv}}}","data":[{
            "/org/bluez/hci0":{"org.bluez.Adapter1":{"Address":{"type":"s","data":"2C:33"}}},
            "/org/bluez/hci0/dev_38":{"org.bluez.Device1":{"Address":{"type":"s","data":"38:8F"},"Alias":{"type":"s","data":"Galaxy Buds2"},"Icon":{"type":"s","data":"audio-headset"},"Connected":{"type":"b","data":true},"Paired":{"type":"b","data":true}},"org.bluez.Battery1":{"Percentage":{"type":"y","data":80}}},
            "/org/bluez/hci0/dev_FC":{"org.bluez.Device1":{"Address":{"type":"s","data":"FC:86"},"Alias":{"type":"s","data":"FC-86"},"Connected":{"type":"b","data":false},"Paired":{"type":"b","data":false}}}
        }]}"#;
        let d = parse_bluez(text);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].name, "Galaxy Buds2");
        assert_eq!(d[0].icon, "audio-headset");
        assert_eq!(d[0].battery, Some(80));
        assert_eq!(d[0].adapter, "hci0");
        assert!(d[0].connected);
    }

    #[test]
    fn reads_plugged_headphones_only() {
        let text = r#"[{"name":"alsa_output.pci","active_port":"analog-output-headphones","properties":{"device.bus_path":"pci-0000:00:1f.3-platform-sof_sdw"},
            "ports":[{"name":"analog-output-speaker","description":"Speakers","type":"Speaker","availability":"availability unknown"},
                     {"name":"analog-output-headphones","description":"Headphones","type":"Headphones","availability":"available"},
                     {"name":"analog-output-lineout","description":"Line Out","type":"Line","availability":"not available"}]},
            {"name":"bluez_output.38","properties":{"device.api":"bluez5"},"ports":[{"name":"headphone-output","type":"Headphones","availability":"available"}]}]"#;
        let j = parse_sinks(text);
        assert_eq!(j.len(), 1);
        assert_eq!(j[0].port, "Headphones");
        assert_eq!(j[0].card_slot.as_deref(), Some("0000:00:1f.3"));
        assert!(j[0].active);
    }

    #[test]
    fn card_slots() {
        assert_eq!(card_slot("pci-0000:00:14.0-usb-0:3.2:1.0").as_deref(), Some("usb:3.2"));
        assert_eq!(card_slot("platform-foo"), None);
    }
}
