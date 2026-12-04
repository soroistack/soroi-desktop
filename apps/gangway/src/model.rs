use std::path::PathBuf;

use crate::config::{Config, Opt};

/// Where Gangway found a host.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    Config,
    Tailscale,
    Lan,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Source::Config => "SSH config",
            Source::Tailscale => "Tailscale",
            Source::Lan => "Local network",
        }
    }

    fn prefix(self) -> &'static str {
        match self {
            Source::Config => "cfg",
            Source::Tailscale => "ts",
            Source::Lan => "lan",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reach {
    /// The port answered with an SSH banner.
    Up,
    /// It answered, but not with SSH.
    NotSsh,
    Down(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Probe {
    pub reach: Reach,
    pub ms: u32,
    /// "OpenSSH 9.6p1", from the banner.
    pub software: String,
    /// "Ubuntu", from the banner comment.
    pub os: String,
    /// The IP address that answered.
    pub addr: String,
}

#[derive(Clone, Debug)]
pub struct Host {
    /// Unique across sources: "cfg:web", "ts:pi".
    pub key: String,
    /// The name to type after `ssh`.
    pub alias: String,
    pub source: Source,
    pub hostname: String,
    /// Empty when ssh picks the local user name.
    pub user: String,
    pub port: u16,
    /// ProxyJump, or "" for a direct connection.
    pub jump: String,
    pub proxy_command: bool,
    /// The comment above the Host line, or what discovery knows (OS, service name).
    pub note: String,
    /// Every option that applies, in the order ssh reads them.
    pub opts: Vec<Opt>,
    pub file: Option<PathBuf>,
    pub line: usize,
    /// Tailscale tells whether a peer is online.
    pub online: Option<bool>,
    pub probe: Option<Probe>,
    /// ~/.ssh/known_hosts has a key for it.
    pub known: bool,
}

impl Host {
    pub fn new(source: Source, alias: &str, hostname: &str) -> Host {
        Host {
            key: format!("{}:{alias}", source.prefix()),
            alias: alias.to_string(),
            source,
            hostname: hostname.to_string(),
            user: String::new(),
            port: 22,
            jump: String::new(),
            proxy_command: false,
            note: String::new(),
            opts: Vec::new(),
            file: None,
            line: 0,
            online: None,
            probe: None,
            known: false,
        }
    }

    /// The hosts of an SSH config, with all options resolved.
    pub fn from_config(c: &Config) -> Vec<Host> {
        c.aliases()
            .into_iter()
            .map(|(alias, block)| {
                let r = c.resolve(&alias);
                let mut h = Host::new(Source::Config, &alias, r.get("hostname").unwrap_or(&alias));
                h.user = r.get("user").unwrap_or_default().to_string();
                h.port = r.get("port").and_then(|p| p.parse().ok()).unwrap_or(22);
                h.jump = r.set("proxyjump").unwrap_or_default().to_string();
                h.proxy_command = r.set("proxycommand").is_some();
                h.note = block.note.clone();
                h.opts = r.opts;
                h.file = Some(block.file.clone());
                h.line = block.line;
                h
            })
            .collect()
    }

    /// Hosts behind a jump host or a proxy command cannot be checked from here.
    pub fn direct(&self) -> bool {
        self.jump.is_empty() && !self.proxy_command
    }

    /// The arguments after `ssh`. A config host goes by its alias, so all its options apply.
    pub fn ssh_args(&self) -> Vec<String> {
        if self.source == Source::Config {
            return vec![self.alias.clone()];
        }
        let mut a = Vec::new();
        if self.port != 22 {
            a.extend(["-p".to_string(), self.port.to_string()]);
        }
        a.push(if self.user.is_empty() { self.hostname.clone() } else { format!("{}@{}", self.user, self.hostname) });
        a
    }

    /// The command to paste into a terminal.
    pub fn command(&self) -> String {
        format!("ssh {}", self.ssh_args().join(" "))
    }

    /// "user@host", with ":port" when it is not 22.
    pub fn address(&self) -> String {
        let mut s =
            if self.user.is_empty() { self.hostname.clone() } else { format!("{}@{}", self.user, self.hostname) };
        if self.port != 22 {
            s.push_str(&format!(":{}", self.port));
        }
        s
    }

    pub fn search_text(&self) -> String {
        format!("{} {} {} {} {}", self.alias, self.hostname, self.user, self.note, self.source.label()).to_lowercase()
    }

    pub fn is_up(&self) -> bool {
        self.probe.as_ref().is_some_and(|p| p.reach == Reach::Up)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub hosts: Vec<Host>,
    /// Config files that could not be read.
    pub problems: Vec<String>,
    pub config_path: PathBuf,
    /// Discovery still runs.
    pub discovering: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands() {
        let c = Config::from_text("Host web\n HostName 10.0.0.5\n User deploy\n Port 2200\n ProxyJump none\n");
        let h = &Host::from_config(&c)[0];
        assert_eq!(h.command(), "ssh web");
        assert_eq!(h.address(), "deploy@10.0.0.5:2200");
        assert!(h.direct());
        let mut lan = Host::new(Source::Lan, "pi.local", "pi.local");
        lan.port = 2222;
        assert_eq!(lan.command(), "ssh -p 2222 pi.local");
    }
}
