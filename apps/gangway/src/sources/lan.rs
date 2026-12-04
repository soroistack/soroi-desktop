//! SSH servers that announce themselves on the local network, from Avahi.

use std::time::Duration;

use crate::model::{Host, Source};

pub fn hosts() -> Vec<Host> {
    if !super::on_path("avahi-browse") {
        return Vec::new();
    }
    super::run("avahi-browse", &["-tprk", "_ssh._tcp"], Duration::from_secs(5)).map(|t| parse(&t)).unwrap_or_default()
}

/// Resolved lines look like `=;eth0;IPv4;Pi;_ssh._tcp;local;pi.local;192.168.1.5;22;`.
pub fn parse(text: &str) -> Vec<Host> {
    let mut out: Vec<Host> = Vec::new();
    for line in text.lines() {
        let f: Vec<&str> = line.split(';').collect();
        if f.len() < 9 || f[0] != "=" {
            continue;
        }
        let (proto, name, host, port) = (f[2], unescape(f[3]), f[6], f[8]);
        if host.is_empty() {
            continue;
        }
        let ipv4 = proto == "IPv4";
        if let Some(old) = out.iter_mut().find(|h| h.alias == host) {
            // One host shows once per interface and protocol. IPv4 wins.
            if ipv4 && old.note.ends_with("IPv6") {
                old.note = name.clone();
            }
            continue;
        }
        let mut h = Host::new(Source::Lan, host, host);
        h.port = port.parse().unwrap_or(22);
        h.note = if ipv4 { name } else { format!("{name}, IPv6") };
        out.push(h);
    }
    out.sort_by(|a, b| a.alias.cmp(&b.alias));
    out
}

/// Avahi writes special characters as `\ddd` in decimal.
fn unescape(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && b.get(i + 1..i + 4).is_some_and(|d| d.iter().all(u8::is_ascii_digit)) {
            let n: u32 = s[i + 1..i + 4].parse().unwrap_or(0);
            out.push(n.min(255) as u8);
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

#[cfg(test)]
mod tests {
    #[test]
    fn avahi_lines() {
        let text = "+;eth0;IPv4;Pi;_ssh._tcp;local\n\
            =;eth0;IPv6;Pi;_ssh._tcp;local;pi.local;fe80::1;22;\n\
            =;eth0;IPv4;Pi;_ssh._tcp;local;pi.local;192.168.1.5;22;\n\
            =;wlan0;IPv4;NAS\\032box;_ssh._tcp;local;nas.local;192.168.1.9;2222;\n";
        let hs = super::parse(text);
        assert_eq!(hs.len(), 2);
        assert_eq!(hs[0].alias, "nas.local");
        assert_eq!(hs[0].port, 2222);
        assert_eq!(hs[0].note, "NAS box");
        assert_eq!(hs[1].note, "Pi");
    }
}
