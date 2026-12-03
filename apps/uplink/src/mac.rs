//! The macOS backend. It reads and changes the network with the tools that ship with macOS:
//! `networksetup`, `ifconfig`, `route`, `scutil`, `netstat`, `security` and `system_profiler`.
//!
//! Profile ids say where a profile lives: `wifi:<ssid>` is a saved Wi-Fi network, `svc:<name>`
//! a network service such as a wired port, and a bare UUID a VPN from `scutil --nc`.
//! The module builds everywhere, so the parser tests also run on Linux.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::actions::Action;
use crate::model::{ActiveState, Ap, Connectivity, Device, General, Kind, Profile, ProfileSettings, Security};

/// The last Wi-Fi scan. `system_profiler` takes a few seconds, so it runs on the scan thread.
static SCAN: Mutex<Option<Scan>> = Mutex::new(None);

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scan {
    pub aps: Vec<Ap>,
    pub current: Option<String>,
}

/// One network service from `networksetup -listnetworkserviceorder`.
#[derive(Clone, Debug, PartialEq)]
pub struct Service {
    pub name: String,
    pub port: String,
    pub device: String,
    pub enabled: bool,
}

impl Service {
    fn is_wifi(&self) -> bool {
        self.port == "Wi-Fi" || self.port == "AirPort"
    }

    /// Bridges and Bluetooth links are not ports a person plugs a cable into.
    fn is_wired(&self) -> bool {
        !self.is_wifi() && !self.port.contains("Bridge") && !self.port.contains("Bluetooth") && !self.device.starts_with("lo")
    }
}

pub struct State {
    pub general: General,
    pub devices: Vec<Device>,
    pub profiles: Vec<Profile>,
    pub aps: Vec<Ap>,
}

fn run(cmd: &str, args: &[&str]) -> Result<String, String> {
    soroi_desktop_mac::run(cmd, args)
}

/// Runs `networksetup`. Changes that need an administrator ask for the password in a macOS dialog.
fn networksetup_admin(args: &[&str]) -> Result<String, String> {
    match run("networksetup", args) {
        Ok(out) if !needs_admin(&out) => Ok(out),
        Err(e) if !needs_admin(&e) => Err(e),
        _ => {
            let line: Vec<String> = args.iter().map(|a| soroi_desktop_mac::sh_quote(a)).collect();
            soroi_desktop_mac::admin_shell(&format!("/usr/sbin/networksetup {}", line.join(" ")))
        }
    }
}

fn needs_admin(text: &str) -> bool {
    let t = text.to_lowercase();
    t.contains("requires admin") || t.contains("must be run as root") || t.contains("not authorized")
}

pub fn load() -> Result<State, String> {
    let services = parse_services(&run("networksetup", &["-listnetworkserviceorder"])?);
    let scan = SCAN.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default();
    let (gw4, gw_dev) = default_route(&["-n", "get", "default"]);
    let (gw6, _) = default_route(&["-n", "get", "-inet6", "default"]);
    let dns = parse_scutil_dns(&run("scutil", &["--dns"]).unwrap_or_default());
    let mut general = General { connectivity: Connectivity::None, wifi_hw: true, wifi: false, networking: true };
    let mut devices = Vec::new();
    let mut profiles = Vec::new();
    for s in services.iter().filter(|s| !s.device.is_empty()) {
        if !s.is_wifi() && !s.is_wired() {
            continue;
        }
        let ifc = parse_ifconfig(&run("ifconfig", &[&s.device]).unwrap_or_default());
        let mut d = Device { name: s.device.clone(), mac: ifc.mac, ip4: ifc.ip4, ip6: ifc.ip6, ..Device::default() };
        let linked = ifc.active && (!d.ip4.is_empty() || !d.ip6.is_empty());
        if gw_dev.as_deref() == Some(s.device.as_str()) {
            d.gateway4 = gw4.clone();
            d.gateway6 = gw6.clone();
            d.dns4 = dns.iter().filter(|a| !a.contains(':')).cloned().collect();
            d.dns6 = dns.iter().filter(|a| a.contains(':')).cloned().collect();
            if linked {
                general.connectivity = Connectivity::Full;
            }
        }
        if s.is_wifi() {
            d.kind = "wifi".into();
            let power = run("networksetup", &["-getairportpower", &s.device]).unwrap_or_default();
            general.wifi = power.trim_end().ends_with("On");
            let current = if linked { current_ssid(&s.device).or_else(|| scan.current.clone()) } else { None };
            d.state = if !general.wifi { "unavailable" } else if linked { "connected" } else { "disconnected" }.into();
            d.uuid = current.as_ref().map(|c| format!("wifi:{c}"));
            let saved = parse_preferred(&run("networksetup", &["-listpreferredwirelessnetworks", &s.device]).unwrap_or_default());
            for ssid in saved.iter().chain(current.iter().filter(|c| !saved.contains(c))) {
                let on = current.as_deref() == Some(ssid.as_str());
                profiles.push(Profile {
                    name: ssid.clone(),
                    uuid: format!("wifi:{ssid}"),
                    kind: Kind::Wifi,
                    device: on.then(|| s.device.clone()),
                    state: if on { ActiveState::Activated } else { ActiveState::Off },
                    autoconnect: true,
                    last_used: 0,
                });
            }
        } else {
            d.kind = "ethernet".into();
            d.state = if !ifc.active { "unavailable" } else if s.enabled && linked { "connected" } else { "disconnected" }.into();
            let on = d.state == "connected";
            d.uuid = on.then(|| format!("svc:{}", s.name));
            profiles.push(Profile {
                name: s.name.clone(),
                uuid: format!("svc:{}", s.name),
                kind: Kind::Wired,
                device: on.then(|| s.device.clone()),
                state: if on { ActiveState::Activated } else { ActiveState::Off },
                autoconnect: s.enabled,
                last_used: 0,
            });
        }
        devices.push(d);
    }
    profiles.extend(parse_vpns(&run("scutil", &["--nc", "list"]).unwrap_or_default()));
    let aps = if general.wifi { scan.aps } else { Vec::new() };
    Ok(State { general, devices, profiles, aps })
}

/// DNS servers and the network name of each profile. They change rarely, so they load with the profile list.
pub fn settings(profiles: &[Profile]) -> HashMap<String, ProfileSettings> {
    let services = parse_services(&run("networksetup", &["-listnetworkserviceorder"]).unwrap_or_default());
    let mut dns_of: HashMap<String, Vec<String>> = HashMap::new();
    let mut out = HashMap::new();
    for p in profiles {
        let Some(service) = service_of(&p.uuid, &services) else {
            out.insert(p.uuid.clone(), ProfileSettings::default());
            continue;
        };
        let dns = dns_of
            .entry(service.clone())
            .or_insert_with(|| parse_manual_dns(&run("networksetup", &["-getdnsservers", &service]).unwrap_or_default()))
            .clone();
        let ssid = p.uuid.strip_prefix("wifi:").map(String::from);
        out.insert(p.uuid.clone(), ProfileSettings { ssid, custom_dns: !dns.is_empty(), dns, ..ProfileSettings::default() });
    }
    out
}

/// The network service a profile changes: the Wi-Fi service for a saved network, or the service itself.
fn service_of(uuid: &str, services: &[Service]) -> Option<String> {
    if uuid.starts_with("wifi:") {
        return services.iter().find(|s| s.is_wifi()).map(|s| s.name.clone());
    }
    uuid.strip_prefix("svc:").map(String::from)
}

fn wifi_device() -> Result<String, String> {
    let services = parse_services(&run("networksetup", &["-listnetworkserviceorder"])?);
    services.into_iter().find(|s| s.is_wifi()).map(|s| s.device).ok_or_else(|| "This Mac has no Wi-Fi".into())
}

/// macOS 14.4 and newer no longer print the network name in `networksetup -getairportnetwork`.
/// `ipconfig getsummary` still does, unless it is redacted.
fn current_ssid(dev: &str) -> Option<String> {
    let summary = run("ipconfig", &["getsummary", dev]).unwrap_or_default();
    let from_summary = summary
        .lines()
        .find_map(|l| l.trim().strip_prefix("SSID : "))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && s != "<redacted>");
    from_summary.or_else(|| {
        let out = run("networksetup", &["-getairportnetwork", dev]).ok()?;
        out.trim().strip_prefix("Current Wi-Fi Network: ").map(String::from)
    })
}

fn default_route(args: &[&str]) -> (Option<String>, Option<String>) {
    let text = run("route", args).unwrap_or_default();
    let field = |k: &str| text.lines().find_map(|l| l.trim().strip_prefix(k)).map(|v| v.trim().to_string());
    (field("gateway:"), field("interface:"))
}

/// Runs the Wi-Fi scan. It takes a few seconds and runs on the poller's scan thread.
pub fn scan() {
    let Ok(text) = run("system_profiler", &["SPAirPortDataType", "-json"]) else { return };
    let scan = parse_profiler(&text);
    *SCAN.lock().unwrap_or_else(|e| e.into_inner()) = Some(scan);
}

/// Sums the byte counters of the `en` ports. Tunnels and bridges would count the same bytes twice.
pub fn counters() -> (u64, u64) {
    parse_netstat(&run("netstat", &["-ibn"]).unwrap_or_default())
}

pub fn hostname() -> String {
    run("scutil", &["--get", "ComputerName"])
        .map(|s| s.trim().to_string())
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Mac".into())
}

/// The saved password of a Wi-Fi network. macOS asks the user before it gives it out.
pub fn reveal(uuid: &str) -> Result<String, String> {
    let ssid = uuid.strip_prefix("wifi:").ok_or("Only Wi-Fi networks have a saved password")?;
    run("security", &["find-generic-password", "-D", "AirPort network password", "-a", ssid, "-w"])
        .map(|s| s.trim().to_string())
        .map_err(|_| "macOS did not give out the password.".into())
}

pub fn execute(action: &Action) -> Result<(String, String), String> {
    match action {
        Action::Activate { uuid, name } => {
            activate(uuid, None)?;
            Ok(("Connected".into(), name.clone()))
        }
        Action::ActivateWithPassword { uuid, name, password, .. } => {
            activate(uuid, Some(password))?;
            Ok(("Connected".into(), name.clone()))
        }
        Action::Join { ssid, security, password, .. } => {
            if *security == Security::Enterprise {
                return Err("This network needs an enterprise sign-in. Join it in System Settings > Wi-Fi.".into());
            }
            join(ssid, password.as_deref().filter(|_| security.needs_password()))?;
            Ok(("Connected".into(), ssid.clone()))
        }
        Action::ActivateDevice { device } => {
            let services = parse_services(&run("networksetup", &["-listnetworkserviceorder"])?);
            let s = services.iter().find(|s| &s.device == device).ok_or("This port has no network service")?;
            networksetup_admin(&["-setnetworkserviceenabled", &s.name, "on"])?;
            Ok(("Connected".into(), device.clone()))
        }
        Action::Deactivate { uuid, name } => {
            if uuid.starts_with("wifi:") {
                return Err("macOS cannot leave a Wi-Fi network without turning Wi-Fi off. Join another network, or turn Wi-Fi off.".into());
            }
            if let Some(svc) = uuid.strip_prefix("svc:") {
                networksetup_admin(&["-setnetworkserviceenabled", svc, "off"])?;
            } else {
                run("scutil", &["--nc", "stop", uuid])?;
            }
            Ok(("Disconnected".into(), name.clone()))
        }
        Action::Forget { uuid, name } => {
            let ssid = uuid.strip_prefix("wifi:").ok_or("Remove this connection in System Settings > Network.")?;
            networksetup_admin(&["-removepreferredwirelessnetwork", &wifi_device()?, ssid])?;
            Ok(("Forgot".into(), name.clone()))
        }
        Action::SetAutoconnect { uuid, on } => {
            let svc = uuid.strip_prefix("svc:").ok_or("Set auto-join for this network in System Settings > Wi-Fi.")?;
            networksetup_admin(&["-setnetworkserviceenabled", svc, if *on { "on" } else { "off" }])?;
            Ok(("Saved".into(), format!("Connect automatically {}", if *on { "on" } else { "off" })))
        }
        Action::SetMetered { .. } => Err("macOS calls this Low Data Mode. Set it in System Settings > Wi-Fi > Details.".into()),
        Action::SetDns { uuid, servers, .. } => {
            let services = parse_services(&run("networksetup", &["-listnetworkserviceorder"])?);
            let svc = service_of(uuid, &services).ok_or("A VPN keeps its own DNS servers")?;
            let mut args = vec!["-setdnsservers", svc.as_str()];
            if servers.is_empty() {
                args.push("Empty");
            } else {
                args.extend(servers.iter().map(String::as_str));
            }
            networksetup_admin(&args)?;
            let detail = if servers.is_empty() { "DNS from the network".to_string() } else { format!("DNS {}", servers.join(", ")) };
            Ok(("Saved".into(), detail))
        }
        Action::WifiRadio(on) => {
            run("networksetup", &["-setairportpower", &wifi_device()?, if *on { "on" } else { "off" }])?;
            Ok((format!("Wi-Fi {}", if *on { "on" } else { "off" }), String::new()))
        }
        Action::RevealPassword { .. } => unreachable!("handled in actions::run"),
    }
}

fn activate(uuid: &str, password: Option<&str>) -> Result<(), String> {
    if let Some(ssid) = uuid.strip_prefix("wifi:") {
        return join(ssid, password);
    }
    if let Some(svc) = uuid.strip_prefix("svc:") {
        networksetup_admin(&["-setnetworkserviceenabled", svc, "on"])?;
        return Ok(());
    }
    run("scutil", &["--nc", "start", uuid])?;
    // The VPN connects in the background. Wait for it like nmcli waits, so a failure shows.
    let end = Instant::now() + Duration::from_secs(40);
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(500));
        let status = run("scutil", &["--nc", "status", uuid]).unwrap_or_default();
        match status.lines().next().unwrap_or("").trim() {
            "Connected" => return Ok(()),
            "Disconnected" => return Err("The VPN did not connect.".into()),
            _ => {}
        }
    }
    Err("Timed out. The VPN did not answer.".into())
}

/// `networksetup -setairportnetwork` exits 0 even when the join fails, so its output decides.
/// The password is an argument here: macOS has no other way to pass it from the command line.
fn join(ssid: &str, password: Option<&str>) -> Result<(), String> {
    let dev = wifi_device()?;
    let mut args = vec!["-setairportnetwork", dev.as_str(), ssid];
    if let Some(p) = password {
        args.push(p);
    }
    let out = run("networksetup", &args)?;
    match join_error(&out) {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

fn join_error(out: &str) -> Option<String> {
    let t = out.trim();
    if t.is_empty() {
        return None;
    }
    if t.contains("Could not find network") {
        return Some("The network is not in range.".into());
    }
    if t.contains("-3900") || t.contains("-3905") || t.contains("password") {
        return Some("Wrong password, or the network asked for one.".into());
    }
    t.contains("Failed").then(|| t.lines().next().unwrap_or(t).trim_end_matches('.').to_string() + ".")
}

pub fn parse_services(text: &str) -> Vec<Service> {
    let mut out = Vec::new();
    let mut pending: Option<(String, bool)> = None;
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("(Hardware Port: ") {
            let Some((name, enabled)) = pending.take() else { continue };
            let rest = rest.trim_end_matches(')');
            let (port, device) = rest.split_once(", Device: ").unwrap_or((rest, ""));
            out.push(Service { name, port: port.to_string(), device: device.trim().to_string(), enabled });
        } else if let Some(rest) = line.strip_prefix("(*) ") {
            pending = Some((rest.to_string(), false));
        } else if line.starts_with('(')
            && let Some((num, name)) = line[1..].split_once(") ")
            && num.chars().all(|c| c.is_ascii_digit())
        {
            pending = Some((name.to_string(), true));
        }
    }
    out
}

#[derive(Debug, Default, PartialEq)]
pub struct Ifconfig {
    pub mac: Option<String>,
    pub ip4: Vec<String>,
    pub ip6: Vec<String>,
    pub active: bool,
}

/// Addresses in the `address/prefix` form that NetworkManager prints. Link-local IPv6 stays out.
pub fn parse_ifconfig(text: &str) -> Ifconfig {
    let mut out = Ifconfig::default();
    for line in text.lines().map(str::trim) {
        let f: Vec<&str> = line.split_whitespace().collect();
        match f.first().copied() {
            Some("ether") => out.mac = f.get(1).map(|m| m.to_uppercase()),
            Some("inet") => {
                let Some(ip) = f.get(1) else { continue };
                let prefix = f
                    .iter()
                    .position(|w| *w == "netmask")
                    .and_then(|i| f.get(i + 1))
                    .and_then(|m| u32::from_str_radix(m.trim_start_matches("0x"), 16).ok())
                    .map_or(32, u32::count_ones);
                out.ip4.push(format!("{ip}/{prefix}"));
            }
            Some("inet6") => {
                let Some(ip) = f.get(1).map(|i| i.split('%').next().unwrap_or(i)) else { continue };
                if ip.starts_with("fe80") {
                    continue;
                }
                let prefix = f.iter().position(|w| *w == "prefixlen").and_then(|i| f.get(i + 1)).unwrap_or(&"64");
                out.ip6.push(format!("{ip}/{prefix}"));
            }
            Some("status:") => out.active = f.get(1) == Some(&"active"),
            _ => {}
        }
    }
    out
}

/// The name servers of the first resolver, the one that answers ordinary lookups.
pub fn parse_scutil_dns(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.starts_with("resolver #2") {
            break;
        }
        if line.starts_with("nameserver[")
            && let Some((_, ip)) = line.split_once(" : ")
        {
            out.push(ip.trim().to_string());
        }
    }
    out
}

/// `networksetup -getdnsservers` prints one server per line, or a sentence when the list is empty.
pub fn parse_manual_dns(text: &str) -> Vec<String> {
    text.lines().map(str::trim).filter(|l| l.parse::<std::net::IpAddr>().is_ok()).map(String::from).collect()
}

pub fn parse_preferred(text: &str) -> Vec<String> {
    text.lines().skip(1).map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()
}

/// Lines like `* (Connected)  6C5E…  PPP --> L2TP  "Work"  [PPP:L2TP]`.
pub fn parse_vpns(text: &str) -> Vec<Profile> {
    text.lines()
        .filter_map(|line| {
            let open = line.find('(')?;
            let close = line[open..].find(')')? + open;
            let status = &line[open + 1..close];
            let uuid = line[close + 1..].split_whitespace().next()?.to_string();
            let q1 = line.find('"')?;
            let q2 = line[q1 + 1..].find('"')? + q1 + 1;
            let name = line[q1 + 1..q2].to_string();
            let state = match status {
                "Connected" => ActiveState::Activated,
                "Connecting" => ActiveState::Activating,
                "Disconnecting" => ActiveState::Deactivating,
                _ => ActiveState::Off,
            };
            let kind = if line.to_lowercase().contains("wireguard") { Kind::WireGuard } else { Kind::Vpn };
            Some(Profile { name, uuid, kind, device: None, state, autoconnect: false, last_used: 0 })
        })
        .collect()
}

/// `netstat -ibn` has one `<Link#n>` row per interface with its byte counters.
pub fn parse_netstat(text: &str) -> (u64, u64) {
    let mut lines = text.lines();
    let Some(head) = lines.next() else { return (0, 0) };
    let cols: Vec<&str> = head.split_whitespace().collect();
    let (Some(ib), Some(ob)) = (cols.iter().position(|c| *c == "Ibytes"), cols.iter().position(|c| *c == "Obytes")) else {
        return (0, 0);
    };
    let mut sum = (0, 0);
    for l in lines {
        let f: Vec<&str> = l.split_whitespace().collect();
        // A row with no address has one column fewer, so counters are read from the end.
        if f.len() < 4 || !f[0].starts_with("en") || !f.get(2).is_some_and(|n| n.starts_with("<Link#")) {
            continue;
        }
        let back = |i: usize| f.get(f.len() - (cols.len() - i)).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        sum.0 += back(ib);
        sum.1 += back(ob);
    }
    sum
}

/// The current network and the ones in range, from `system_profiler SPAirPortDataType -json`.
/// macOS gives no BSSID, so the list shows one entry per network name.
pub fn parse_profiler(text: &str) -> Scan {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return Scan::default() };
    let ifaces = v["SPAirPortDataType"][0]["spairport_airport_interfaces"].as_array().cloned().unwrap_or_default();
    let mut scan = Scan::default();
    for i in ifaces {
        if let Some(cur) = i.get("spairport_current_network_information") {
            let ap = ap_of(cur, true);
            scan.current = Some(ap.ssid.clone()).filter(|s| !s.is_empty());
            scan.aps.push(ap);
        }
        for n in i["spairport_airport_other_local_wireless_networks"].as_array().into_iter().flatten() {
            scan.aps.push(ap_of(n, false));
        }
    }
    scan.aps.retain(|a| !a.ssid.is_empty() && a.ssid != "<redacted>");
    scan
}

fn ap_of(n: &serde_json::Value, in_use: bool) -> Ap {
    let text = |k: &str| match &n[k] {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Number(x) => x.to_string(),
        _ => String::new(),
    };
    let chan_text = text("spairport_network_channel");
    let chan: u32 = chan_text.split_whitespace().next().and_then(|c| c.parse().ok()).unwrap_or(0);
    let band = if chan_text.contains("6GHz") {
        6
    } else if chan_text.contains("5GHz") || chan > 14 {
        5
    } else {
        2
    };
    let freq = match (band, chan) {
        (_, 0) => 0,
        (2, 14) => 2484,
        (2, c) => 2407 + 5 * c,
        (5, c) => 5000 + 5 * c,
        (_, c) => 5950 + 5 * c,
    };
    let dbm: i32 = text("spairport_signal_noise").split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(-100);
    let rate = text("spairport_network_rate");
    Ap {
        ssid: text("_name"),
        bssid: String::new(),
        chan,
        freq,
        rate: if rate.is_empty() { String::new() } else { format!("{rate} Mbit/s") },
        signal: (2 * (dbm + 100)).clamp(0, 100) as u8,
        security: security_text(&text("spairport_security_mode")),
        in_use,
    }
}

/// `spairport_security_mode_wpa2_personal` becomes `WPA2`, in the words `Security::parse` reads.
fn security_text(mode: &str) -> String {
    let m = mode.to_lowercase();
    if m.contains("enterprise") {
        "WPA2 802.1X".into()
    } else if m.contains("wpa3") {
        "WPA3 SAE".into()
    } else if m.contains("wpa2") {
        "WPA2".into()
    } else if m.contains("wpa") {
        "WPA1".into()
    } else if m.contains("wep") {
        "WEP".into()
    } else if m.contains("owe") {
        "OWE".into()
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_service_order() {
        let text = "An asterisk (*) denotes that a network service is disabled.\n\
                    (1) USB 10/100/1000 LAN\n(Hardware Port: USB 10/100/1000 LAN, Device: en7)\n\n\
                    (2) Wi-Fi\n(Hardware Port: Wi-Fi, Device: en0)\n\n\
                    (*) Thunderbolt Bridge\n(Hardware Port: Thunderbolt Bridge, Device: bridge0)\n\n\
                    (3) Work VPN\n(Hardware Port: L2TP, Device: )\n";
        let s = parse_services(text);
        assert_eq!(s.len(), 4);
        assert_eq!(s[0], Service { name: "USB 10/100/1000 LAN".into(), port: "USB 10/100/1000 LAN".into(), device: "en7".into(), enabled: true });
        assert!(s[1].is_wifi());
        assert!(!s[2].enabled && !s[2].is_wired());
        assert_eq!(s[3].device, "");
    }

    #[test]
    fn reads_ifconfig() {
        let text = "en0: flags=8863<UP> mtu 1500\n\tether a4:83:e7:00:11:22\n\
                    \tinet6 fe80::1%en0 prefixlen 64 secured scopeid 0xe\n\
                    \tinet 192.168.1.20 netmask 0xffffff00 broadcast 192.168.1.255\n\
                    \tinet6 2001:db8::5 prefixlen 64 autoconf secured\n\tstatus: active\n";
        let i = parse_ifconfig(text);
        assert_eq!(i.mac.as_deref(), Some("A4:83:E7:00:11:22"));
        assert_eq!(i.ip4, ["192.168.1.20/24"]);
        assert_eq!(i.ip6, ["2001:db8::5/64"]);
        assert!(i.active);
    }

    #[test]
    fn reads_dns_and_vpns() {
        let dns = "DNS configuration\n\nresolver #1\n  nameserver[0] : 192.168.1.1\n  nameserver[1] : 2001:db8::1\n\nresolver #2\n  nameserver[0] : 9.9.9.9\n";
        assert_eq!(parse_scutil_dns(dns), ["192.168.1.1", "2001:db8::1"]);
        assert!(parse_manual_dns("There aren't any DNS Servers set on Wi-Fi.").is_empty());
        assert_eq!(parse_manual_dns("1.1.1.1\n9.9.9.9\n"), ["1.1.1.1", "9.9.9.9"]);
        let vpn = "Available network connection services in the current set (*=enabled):\n\
                   * (Connected)      6C5E2C4A-1111 PPP --> L2TP       \"Work\"   [PPP:L2TP]\n\
                   * (Disconnected)   AB12-2222 VPN (com.wireguard.macos) \"wg home\" [VPN:com.wireguard.macos]\n";
        let v = parse_vpns(vpn);
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].name.as_str(), v[0].uuid.as_str(), v[0].state), ("Work", "6C5E2C4A-1111", ActiveState::Activated));
        assert_eq!(v[1].kind, Kind::WireGuard);
    }

    #[test]
    fn reads_netstat() {
        let text = "Name       Mtu   Network       Address            Ipkts Ierrs     Ibytes    Opkts Oerrs     Obytes  Coll\n\
                    lo0        16384 <Link#1>                         10     0       1000       10     0       1000     0\n\
                    en0        1500  <Link#11>   a4:83:e7:00:11:22  500     0     700000      400     0      90000     0\n\
                    en0        1500  192.168.1     192.168.1.20      500     -     700000      400     -      90000     -\n\
                    en7        1500  <Link#12>   a4:83:e7:00:11:23  5     0     300      4     0      100     0\n";
        assert_eq!(parse_netstat(text), (700_300, 90_100));
    }

    #[test]
    fn reads_system_profiler() {
        let text = r#"{"SPAirPortDataType":[{"spairport_airport_interfaces":[{"_name":"en0",
            "spairport_current_network_information":{"_name":"Home","spairport_network_channel":"36 (5GHz, 80MHz)",
              "spairport_network_rate":573,"spairport_security_mode":"spairport_security_mode_wpa2_personal",
              "spairport_signal_noise":"-50 dBm / -93 dBm"},
            "spairport_airport_other_local_wireless_networks":[{"_name":"Cafe","spairport_network_channel":6,
              "spairport_security_mode":"spairport_security_mode_none","spairport_signal_noise":"-80 dBm / -95 dBm"}]}]}]}"#;
        let s = parse_profiler(text);
        assert_eq!(s.current.as_deref(), Some("Home"));
        assert_eq!(s.aps.len(), 2);
        assert_eq!((s.aps[0].chan, s.aps[0].freq, s.aps[0].signal, s.aps[0].in_use), (36, 5180, 100, true));
        assert_eq!(Security::parse(&s.aps[0].security), Security::Personal);
        assert_eq!((s.aps[1].freq, s.aps[1].signal, s.aps[1].security.as_str()), (2437, 40, ""));
    }

    #[test]
    fn join_output_decides() {
        assert_eq!(join_error(""), None);
        assert_eq!(join_error("Could not find network Cafe.").as_deref(), Some("The network is not in range."));
        assert!(join_error("Failed to join network Home.\nError: -3900  The operation couldn't be completed.").unwrap().starts_with("Wrong password"));
    }
}
