//! Talks to NetworkManager through `nmcli`. List output uses terse mode with escaped colons.
//! `show` output is one `KEY:VALUE` line per field, with a blank line between records.
#![cfg_attr(target_os = "macos", allow(dead_code))]

use std::collections::HashMap;
use std::io::Write;
use std::process::{Command, Stdio};

use crate::model::{ActiveState, Ap, Connectivity, Device, General, Kind, Profile, ProfileSettings};

/// Runs `nmcli` in the C locale, so states and errors are in English and parse the same everywhere.
pub fn run(args: &[&str]) -> Result<String, String> {
    run_with_input(args, None)
}

/// `input` goes to stdin. Passwords travel this way, so they never show in the process list.
pub fn run_with_input(args: &[&str], input: Option<&str>) -> Result<String, String> {
    let mut child = Command::new("nmcli")
        .args(args)
        .env("LC_ALL", "C")
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { "nmcli is not installed".to_string() } else { e.to_string() })?;
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        stdin.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(error_text(&String::from_utf8_lossy(&out.stderr)))
    }
}

/// Turns an `nmcli` error into one short sentence.
pub fn error_text(stderr: &str) -> String {
    let first = stderr.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("nmcli failed");
    let msg = first.strip_prefix("Error: ").unwrap_or(first);
    let lower = msg.to_lowercase();
    if lower.contains("secrets were required") || lower.contains("no secrets") {
        "Wrong password, or the network asked for one.".into()
    } else if lower.contains("no network with ssid") {
        "The network is not in range.".into()
    } else if lower.contains("timeout") && lower.contains("expired") {
        "Timed out. The network did not answer.".into()
    } else if lower.contains("not authorized") || lower.contains("insufficient privileges") {
        "Not allowed. Your user cannot change this connection.".into()
    } else if lower.contains("could not be found") || lower.contains("unknown connection") {
        "The connection no longer exists.".into()
    } else if lower.contains("networkmanager is not running") {
        "NetworkManager is not running.".into()
    } else {
        let mut m = msg.trim_end_matches('.').to_string();
        if let Some(c) = m.get(..1) {
            m.replace_range(..1, &c.to_uppercase());
        }
        m + "."
    }
}

/// Splits one terse line on colons that are not escaped.
pub fn split_terse(line: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(n) = chars.next() {
                    out.last_mut().expect("never empty").push(n);
                }
            }
            ':' => out.push(String::new()),
            _ => out.last_mut().expect("never empty").push(c),
        }
    }
    out
}

/// Splits `show` output into records of `(key, value)`. Keys lose their `[n]` index.
pub fn records(text: &str) -> Vec<Vec<(String, String)>> {
    let mut out = Vec::new();
    let mut cur = Vec::new();
    for line in text.lines() {
        let Some((k, v)) = line.split_once(':') else {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        };
        let k = k.split('[').next().unwrap_or(k);
        cur.push((k.to_string(), v.to_string()));
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub const GENERAL_FIELDS: &str = "CONNECTIVITY,WIFI-HW,WIFI,NETWORKING";

pub fn parse_general(text: &str) -> General {
    let f = split_terse(text.lines().next().unwrap_or(""));
    let get = |i: usize| f.get(i).map(String::as_str).unwrap_or("");
    General {
        connectivity: Connectivity::parse(get(0)),
        wifi_hw: get(1) != "disabled" && get(1) != "missing",
        wifi: get(2) == "enabled",
        networking: get(3) != "disabled",
    }
}

pub const DEVICE_FIELDS: &str =
    "GENERAL.DEVICE,GENERAL.TYPE,GENERAL.STATE,GENERAL.CON-UUID,GENERAL.HWADDR,IP4.ADDRESS,IP4.GATEWAY,IP4.DNS,IP6.ADDRESS,IP6.GATEWAY,IP6.DNS";

pub fn parse_devices(text: &str) -> Vec<Device> {
    let some = |v: &str| (!v.is_empty() && v != "--").then(|| v.to_string());
    records(text)
        .into_iter()
        .filter_map(|rec| {
            let mut d = Device::default();
            for (k, v) in rec {
                match k.as_str() {
                    "GENERAL.DEVICE" => d.name = v,
                    "GENERAL.TYPE" => d.kind = v,
                    // "100 (connected)" becomes "connected".
                    "GENERAL.STATE" => {
                        d.state = v.split_once(" (").map(|(_, s)| s.strip_suffix(')').unwrap_or(s).to_string()).unwrap_or(v)
                    }
                    "GENERAL.CON-UUID" => d.uuid = some(&v),
                    "GENERAL.HWADDR" => d.mac = some(&v).filter(|m| m != "00:00:00:00:00:00"),
                    "IP4.ADDRESS" => d.ip4.extend(some(&v)),
                    "IP4.GATEWAY" => d.gateway4 = some(&v),
                    "IP4.DNS" => d.dns4.extend(some(&v)),
                    "IP6.ADDRESS" => d.ip6.extend(some(&v)),
                    "IP6.GATEWAY" => d.gateway6 = some(&v),
                    "IP6.DNS" => d.dns6.extend(some(&v)),
                    _ => {}
                }
            }
            (!d.name.is_empty()).then_some(d)
        })
        .collect()
}

pub const PROFILE_FIELDS: &str = "NAME,UUID,TYPE,DEVICE,AUTOCONNECT,TIMESTAMP,STATE";

pub fn parse_profiles(text: &str) -> Vec<Profile> {
    text.lines()
        .filter_map(|line| {
            let f = split_terse(line);
            if f.len() < 7 {
                return None;
            }
            Some(Profile {
                name: f[0].clone(),
                uuid: f[1].clone(),
                kind: Kind::from_type(&f[2])?,
                device: (!f[3].is_empty()).then(|| f[3].clone()),
                autoconnect: f[4] == "yes",
                last_used: f[5].parse().unwrap_or(0),
                state: match f[6].as_str() {
                    "activated" => ActiveState::Activated,
                    "activating" => ActiveState::Activating,
                    "deactivating" => ActiveState::Deactivating,
                    _ => ActiveState::Off,
                },
            })
        })
        .collect()
}

pub const SETTINGS_FIELDS: &str = "connection.uuid,connection.metered,802-11-wireless.ssid,802-11-wireless.hidden,802-11-wireless-security.key-mgmt,ipv4.dns,ipv4.ignore-auto-dns,ipv6.dns";

pub fn parse_settings(text: &str) -> HashMap<String, ProfileSettings> {
    let mut out = HashMap::new();
    for rec in records(text) {
        let mut uuid = None;
        let mut s = ProfileSettings::default();
        for (k, v) in rec {
            let list = |v: &str| v.split(',').map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect::<Vec<_>>();
            match k.as_str() {
                "connection.uuid" => uuid = Some(v),
                "connection.metered" => s.metered = v == "yes",
                "802-11-wireless.ssid" => s.ssid = (!v.is_empty()).then_some(v),
                "802-11-wireless.hidden" => s.hidden = v == "yes",
                "802-11-wireless-security.key-mgmt" => s.key_mgmt = (!v.is_empty()).then_some(v),
                "ipv4.dns" | "ipv6.dns" => s.dns.extend(list(&v)),
                "ipv4.ignore-auto-dns" => s.custom_dns = v == "yes",
                _ => {}
            }
        }
        if let Some(u) = uuid {
            out.insert(u, s);
        }
    }
    out
}

pub const AP_FIELDS: &str = "IN-USE,BSSID,SSID,CHAN,FREQ,RATE,SIGNAL,SECURITY";

pub fn parse_aps(text: &str) -> Vec<Ap> {
    text.lines()
        .filter_map(|line| {
            let f = split_terse(line);
            if f.len() < 8 {
                return None;
            }
            let num = |s: &str| s.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(0);
            Some(Ap {
                in_use: f[0] == "*",
                bssid: f[1].clone(),
                ssid: f[2].clone(),
                chan: num(&f[3]),
                freq: num(&f[4]),
                rate: f[5].clone(),
                signal: num(&f[6]).min(100) as u8,
                security: f[7].clone(),
            })
        })
        .collect()
}

/// The UUID in `Connection 'x' (uuid) successfully added.`
pub fn added_uuid(stdout: &str) -> Option<String> {
    let start = stdout.rfind('(')? + 1;
    let end = start + stdout[start..].find(')')?;
    Some(stdout[start..end].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terse_keeps_escaped_colons() {
        assert_eq!(split_terse(r"*:EE\:FC\:4A:Kaarel:161"), vec!["*", "EE:FC:4A", "Kaarel", "161"]);
        assert_eq!(split_terse(r"a\\b::"), vec![r"a\b", "", ""]);
    }

    #[test]
    fn general_line() {
        let g = parse_general("full:enabled:enabled:enabled\n");
        assert_eq!(g.connectivity, Connectivity::Full);
        assert!(g.wifi && g.wifi_hw && g.networking);
        let g = parse_general("none:disabled:disabled:enabled");
        assert!(!g.wifi && !g.wifi_hw);
    }

    #[test]
    fn devices_from_show_output() {
        let text = "GENERAL.DEVICE:wlp0s20f3\nGENERAL.TYPE:wifi\nGENERAL.STATE:100 (connected)\nGENERAL.CON-UUID:7178\n\
                    GENERAL.HWADDR:2C:33:58:FD:59:5D\nIP4.ADDRESS[1]:10.0.0.5/24\nIP4.GATEWAY:10.0.0.1\nIP4.DNS[1]:10.0.0.1\n\
                    IP6.ADDRESS[1]:fe80::1/64\nIP6.ADDRESS[2]:2001:db8::5/64\nIP6.GATEWAY:\n\n\
                    GENERAL.DEVICE:lo\nGENERAL.TYPE:loopback\nGENERAL.STATE:100 (connected (externally))\nGENERAL.CON-UUID:\n";
        let d = parse_devices(text);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].state, "connected");
        assert_eq!(d[0].mac.as_deref(), Some("2C:33:58:FD:59:5D"));
        assert_eq!(d[0].ip6, vec!["fe80::1/64", "2001:db8::5/64"]);
        assert_eq!(d[0].gateway6, None);
        assert_eq!(d[1].state, "connected (externally)");
        assert_eq!(d[1].uuid, None);
    }

    #[test]
    fn profiles_skip_hidden_types() {
        let text = "Kaarel:7178:802-11-wireless:wlp0s20f3:yes:1795988054:activated\n\
                    lo:afbf:loopback:lo:yes:1795931017:activated\n\
                    Work\\: VPN:abcd:vpn::no:0:\n";
        let p = parse_profiles(text);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].state, ActiveState::Activated);
        assert_eq!(p[1].name, "Work: VPN");
        assert_eq!(p[1].kind, Kind::Vpn);
        assert!(!p[1].autoconnect);
    }

    #[test]
    fn settings_for_many_profiles() {
        let text = "connection.uuid:u1\nconnection.metered:unknown\n802-11-wireless.ssid:Home\n802-11-wireless-security.key-mgmt:wpa-psk\n\
                    ipv4.dns:\nipv4.ignore-auto-dns:no\n\nconnection.uuid:u2\nconnection.metered:yes\nipv4.dns:1.1.1.1,9.9.9.9\n\
                    ipv4.ignore-auto-dns:yes\nipv6.dns:2606:4700::1111\n";
        let s = parse_settings(text);
        assert_eq!(s["u1"].ssid.as_deref(), Some("Home"));
        assert!(!s["u1"].custom_dns);
        assert!(s["u2"].metered);
        assert_eq!(s["u2"].dns, vec!["1.1.1.1", "9.9.9.9", "2606:4700::1111"]);
    }

    #[test]
    fn access_points() {
        let a = parse_aps("*:EE\\:FC:Kaarel:161:5805 MHz:1170 Mbit/s:62:WPA2\n :98\\:9D:Kodu\\: 2.4:8:2447 MHz:130 Mbit/s:57:WPA1 WPA2\n");
        assert_eq!(a.len(), 2);
        assert!(a[0].in_use);
        assert_eq!(a[0].freq, 5805);
        assert_eq!(a[1].ssid, "Kodu: 2.4");
        assert_eq!(a[1].signal, 57);
    }

    #[test]
    fn short_errors() {
        assert_eq!(
            error_text("Error: Connection activation failed: Secrets were required, but not provided.\nHint: use 'journalctl'"),
            "Wrong password, or the network asked for one."
        );
        assert_eq!(error_text("Error: something odd happened"), "Something odd happened.");
    }

    #[test]
    fn uuid_of_added_profile() {
        assert_eq!(
            added_uuid("Connection 'Home (2)' (a1c40779-ad14-4d57) successfully added.\n").as_deref(),
            Some("a1c40779-ad14-4d57")
        );
    }
}
