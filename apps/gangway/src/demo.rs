//! Made-up hosts for screenshots. Nothing here exists.

use std::path::PathBuf;

use crate::config::Opt;
use crate::model::{Host, Probe, Reach, Snapshot, Source};

fn up(ms: u32, software: &str, os: &str, addr: &str) -> Option<Probe> {
    Some(Probe { reach: Reach::Up, ms, software: software.into(), os: os.into(), addr: addr.into() })
}

fn down(why: &str) -> Option<Probe> {
    Some(Probe {
        reach: Reach::Down(why.into()),
        ms: 0,
        software: String::new(),
        os: String::new(),
        addr: String::new(),
    })
}

fn host(alias: &str, hostname: &str, user: &str, line: usize, note: &str, probe: Option<Probe>) -> Host {
    let mut h = Host::new(Source::Config, alias, hostname);
    h.user = user.into();
    h.note = note.into();
    h.line = line;
    h.file = Some(dirs::home_dir().unwrap_or_default().join(".ssh/config"));
    h.probe = probe;
    h.known = true;
    h.opts =
        vec![Opt { key: "HostName".into(), value: hostname.into() }, Opt { key: "User".into(), value: user.into() }];
    h
}

pub fn snapshot() -> Snapshot {
    let mut web = host(
        "web-prod",
        "web-1.northwind.dev",
        "deploy",
        4,
        "Main site, behind Caddy",
        up(18, "OpenSSH 9.6p1", "Ubuntu", "203.0.113.24"),
    );
    web.opts.extend([
        Opt { key: "IdentityFile".into(), value: "~/.ssh/northwind".into() },
        Opt { key: "ServerAliveInterval".into(), value: "30".into() },
        Opt { key: "LocalForward".into(), value: "5433 localhost:5432".into() },
    ]);
    let mut db = host("db-prod", "10.20.0.7", "postgres", 11, "Postgres 17, reached through the bastion", None);
    db.jump = "bastion".into();
    db.opts.push(Opt { key: "ProxyJump".into(), value: "bastion".into() });
    let mut staging =
        host("staging", "staging.northwind.dev", "deploy", 17, "", up(24, "OpenSSH 9.2p1", "Debian", "203.0.113.31"));
    staging.port = 2222;
    staging.opts.push(Opt { key: "Port".into(), value: "2222".into() });
    let mut builder = host("build-box", "198.51.100.40", "ci", 30, "Old CI runner", down("No answer"));
    builder.known = false;
    let mut pi = Host::new(Source::Tailscale, "pi", "pi.tail4e2a.ts.net");
    pi.note = "Linux".into();
    pi.online = Some(true);
    pi.probe = up(41, "OpenSSH 9.2p1", "Raspbian", "100.101.2.3");
    let mut mini = Host::new(Source::Tailscale, "mac-mini", "mac-mini.tail4e2a.ts.net");
    mini.note = "macOS".into();
    mini.online = Some(false);
    mini.probe = down("Offline");
    let mut nas = Host::new(Source::Lan, "nas.local", "nas.local");
    nas.note = "NAS".into();
    nas.probe = up(3, "dropbear 2022.83", "", "192.168.1.9");
    Snapshot {
        hosts: vec![
            web,
            host("bastion", "jump.northwind.dev", "ops", 1, "", up(16, "OpenSSH 9.6p1", "Ubuntu", "203.0.113.2")),
            db,
            staging,
            host("home-lab", "192.168.1.20", "me", 23, "Proxmox", up(2, "OpenSSH 9.2p1", "Debian", "192.168.1.20")),
            builder,
            pi,
            mini,
            nas,
        ],
        problems: Vec::new(),
        config_path: PathBuf::from("~/.ssh/config"),
        discovering: false,
    }
}
