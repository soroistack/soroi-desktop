//! What one connection needs, read from the SSH config the way OpenSSH reads it.

use std::path::PathBuf;

use crate::config::{Config, Resolved, expand_home};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strict {
    /// Ask before trusting a new host key.
    Ask,
    /// Trust a new key, refuse a changed one.
    AcceptNew,
    /// Refuse unknown keys.
    Yes,
    /// Trust new keys without asking. Changed keys are still refused.
    No,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tty {
    Auto,
    Yes,
    No,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub host: String,
    pub user: Option<String>,
    pub port: Option<u16>,
}

impl Target {
    /// `[user@]host[:port]`, as ProxyJump writes a hop.
    pub fn parse(s: &str) -> Target {
        let (user, rest) = match s.rsplit_once('@') {
            Some((u, r)) => (Some(u.to_string()), r),
            None => (None, s),
        };
        let (host, port) = match rest.rsplit_once(':') {
            Some((h, p))
                if p.parse::<u16>().is_ok() && (!h.contains(':') || h.starts_with('[') && h.ends_with(']')) =>
            {
                (h, p.parse().ok())
            }
            _ => (rest, None),
        };
        Target { host: host.trim_matches(['[', ']']).to_string(), user, port }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    /// The name as typed, used to pick config blocks.
    pub alias: String,
    pub hostname: String,
    pub port: u16,
    pub user: String,
    pub identities: Vec<PathBuf>,
    pub identities_only: bool,
    pub jumps: Vec<Target>,
    pub proxy_command: Option<String>,
    pub keepalive: Option<u64>,
    pub keepalive_max: usize,
    pub connect_timeout: u64,
    pub strict: Strict,
    pub known_hosts: PathBuf,
    pub remote_command: Option<String>,
    pub tty: Tty,
    /// Options the built-in client does not do.
    pub skipped: Vec<String>,
}

/// Options that need OpenSSH. They are named before connecting, so nothing fails without notice.
const NOT_BUILT_IN: [&str; 5] = ["LocalForward", "RemoteForward", "DynamicForward", "ForwardX11", "ControlMaster"];

impl Plan {
    pub fn new(cfg: &Config, t: &Target) -> Plan {
        let r = cfg.resolve(&t.host);
        let user = t.user.clone().or_else(|| r.get("user").map(String::from)).unwrap_or_else(local_user);
        let hostname = r.get("hostname").unwrap_or(&t.host).to_string();
        let port = t.port.or_else(|| r.get("port").and_then(|p| p.parse().ok())).unwrap_or(22);
        let proxy_command = r.set("proxycommand").map(|c| {
            c.replace("%h", &hostname).replace("%p", &port.to_string()).replace("%r", &user).replace("%%", "%")
        });
        let jumps =
            r.set("proxyjump").map(|j| j.split(',').map(|h| Target::parse(h.trim())).collect()).unwrap_or_default();
        let yes = |k: &str| r.get(k).is_some_and(|v| v.eq_ignore_ascii_case("yes"));
        let skipped = skipped(&r);
        Plan {
            alias: t.host.clone(),
            hostname,
            port,
            user,
            identities: r.all("identityfile").into_iter().map(expand_home).collect(),
            identities_only: yes("IdentitiesOnly"),
            jumps,
            proxy_command,
            keepalive: r.get("serveraliveinterval").and_then(|v| v.parse().ok()).filter(|v| *v > 0),
            keepalive_max: r.get("serveralivecountmax").and_then(|v| v.parse().ok()).unwrap_or(3),
            connect_timeout: r.get("connecttimeout").and_then(|v| v.parse().ok()).unwrap_or(15),
            strict: match r.get("stricthostkeychecking").map(str::to_ascii_lowercase).as_deref() {
                Some("yes") => Strict::Yes,
                Some("no" | "off") => Strict::No,
                Some("accept-new") => Strict::AcceptNew,
                _ => Strict::Ask,
            },
            known_hosts: r
                .set("userknownhostsfile")
                .and_then(|v| crate::config::words(v).into_iter().next())
                .map(|v| expand_home(&v))
                .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".ssh").join("known_hosts")),
            remote_command: r.set("remotecommand").map(String::from),
            tty: match r.get("requesttty").map(str::to_ascii_lowercase).as_deref() {
                Some("yes" | "force") => Tty::Yes,
                Some("no") => Tty::No,
                _ => Tty::Auto,
            },
            skipped,
        }
    }

    /// The identity files to try: the configured ones, else the usual names in ~/.ssh.
    /// Without IdentityFile, other private keys in ~/.ssh follow, as Wishlist tries them.
    pub fn key_files(&self) -> Vec<PathBuf> {
        if !self.identities.is_empty() {
            return self.identities.iter().filter(|p| p.is_file()).cloned().collect();
        }
        key_files_in(&dirs::home_dir().unwrap_or_default().join(".ssh"))
    }
}

/// Servers drop the connection after about 6 failed attempts. Keys after this many are not tried.
const MAX_KEYS: usize = 5;

fn key_files_in(ssh: &std::path::Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> =
        ["id_ed25519", "id_ecdsa", "id_rsa"].iter().map(|n| ssh.join(n)).filter(|p| p.is_file()).collect();
    let mut rest: Vec<PathBuf> = std::fs::read_dir(ssh)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && !out.contains(p) && is_private_key(p))
        .collect();
    rest.sort();
    out.extend(rest);
    out.truncate(MAX_KEYS);
    out
}

fn is_private_key(p: &std::path::Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 64];
    let n = std::fs::File::open(p).and_then(|mut f| f.read(&mut head)).unwrap_or(0);
    let head = String::from_utf8_lossy(&head[..n]);
    head.starts_with("-----BEGIN ") && head.contains("PRIVATE KEY-----")
}

/// The options of a host that the built-in client leaves out.
pub fn skipped(r: &Resolved) -> Vec<String> {
    let mut out: Vec<String> = NOT_BUILT_IN
        .iter()
        .filter(|k| r.set(k).is_some_and(|v| !v.eq_ignore_ascii_case("no")))
        .map(|k| k.to_string())
        .collect();
    if r.get("ForwardAgent").is_some_and(|v| v.eq_ignore_ascii_case("yes")) {
        out.push("ForwardAgent".into());
    }
    out
}

pub fn local_user() -> String {
    std::env::var("USER").or_else(|_| std::env::var("LOGNAME")).unwrap_or_else(|_| "root".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets() {
        assert_eq!(
            Target::parse("me@jump:2200"),
            Target { host: "jump".into(), user: Some("me".into()), port: Some(2200) }
        );
        assert_eq!(Target::parse("bastion"), Target { host: "bastion".into(), user: None, port: None });
        assert_eq!(Target::parse("[::1]:2222"), Target { host: "::1".into(), user: None, port: Some(2222) });
    }

    #[test]
    fn plans() {
        let c = Config::from_text(
            "Host web\n HostName 10.0.0.5\n User deploy\n ProxyJump a@j1:2,j2\n LocalForward 8080 localhost:80\n\
             StrictHostKeyChecking accept-new\n ServerAliveInterval 20\n ProxyCommand nc %h %p\n",
        );
        let p = Plan::new(&c, &Target { host: "web".into(), user: None, port: None });
        assert_eq!(p.hostname, "10.0.0.5");
        assert_eq!(p.user, "deploy");
        assert_eq!(p.jumps.len(), 2);
        assert_eq!(p.jumps[0].user.as_deref(), Some("a"));
        assert_eq!(p.strict, Strict::AcceptNew);
        assert_eq!(p.keepalive, Some(20));
        assert_eq!(p.proxy_command.as_deref(), Some("nc 10.0.0.5 22"));
        assert_eq!(p.skipped, ["LocalForward"]);
        let other = Plan::new(&c, &Target { host: "x".into(), user: Some("u".into()), port: Some(2) });
        assert_eq!((other.hostname.as_str(), other.user.as_str(), other.port), ("x", "u", 2));
    }

    #[test]
    fn other_private_keys_follow_the_usual_names() {
        let d = std::env::temp_dir().join(format!("gangway-keys-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("id_rsa"), "-----BEGIN OPENSSH PRIVATE KEY-----\n").unwrap();
        std::fs::write(d.join("work"), "-----BEGIN OPENSSH PRIVATE KEY-----\n").unwrap();
        std::fs::write(d.join("work.pub"), "ssh-ed25519 AAAA\n").unwrap();
        std::fs::write(d.join("config"), "Host x\n").unwrap();
        let names: Vec<String> =
            key_files_in(&d).iter().map(|p| p.file_name().unwrap().to_string_lossy().to_string()).collect();
        assert_eq!(names, ["id_rsa", "work"]);
        std::fs::remove_dir_all(d).unwrap();
    }
}
