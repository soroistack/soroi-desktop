#![cfg_attr(target_os = "macos", allow(dead_code))]

use std::net::IpAddr;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::Duration;

use eframe::egui;

use crate::model::Security;
use crate::nm;

/// Seconds `nmcli` waits for a connection to come up.
const WAIT: &str = "40";

#[derive(Clone, Debug)]
pub enum Action {
    Activate { uuid: String, name: String },
    /// Activates a saved profile with a new password, for example after the old one stopped working.
    ActivateWithPassword { uuid: String, name: String, password: String, wep: bool },
    Join { ssid: String, security: Security, password: Option<String>, hidden: bool },
    /// Turns on a wired port that has no profile yet. NetworkManager makes one.
    ActivateDevice { device: String },
    Deactivate { uuid: String, name: String },
    Forget { uuid: String, name: String },
    SetAutoconnect { uuid: String, on: bool },
    SetMetered { uuid: String, on: bool, device: Option<String> },
    SetDns { uuid: String, servers: Vec<String>, device: Option<String> },
    WifiRadio(bool),
    RevealPassword { uuid: String },
}

impl Action {
    /// The list row that shows a spinner while the action runs.
    pub fn busy_key(&self) -> Option<String> {
        match self {
            Action::Activate { uuid, .. } | Action::ActivateWithPassword { uuid, .. } | Action::Deactivate { uuid, .. } => {
                Some(uuid.clone())
            }
            Action::Join { ssid, .. } => Some(ssid.clone()),
            Action::ActivateDevice { device } => Some(device.clone()),
            _ => None,
        }
    }

    pub fn busy_label(&self) -> &'static str {
        match self {
            Action::Deactivate { .. } => "Disconnecting",
            _ => "Connecting",
        }
    }
}

pub struct Outcome {
    pub ok: bool,
    pub title: String,
    pub detail: String,
    pub busy_key: Option<String>,
    /// A saved password, from `RevealPassword`.
    pub secret: Option<(String, String)>,
    /// The connect step failed on the password. The app asks for it again.
    pub ask_password: Option<Action>,
}

/// Runs the action on its own thread. Connecting can take up to 40 s and the window must stay live.
pub fn spawn(ctx: egui::Context, tx: Sender<Outcome>, action: Action, demo: bool) {
    thread::spawn(move || {
        let out = if demo { fake(&action) } else { run(&action) };
        let _ = tx.send(out);
        ctx.request_repaint();
    });
}

fn outcome(action: &Action, result: Result<(String, String), String>) -> Outcome {
    let busy_key = action.busy_key();
    match result {
        Ok((title, detail)) => Outcome { ok: true, title, detail, busy_key, secret: None, ask_password: None },
        Err(e) => {
            let wrong_password = e.starts_with("Wrong password");
            let ask_password = match action {
                Action::Activate { uuid, name } if wrong_password => {
                    Some(Action::ActivateWithPassword { uuid: uuid.clone(), name: name.clone(), password: String::new(), wep: false })
                }
                Action::ActivateWithPassword { .. } | Action::Join { .. } if wrong_password => Some(action.clone()),
                _ => None,
            };
            Outcome { ok: false, title: failed_title(action), detail: e, busy_key, secret: None, ask_password }
        }
    }
}

fn failed_title(action: &Action) -> String {
    match action {
        Action::Activate { name, .. } | Action::ActivateWithPassword { name, .. } => format!("Cannot connect to {name}"),
        Action::Join { ssid, .. } => format!("Cannot join {ssid}"),
        Action::ActivateDevice { device } => format!("Cannot connect {device}"),
        Action::Deactivate { name, .. } => format!("Cannot disconnect {name}"),
        Action::Forget { name, .. } => format!("Cannot forget {name}"),
        Action::WifiRadio(on) => format!("Cannot turn Wi-Fi {}", if *on { "on" } else { "off" }),
        Action::RevealPassword { .. } => "Cannot read the password".into(),
        _ => "Cannot save the setting".into(),
    }
}

#[cfg(target_os = "macos")]
fn run(action: &Action) -> Outcome {
    if let Action::RevealPassword { uuid } = action {
        return match crate::mac::reveal(uuid) {
            Ok(secret) => {
                let mut o = outcome(action, Ok((String::new(), String::new())));
                o.secret = Some((uuid.clone(), secret));
                o
            }
            Err(e) => outcome(action, Err(e)),
        };
    }
    outcome(action, crate::mac::execute(action))
}

#[cfg(not(target_os = "macos"))]
fn run(action: &Action) -> Outcome {
    if let Action::RevealPassword { uuid } = action {
        return match nm::run(&["-s", "-g", "802-11-wireless-security.psk,802-11-wireless-security.wep-key0", "connection", "show", "uuid", uuid]) {
            Ok(text) => {
                let secret = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").to_string();
                let mut o = outcome(action, Ok((String::new(), String::new())));
                o.secret = Some((uuid.clone(), secret));
                o
            }
            Err(e) => outcome(action, Err(e)),
        };
    }
    outcome(action, execute(action))
}

fn execute(action: &Action) -> Result<(String, String), String> {
    match action {
        Action::Activate { uuid, name } => {
            nm::run(&["-w", WAIT, "connection", "up", "uuid", uuid])?;
            Ok(("Connected".into(), name.clone()))
        }
        Action::ActivateWithPassword { uuid, name, password, wep } => {
            nm::run_with_input(&["-w", WAIT, "connection", "up", "uuid", uuid, "passwd-file", "/dev/stdin"], Some(&secret_line(password, *wep)))?;
            Ok(("Connected".into(), name.clone()))
        }
        Action::Join { ssid, security, password, hidden } => join(ssid, *security, password.as_deref(), *hidden),
        Action::ActivateDevice { device } => {
            nm::run(&["-w", WAIT, "device", "connect", device])?;
            Ok(("Connected".into(), device.clone()))
        }
        Action::Deactivate { uuid, name } => {
            nm::run(&["connection", "down", "uuid", uuid])?;
            Ok(("Disconnected".into(), name.clone()))
        }
        Action::Forget { uuid, name } => {
            nm::run(&["connection", "delete", "uuid", uuid])?;
            Ok(("Forgot".into(), name.clone()))
        }
        Action::SetAutoconnect { uuid, on } => {
            nm::run(&["connection", "modify", "uuid", uuid, "connection.autoconnect", yes_no(*on)])?;
            Ok(("Saved".into(), format!("Connect automatically {}", if *on { "on" } else { "off" })))
        }
        Action::SetMetered { uuid, on, device } => {
            nm::run(&["connection", "modify", "uuid", uuid, "connection.metered", if *on { "yes" } else { "unknown" }])?;
            reapply(device);
            Ok(("Saved".into(), if *on { "Metered: apps hold back big downloads".into() } else { "Not metered".into() }))
        }
        Action::SetDns { uuid, servers, device } => {
            set_dns(uuid, servers)?;
            reapply(device);
            let detail = if servers.is_empty() { "DNS from the network".to_string() } else { format!("DNS {}", servers.join(", ")) };
            Ok(("Saved".into(), detail))
        }
        Action::WifiRadio(on) => {
            nm::run(&["radio", "wifi", if *on { "on" } else { "off" }])?;
            Ok((format!("Wi-Fi {}", if *on { "on" } else { "off" }), String::new()))
        }
        Action::RevealPassword { .. } => unreachable!("handled in run"),
    }
}

/// Open networks join in one step. Secured ones get a profile first, then connect with the password on stdin.
/// A failed first connect removes that profile again, so a typo leaves no broken entry behind.
fn join(ssid: &str, security: Security, password: Option<&str>, hidden: bool) -> Result<(String, String), String> {
    if security == Security::Enterprise {
        return Err("This network needs an enterprise sign-in. Uplink cannot set that up yet.".into());
    }
    let hidden_arg = if hidden { "yes" } else { "no" };
    let Some(password) = password.filter(|_| security.needs_password()) else {
        nm::run(&["-w", WAIT, "device", "wifi", "connect", ssid, "hidden", hidden_arg])?;
        return Ok(("Connected".into(), ssid.to_string()));
    };
    let wep = security == Security::Wep;
    let mut add = vec!["connection", "add", "type", "wifi", "con-name", ssid, "ssid", ssid, "802-11-wireless.hidden", hidden_arg];
    if wep {
        add.extend(["wifi-sec.key-mgmt", "none", "wifi-sec.wep-key-type", "2"]);
    } else {
        add.extend(["wifi-sec.key-mgmt", "wpa-psk"]);
    }
    let uuid = nm::added_uuid(&nm::run(&add)?).ok_or("NetworkManager did not return the new profile")?;
    let up = nm::run_with_input(&["-w", WAIT, "connection", "up", "uuid", &uuid, "passwd-file", "/dev/stdin"], Some(&secret_line(password, wep)));
    if let Err(e) = up {
        let _ = nm::run(&["connection", "delete", "uuid", &uuid]);
        return Err(e);
    }
    Ok(("Connected".into(), ssid.to_string()))
}

fn secret_line(password: &str, wep: bool) -> String {
    let key = if wep { "802-11-wireless-security.wep-key0" } else { "802-11-wireless-security.psk" };
    format!("{key}:{password}\n")
}

fn set_dns(uuid: &str, servers: &[String]) -> Result<(), String> {
    let mut v4 = Vec::new();
    let mut v6 = Vec::new();
    for s in servers {
        match s.parse::<IpAddr>() {
            Ok(IpAddr::V4(_)) => v4.push(s.as_str()),
            Ok(IpAddr::V6(_)) => v6.push(s.as_str()),
            Err(_) => return Err(format!("{s} is not an IP address")),
        }
    }
    let custom = yes_no(!servers.is_empty());
    let (v4, v6) = (v4.join(","), v6.join(","));
    // Custom DNS ignores the servers from DHCP on both IPv4 and IPv6, or lookups can still go to the network's DNS.
    nm::run(&[
        "connection", "modify", "uuid", uuid, "ipv4.dns", &v4, "ipv4.ignore-auto-dns", custom, "ipv6.dns", &v6, "ipv6.ignore-auto-dns", custom,
    ])?;
    Ok(())
}

/// Applies changed settings to a live connection without reconnecting. It fails quietly when the profile is not active.
fn reapply(device: &Option<String>) {
    if let Some(d) = device {
        let _ = nm::run(&["device", "reapply", d]);
    }
}

fn yes_no(on: bool) -> &'static str {
    if on { "yes" } else { "no" }
}

pub fn parse_dns(text: &str) -> Result<Vec<String>, String> {
    let servers: Vec<String> = text.split([',', ' ', '\n']).map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
    for s in &servers {
        s.parse::<IpAddr>().map_err(|_| format!("{s} is not an IP address"))?;
    }
    Ok(servers)
}

/// Demo mode only shows what would happen.
fn fake(action: &Action) -> Outcome {
    thread::sleep(Duration::from_millis(900));
    match action {
        Action::RevealPassword { uuid } => {
            let mut o = outcome(action, Ok((String::new(), String::new())));
            o.secret = Some((uuid.clone(), "correct-horse-battery".into()));
            o
        }
        Action::Join { password: Some(p), .. } if p == "wrong" => outcome(action, Err("Wrong password, or the network asked for one.".into())),
        _ => outcome(action, execute_fake(action)),
    }
}

fn execute_fake(action: &Action) -> Result<(String, String), String> {
    Ok(match action {
        Action::Activate { name, .. } | Action::ActivateWithPassword { name, .. } => ("Connected".into(), name.clone()),
        Action::Join { ssid, .. } => ("Connected".into(), ssid.clone()),
        Action::ActivateDevice { device } => ("Connected".into(), device.clone()),
        Action::Deactivate { name, .. } => ("Disconnected".into(), name.clone()),
        Action::Forget { name, .. } => ("Forgot".into(), name.clone()),
        Action::WifiRadio(on) => (format!("Wi-Fi {}", if *on { "on" } else { "off" }), String::new()),
        _ => ("Saved".into(), String::new()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dns_list_parses_and_rejects_names() {
        assert_eq!(parse_dns("1.1.1.1, 9.9.9.9 2606:4700::1111").unwrap(), vec!["1.1.1.1", "9.9.9.9", "2606:4700::1111"]);
        assert!(parse_dns("").unwrap().is_empty());
        assert_eq!(parse_dns("1.1.1.1, dns.google").unwrap_err(), "dns.google is not an IP address");
    }

    #[test]
    fn a_wrong_password_asks_again() {
        let a = Action::Activate { uuid: "u".into(), name: "Home".into() };
        let o = outcome(&a, Err("Wrong password, or the network asked for one.".into()));
        assert!(matches!(o.ask_password, Some(Action::ActivateWithPassword { .. })));
        let o = outcome(&a, Err("Timed out. The network did not answer.".into()));
        assert!(o.ask_password.is_none());
    }

    #[test]
    fn password_goes_to_the_right_key() {
        assert_eq!(secret_line("p:w", false), "802-11-wireless-security.psk:p:w\n");
        assert_eq!(secret_line("abc", true), "802-11-wireless-security.wep-key0:abc\n");
    }
}
