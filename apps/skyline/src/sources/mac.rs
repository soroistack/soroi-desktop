//! macOS readers. They poll command-line tools, since macOS has no sysfs and no session bus.
//! The parsers build everywhere, so their tests also run on Linux.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use crate::model::{Battery, Charge};

/// `route -n get default`: the interface and the gateway.
pub fn parse_route(text: &str) -> Option<(String, String)> {
    let field = |k: &str| text.lines().find_map(|l| l.trim().strip_prefix(k).map(|v| v.trim().to_string()));
    Some((field("interface:")?, field("gateway:").unwrap_or_default()))
}

/// Received and sent bytes of one interface, from its `<Link#…>` row of `netstat -ibn`.
pub fn parse_netstat(text: &str, iface: &str) -> Option<(u64, u64)> {
    text.lines().find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        (f.len() == 11 && f[0] == iface && f[2].starts_with("<Link#"))
            .then(|| Some((f[6].parse().ok()?, f[9].parse().ok()?)))?
    })
}

/// `ipconfig getsummary en0` has a `  SSID : name` line while Wi-Fi is joined.
pub fn parse_ssid(summary: &str) -> Option<String> {
    summary.lines().find_map(|l| {
        let (k, v) = l.split_once(" : ")?;
        (k.trim() == "SSID").then(|| v.trim().to_string()).filter(|s| !s.is_empty())
    })
}

/// `pmset -g batt`: ` -InternalBattery-0 (id=…)<TAB>82%; discharging; 4:41 remaining present: true`.
pub fn parse_batt(text: &str) -> Option<Battery> {
    let on_ac = text.lines().next().is_some_and(|l| l.contains("'AC Power'"));
    let line = text.lines().find(|l| l.contains("InternalBattery"))?;
    let rest = line.split_once('\t').map_or(line, |(_, r)| r);
    let mut parts = rest.split(';').map(str::trim);
    let percent: f32 = parts.next()?.trim_end_matches('%').parse().ok()?;
    let state = parts.next().unwrap_or("");
    let charge = match state {
        "charging" | "finishing charge" => Charge::Charging,
        "charged" => Charge::Full,
        "discharging" => Charge::Discharging,
        _ if on_ac => Charge::Plugged,
        _ => Charge::Discharging,
    };
    let minutes = parts.next().and_then(|t| {
        let (h, m) = t.split_whitespace().next()?.split_once(':')?;
        Some(h.parse::<u32>().ok()? * 60 + m.parse::<u32>().ok()?)
    });
    Some(Battery { percent, charge, minutes })
}

/// AppleScript prints `output volume:42, input volume:75, alert volume:100, output muted:false`.
pub fn parse_volume(text: &str) -> Option<crate::model::Volume> {
    let field = |k: &str| text.split(", ").find_map(|p| p.trim().strip_prefix(k));
    Some(crate::model::Volume {
        percent: field("output volume:")?.parse().ok()?,
        muted: field("output muted:") == Some("true"),
    })
}

#[cfg(target_os = "macos")]
pub use live::*;

#[cfg(target_os = "macos")]
mod live {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixStream;
    use std::sync::mpsc::{Receiver, RecvTimeoutError};
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};

    use super::*;
    use crate::model::{Link, Net, Notify, Update, Updates, Volume};
    use crate::sources::Tx;

    fn run(cmd: &str, args: &[&str]) -> String {
        soroi_desktop_mac::run(cmd, args).unwrap_or_default()
    }

    pub fn battery() -> Option<Battery> {
        parse_batt(&run("pmset", &["-g", "batt"]))
    }

    pub fn net(tx: Tx) {
        let mut prev: Option<(String, Instant, u64, u64)> = None;
        let mut last: Option<Net> = None;
        let wifi = soroi_desktop_mac::run("networksetup", &["-listallhardwareports"]).ok().and_then(|p| {
            let mut it = p.lines();
            while let Some(l) = it.next() {
                if l.trim() == "Hardware Port: Wi-Fi" {
                    return it.next()?.trim().strip_prefix("Device: ").map(String::from);
                }
            }
            None
        });
        loop {
            let net = match parse_route(&run("route", &["-n", "get", "default"])) {
                None => {
                    prev = None;
                    Net {
                        link: Link::Disconnected,
                        device: String::new(),
                        address: String::new(),
                        gateway: String::new(),
                        down: 0.0,
                        up: 0.0,
                    }
                }
                Some((dev, gateway)) => {
                    let address = run("ipconfig", &["getifaddr", &dev]).trim().to_string();
                    let now = Instant::now();
                    let (rx, tx_b) = parse_netstat(&run("netstat", &["-ibn"]), &dev).unwrap_or((0, 0));
                    let (down, up) = match &prev {
                        Some((d, t, r0, t0)) if *d == dev => {
                            let dt = now.duration_since(*t).as_secs_f64().max(0.001);
                            (rx.saturating_sub(*r0) as f64 / dt, tx_b.saturating_sub(*t0) as f64 / dt)
                        }
                        _ => (0.0, 0.0),
                    };
                    prev = Some((dev.clone(), now, rx, tx_b));
                    let link = if wifi.as_deref() == Some(dev.as_str()) {
                        // macOS gives tools no signal level without location access, so the icon shows full.
                        let ssid =
                            parse_ssid(&run("ipconfig", &["getsummary", &dev])).unwrap_or_else(|| "Wi-Fi".into());
                        Link::Wifi { ssid, signal: 100 }
                    } else if address.is_empty() {
                        Link::NoAddress
                    } else {
                        Link::Ethernet
                    };
                    Net { link, device: dev, address, gateway, down, up }
                }
            };
            if Some(&net) != last.as_ref() {
                last = Some(net.clone());
                if tx.send(Update::Net(Some(net))).is_err() {
                    return;
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    }

    fn read_volume() -> Option<Volume> {
        parse_volume(&run("osascript", &["-e", "get volume settings"]))
    }

    pub fn volume(tx: Tx) {
        let mut last = None;
        loop {
            let v = read_volume();
            if v != last {
                last = v;
                if tx.send(Update::Volume(v)).is_err() {
                    return;
                }
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    }

    pub fn toggle_mute() {
        std::thread::spawn(|| {
            let muted = read_volume().is_some_and(|v| v.muted);
            let _ = soroi_desktop_mac::osascript(&format!("set volume output muted {}", !muted));
        });
    }

    pub fn change_volume(delta: i32) {
        std::thread::spawn(move || {
            let now = read_volume().map_or(50, |v| v.percent as i32);
            let _ = soroi_desktop_mac::osascript(&format!("set volume output volume {}", (now + delta).clamp(0, 100)));
        });
    }

    /// Tidings on macOS listens on this socket. See tidings' client_mac.rs.
    fn tidings(req: Value) -> Option<Value> {
        let path = dirs::cache_dir()?.join("tidings/daemon.sock");
        let mut s = UnixStream::connect(path).ok()?;
        s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
        writeln!(s, "{req}").ok()?;
        let mut line = String::new();
        BufReader::new(s).read_line(&mut line).ok()?;
        serde_json::from_str(&line).ok()
    }

    pub fn notify(tx: Tx) {
        let mut last = None;
        loop {
            let now = tidings(json!({ "op": "status" })).map(|r| Notify {
                paused: r["paused"].as_bool().unwrap_or(false),
                waiting: r["waiting"].as_u64().unwrap_or(0) as u32,
            });
            if now != last {
                last = now;
                if tx.send(Update::Notify(now)).is_err() {
                    return;
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    }

    pub fn toggle_pause() {
        std::thread::spawn(|| {
            if let Some(r) = tidings(json!({ "op": "status" })) {
                let paused = r["paused"].as_bool().unwrap_or(false);
                tidings(json!({ "op": "paused", "on": !paused }));
            }
        });
    }

    /// Homebrew formulae and casks with a newer version. Counted as one number, like the repositories on Linux.
    fn brew_outdated() -> Option<Updates> {
        let brew = ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
            .into_iter()
            .find(|p| std::path::Path::new(p).is_file())?;
        let out = std::process::Command::new(brew)
            .args(["outdated", "--quiet"])
            .env("HOMEBREW_NO_AUTO_UPDATE", "1")
            .output()
            .ok()?;
        out.status.success().then(|| Updates {
            repo: String::from_utf8_lossy(&out.stdout).lines().filter(|l| !l.trim().is_empty()).count() as u32,
            aur: 0,
        })
    }

    pub fn updates(tx: Tx, again: Receiver<()>) {
        loop {
            if tx.send(Update::Updates(brew_outdated())).is_err() {
                return;
            }
            match again.recv_timeout(Duration::from_secs(3600)) {
                Ok(()) | Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_route_and_netstat() {
        assert_eq!(
            parse_route("   route to: default\n  gateway: 192.168.1.1\n  interface: en0\n"),
            Some(("en0".into(), "192.168.1.1".into()))
        );
        let ns = "Name Mtu Network Address Ipkts Ierrs Ibytes Opkts Oerrs Obytes Coll\n\
                  en0 1500 <Link#11> aa:bb:cc:dd:ee:ff 100 0 5000 80 0 3000 0\n\
                  en0 1500 192.168.1 192.168.1.5 100 - 5000 80 - 3000 -\n";
        assert_eq!(parse_netstat(ns, "en0"), Some((5000, 3000)));
        assert_eq!(parse_ssid("  BSSID : x\n  SSID : Home\n"), Some("Home".into()));
    }

    #[test]
    fn reads_battery_and_volume() {
        let b = parse_batt("Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t82%; discharging; 4:41 remaining present: true\n").unwrap();
        assert_eq!((b.percent, b.charge, b.minutes), (82.0, Charge::Discharging, Some(281)));
        let v = parse_volume("output volume:42, input volume:75, alert volume:100, output muted:true").unwrap();
        assert_eq!((v.percent, v.muted), (42, true));
    }
}
