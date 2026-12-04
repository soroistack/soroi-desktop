//! Peers of the Tailscale network, from `tailscale status --json`.

use std::time::Duration;

use serde_json::Value;

use crate::model::{Host, Source};

pub fn hosts() -> Vec<Host> {
    if !super::on_path("tailscale") {
        return Vec::new();
    }
    super::run("tailscale", &["status", "--json"], Duration::from_secs(4)).map(|t| parse(&t)).unwrap_or_default()
}

pub fn parse(text: &str) -> Vec<Host> {
    let Ok(v) = serde_json::from_str::<Value>(text) else { return Vec::new() };
    let Some(peers) = v.get("Peer").and_then(Value::as_object) else { return Vec::new() };
    let mut out: Vec<Host> = peers
        .values()
        .filter_map(|p| {
            let dns = p.get("DNSName").and_then(Value::as_str).unwrap_or_default().trim_end_matches('.');
            let ip = p.get("TailscaleIPs").and_then(|a| a.get(0)).and_then(Value::as_str).unwrap_or_default();
            let name = p.get("HostName").and_then(Value::as_str).unwrap_or_default();
            let alias = dns.split('.').next().filter(|s| !s.is_empty()).unwrap_or(name).to_lowercase();
            let target = if dns.is_empty() { ip } else { dns };
            if alias.is_empty() || target.is_empty() {
                return None;
            }
            let mut h = Host::new(Source::Tailscale, &alias, target);
            let online = p.get("Online").and_then(Value::as_bool).unwrap_or(false);
            h.online = Some(online);
            let os = p.get("OS").and_then(Value::as_str).unwrap_or_default();
            h.note = match os {
                "linux" => "Linux",
                "macOS" => "macOS",
                "windows" => "Windows",
                "android" => "Android",
                "iOS" => "iOS",
                other => other,
            }
            .to_string();
            Some(h)
        })
        .collect();
    out.sort_by(|a, b| b.online.cmp(&a.online).then(a.alias.cmp(&b.alias)));
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn peers() {
        let text = r#"{"Self":{"HostName":"me"},"Peer":{
            "a":{"HostName":"Pi","DNSName":"pi.tail1234.ts.net.","TailscaleIPs":["100.64.0.2"],"OS":"linux","Online":true},
            "b":{"HostName":"phone","DNSName":"","TailscaleIPs":["100.64.0.3"],"OS":"android","Online":false}}}"#;
        let hs = super::parse(text);
        assert_eq!(hs.len(), 2);
        assert_eq!(hs[0].alias, "pi");
        assert_eq!(hs[0].hostname, "pi.tail1234.ts.net");
        assert_eq!(hs[0].note, "Linux");
        assert_eq!(hs[1].hostname, "100.64.0.3");
        assert_eq!(hs[1].online, Some(false));
    }
}
