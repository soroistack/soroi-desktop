//! IP addresses and DNS servers of the active connections, read and changed through NetworkManager's `nmcli`.

use std::net::IpAddr;
use std::process::Command;
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Network {
    pub connections: Vec<Connection>,
    /// The address of a DNS service on this computer that every lookup goes to first.
    pub local_dns: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Connection {
    pub name: String,
    /// None when another program made the connection. NetworkManager cannot change its DNS.
    pub uuid: Option<String>,
    pub device: String,
    pub kind: String,
    pub ip4: Vec<String>,
    pub ip6: Vec<String>,
    /// The DNS servers in use.
    pub dns: Vec<String>,
    /// The DNS servers set by hand. Empty means automatic.
    pub own_dns: Vec<String>,
}

/// Runs `nmcli` in the C locale, so states and errors are in English.
fn nmcli(args: &[&str]) -> Result<String, String> {
    let out = Command::new("nmcli").args(args).env("LC_ALL", "C").output().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "NetworkManager is not installed.".to_string(),
        _ => format!("cannot run nmcli: {e}"),
    })?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let first = err.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("nmcli failed");
        return Err(first.strip_prefix("Error: ").unwrap_or(first).to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn read() -> Result<Network, String> {
    let fields = "GENERAL.DEVICE,GENERAL.TYPE,GENERAL.STATE,GENERAL.CONNECTION,GENERAL.CON-UUID,IP4.ADDRESS,IP4.DNS,IP6.ADDRESS,IP6.DNS";
    let mut connections = parse_devices(&nmcli(&["-t", "-f", fields, "device", "show"])?);
    let uuids: Vec<String> = connections.iter().filter_map(|c| c.uuid.clone()).collect();
    if !uuids.is_empty() {
        let mut args = vec!["-t", "-f", "connection.uuid,ipv4.dns,ipv6.dns", "connection", "show"];
        args.extend(uuids.iter().flat_map(|u| ["uuid", u]));
        add_own_dns(&mut connections, &nmcli(&args)?);
    }
    let local_dns = local_dns(&std::fs::read_to_string("/etc/resolv.conf").unwrap_or_default());
    Ok(Network { connections, local_dns })
}

/// Splits `nmcli show` output into records of key and value. A blank line ends a record. Keys lose their `[n]`.
fn records(text: &str) -> Vec<Vec<(&str, &str)>> {
    text.split("\n\n")
        .map(|rec| {
            rec.lines()
                .filter_map(|l| l.split_once(':'))
                .filter(|(_, v)| !v.is_empty() && *v != "--")
                .map(|(k, v)| (k.split('[').next().unwrap_or(k), v))
                .collect()
        })
        .collect()
}

fn parse_devices(text: &str) -> Vec<Connection> {
    let mut out = Vec::new();
    for rec in records(text) {
        let mut c = Connection::default();
        let mut state = "";
        let ip = |v: &str| v.split('/').next().unwrap_or(v).to_string();
        for (k, v) in rec {
            match k {
                "GENERAL.DEVICE" => c.device = v.into(),
                "GENERAL.TYPE" => c.kind = v.into(),
                "GENERAL.STATE" => state = v,
                "GENERAL.CONNECTION" => c.name = v.into(),
                "GENERAL.CON-UUID" => c.uuid = Some(v.into()),
                "IP4.ADDRESS" => c.ip4.push(ip(v)),
                "IP6.ADDRESS" if !v.starts_with("fe80:") => c.ip6.push(ip(v)),
                "IP4.DNS" | "IP6.DNS" => c.dns.push(v.into()),
                _ => {}
            }
        }
        // VPN programs like Tailscale make their own tunnel. Other external devices are container bridges.
        let external = state == "100 (connected (externally))" && matches!(c.kind.as_str(), "tun" | "wireguard");
        if external {
            c.uuid = None;
        }
        if c.kind == "loopback" || (state != "100 (connected)" && !external) {
            continue;
        }
        c.kind = match c.kind.as_str() {
            "wifi" => "Wi-Fi".into(),
            "ethernet" => "Wired".into(),
            "tun" => "VPN".into(),
            "wireguard" => "WireGuard".into(),
            "gsm" => "Mobile".into(),
            _ => c.kind,
        };
        out.push(c);
    }
    out
}

fn add_own_dns(connections: &mut [Connection], text: &str) {
    for rec in records(text) {
        let Some((_, uuid)) = rec.iter().find(|(k, _)| *k == "connection.uuid") else { continue };
        let Some(c) = connections.iter_mut().find(|c| c.uuid.as_deref() == Some(uuid)) else { continue };
        let lists = rec.iter().filter(|(k, _)| matches!(*k, "ipv4.dns" | "ipv6.dns"));
        c.own_dns = lists.flat_map(|(_, v)| v.split(',')).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    }
}

/// The local DNS service in resolv.conf. systemd-resolved (127.0.0.53) does not count: it asks the connection's servers.
fn local_dns(resolv: &str) -> Option<String> {
    let mut servers = resolv.lines().filter_map(|l| l.trim().strip_prefix("nameserver")).map(str::trim);
    let first = servers.next()?;
    let local = first.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback()) && !matches!(first, "127.0.0.53" | "127.0.0.54");
    local.then(|| first.to_string())
}

pub fn parse_dns(text: &str) -> Result<Vec<String>, String> {
    let servers = text.split([',', ' ']).map(str::trim).filter(|s| !s.is_empty());
    servers.map(|s| s.parse::<IpAddr>().map(|_| s.to_string()).map_err(|_| format!("{s} is not an IP address"))).collect()
}

/// The `nmcli` arguments that set DNS servers, or go back to automatic when the list is empty.
fn dns_args(uuid: &str, servers: &[String]) -> Vec<String> {
    let (v6, v4): (Vec<&str>, Vec<&str>) = servers.iter().map(String::as_str).partition(|s| s.contains(':'));
    let (v4, v6) = (v4.join(","), v6.join(","));
    // Own servers turn off the network's servers for IPv4 and IPv6 both, or lookups can still go there.
    let ignore = if servers.is_empty() { "no" } else { "yes" };
    ["connection", "modify", "uuid", uuid, "ipv4.dns", &v4, "ipv4.ignore-auto-dns", ignore, "ipv6.dns", &v6, "ipv6.ignore-auto-dns", ignore]
        .map(String::from)
        .to_vec()
}

/// Saves the DNS servers and applies them without a reconnect. Returns a note when they start later.
pub fn set_dns(uuid: &str, device: &str, servers: &[String]) -> Result<String, String> {
    let args = dns_args(uuid, servers);
    nmcli(&args.iter().map(String::as_str).collect::<Vec<_>>())?;
    Ok(match nmcli(&["device", "reapply", device]) {
        Ok(_) => String::new(),
        Err(_) => "Reconnect to use the new DNS servers".into(),
    })
}

/// Asks Cloudflare which address this computer has on the internet. By IP, so it works with broken DNS too.
pub fn public_ip() -> Result<String, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(8))).build().into();
    let mut res = agent.get("https://1.1.1.1/cdn-cgi/trace").call().map_err(|_| "No answer from the internet.")?;
    let text = res.body_mut().read_to_string().map_err(|_| "No answer from the internet.")?;
    text.lines().find_map(|l| l.strip_prefix("ip=")).map(String::from).ok_or_else(|| "The answer had no address.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_active_connections() {
        let text = "GENERAL.DEVICE:wlan0\nGENERAL.TYPE:wifi\nGENERAL.STATE:100 (connected)\nGENERAL.CONNECTION:Home: 5G\nGENERAL.CON-UUID:u1\n\
                    IP4.ADDRESS[1]:192.168.1.20/24\nIP4.DNS[1]:192.168.1.1\nIP6.ADDRESS[1]:2001:db8::5/64\nIP6.ADDRESS[2]:fe80::1/64\nIP6.DNS[1]:fe80::1\n\n\
                    GENERAL.DEVICE:lo\nGENERAL.TYPE:loopback\nGENERAL.STATE:100 (connected (externally))\nGENERAL.CONNECTION:lo\nGENERAL.CON-UUID:u2\n\n\
                    GENERAL.DEVICE:tailscale0\nGENERAL.TYPE:tun\nGENERAL.STATE:100 (connected (externally))\nGENERAL.CONNECTION:tailscale0\nGENERAL.CON-UUID:u3\nIP4.ADDRESS[1]:100.64.0.2/32\n\n\
                    GENERAL.DEVICE:docker0\nGENERAL.TYPE:bridge\nGENERAL.STATE:100 (connected (externally))\nGENERAL.CONNECTION:docker0\nGENERAL.CON-UUID:u4\n\n\
                    GENERAL.DEVICE:eth0\nGENERAL.TYPE:ethernet\nGENERAL.STATE:20 (unavailable)\nGENERAL.CONNECTION:\nGENERAL.CON-UUID:\n";
        let mut c = parse_devices(text);
        add_own_dns(&mut c, "connection.uuid:u1\nipv4.dns:1.1.1.1,9.9.9.9\nipv6.dns:2606:4700::1111\n");
        assert_eq!(c.iter().map(|c| c.device.as_str()).collect::<Vec<_>>(), ["wlan0", "tailscale0"]);
        assert_eq!((c[0].name.as_str(), c[0].kind.as_str(), c[0].uuid.as_deref()), ("Home: 5G", "Wi-Fi", Some("u1")));
        assert_eq!((&c[0].ip4[..], &c[0].ip6[..]), (&["192.168.1.20".to_string()][..], &["2001:db8::5".to_string()][..]));
        assert_eq!(c[0].dns, ["192.168.1.1", "fe80::1"]);
        assert_eq!(c[0].own_dns, ["1.1.1.1", "9.9.9.9", "2606:4700::1111"]);
        assert_eq!(c[1].uuid, None);
    }

    #[test]
    fn dns_changes_and_back_to_automatic() {
        let servers = parse_dns("1.1.1.1, 9.9.9.9 2606:4700::1111").unwrap();
        assert_eq!(
            dns_args("u1", &servers).join(" "),
            "connection modify uuid u1 ipv4.dns 1.1.1.1,9.9.9.9 ipv4.ignore-auto-dns yes ipv6.dns 2606:4700::1111 ipv6.ignore-auto-dns yes"
        );
        assert_eq!(
            dns_args("u1", &parse_dns(" ").unwrap()).join("|"),
            "connection|modify|uuid|u1|ipv4.dns||ipv4.ignore-auto-dns|no|ipv6.dns||ipv6.ignore-auto-dns|no"
        );
        assert_eq!(parse_dns("1.1.1.1, dns.google").unwrap_err(), "dns.google is not an IP address");
    }

    #[test]
    fn finds_a_local_dns_service() {
        assert_eq!(local_dns("# x\nnameserver 127.0.0.1\n").as_deref(), Some("127.0.0.1"));
        assert_eq!(local_dns("nameserver 127.0.0.53\n"), None);
        assert_eq!(local_dns("nameserver 192.168.1.1\nnameserver 127.0.0.1\n"), None);
    }
}
