//! The interface of the default route, its speed from sysfs counters, and its name from NetworkManager.

use std::fs;
use std::process::Command;
use std::time::{Duration, Instant};

use super::Tx;
use crate::model::{Link, Net, Update};

const TICK: Duration = Duration::from_secs(2);
/// nmcli runs this often, or at once when the interface changes.
const NAMES_EVERY: u32 = 5;

/// The interface of the default IPv4 route, from /proc/net/route.
fn default_iface(route: &str) -> Option<(String, String)> {
    route.lines().skip(1).find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        (f.len() > 2 && f[1] == "00000000").then(|| (f[0].to_string(), hex_ip(f[2])))
    })
}

/// /proc/net/route writes addresses as little-endian hex.
fn hex_ip(h: &str) -> String {
    let v = u32::from_str_radix(h, 16).unwrap_or(0);
    let b = v.to_le_bytes();
    format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3])
}

/// Link quality from /proc/net/wireless, out of 70, as a percent.
fn signal(wireless: &str, iface: &str) -> Option<u8> {
    let line = wireless.lines().find(|l| l.trim_start().starts_with(&format!("{iface}:")))?;
    let q: f32 = line.split_whitespace().nth(2)?.trim_end_matches('.').parse().ok()?;
    Some((q / 70.0 * 100.0).clamp(0.0, 100.0).round() as u8)
}

fn bytes(iface: &str) -> Option<(u64, u64)> {
    let read = |f: &str| fs::read_to_string(format!("/sys/class/net/{iface}/statistics/{f}")).ok()?.trim().parse().ok();
    Some((read("rx_bytes")?, read("tx_bytes")?))
}

/// The connection name (usually the SSID) and address from nmcli.
fn names(iface: &str) -> (String, String) {
    let out = Command::new("nmcli")
        .args(["-t", "-g", "GENERAL.CONNECTION,IP4.ADDRESS", "device", "show", iface])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    let mut lines = out.lines();
    let conn = lines.next().unwrap_or_default().trim().to_string();
    let addr = lines.next().unwrap_or_default().split(" | ").next().unwrap_or_default().trim().to_string();
    (conn, addr)
}

pub fn run(tx: Tx) {
    let mut last_iface = String::new();
    let mut prev: Option<(Instant, u64, u64)> = None;
    let mut n = 0u32;
    let (mut conn, mut addr) = (String::new(), String::new());
    let mut last: Option<Net> = None;
    loop {
        let route = fs::read_to_string("/proc/net/route").unwrap_or_default();
        let net = match default_iface(&route) {
            None => {
                prev = None;
                last_iface.clear();
                Some(Net {
                    link: Link::Disconnected,
                    device: String::new(),
                    address: String::new(),
                    gateway: String::new(),
                    down: 0.0,
                    up: 0.0,
                })
            }
            Some((iface, gateway)) => {
                if iface != last_iface || n.is_multiple_of(NAMES_EVERY) {
                    (conn, addr) = names(&iface);
                    if iface != last_iface {
                        prev = None;
                    }
                    last_iface = iface.clone();
                }
                let now = Instant::now();
                let (rx, tx_b) = bytes(&iface).unwrap_or((0, 0));
                let (down, up) = match prev {
                    Some((t, r0, t0)) => {
                        let dt = now.duration_since(t).as_secs_f64().max(0.001);
                        (rx.saturating_sub(r0) as f64 / dt, tx_b.saturating_sub(t0) as f64 / dt)
                    }
                    None => (0.0, 0.0),
                };
                prev = Some((now, rx, tx_b));
                let wireless = std::path::Path::new(&format!("/sys/class/net/{iface}/wireless")).exists();
                let link = if wireless {
                    let sig = signal(&fs::read_to_string("/proc/net/wireless").unwrap_or_default(), &iface);
                    Link::Wifi {
                        ssid: if conn.is_empty() { iface.clone() } else { conn.clone() },
                        signal: sig.unwrap_or(0),
                    }
                } else if addr.is_empty() && !conn.is_empty() {
                    Link::NoAddress
                } else {
                    Link::Ethernet
                };
                Some(Net { link, device: iface, address: addr.clone(), gateway, down, up })
            }
        };
        if net != last {
            last = net.clone();
            if tx.send(Update::Net(net)).is_err() {
                return;
            }
        }
        n = n.wrapping_add(1);
        std::thread::sleep(TICK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_default_route() {
        let route = "Iface\tDestination\tGateway \tFlags\nwlp0s20f3\t0000A8C0\t00000000\t0001\nwlp0s20f3\t00000000\t0100A8C0\t0003\n";
        assert_eq!(default_iface(route), Some(("wlp0s20f3".into(), "192.168.0.1".into())));
        assert_eq!(default_iface("Iface\tDestination\n"), None);
    }

    #[test]
    fn reads_link_quality() {
        let w = "Inter-| sta-|   Quality\n face | tus | link level noise\nwlp0s20f3: 0000   57.  -53.  -256  0 0\n";
        assert_eq!(signal(w, "wlp0s20f3"), Some(81));
        assert_eq!(signal(w, "eth0"), None);
    }
}
