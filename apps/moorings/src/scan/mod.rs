pub mod docker;
pub mod framework;
pub mod git;
#[cfg(target_os = "macos")]
mod mac;
mod macparse;
pub mod procs;
pub mod sockets;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::model::{GENERIC, Kind, Port, Proc, Server};
use procs::Info;
use sockets::Socket;

/// docker ps is slow, so it runs less often than the scan.
const DOCKER_EVERY: Duration = Duration::from_secs(10);

/// Task runners that start a server as a child. They belong to the server's tree.
const RUNNERS: &[&str] =
    &["npm", "pnpm", "yarn", "fnm", "make", "cargo", "just", "task", "composer", "uv", "poetry", "air", "foreman"];

const SERVICES: &[(u16, &str)] = &[
    (22, "SSH"),
    (53, "DNS"),
    (631, "Printing"),
    (1025, "Mail catcher"),
    (3306, "MySQL or MariaDB"),
    (5432, "PostgreSQL"),
    (5433, "PostgreSQL"),
    (6379, "Redis or Valkey"),
    (9200, "Elasticsearch"),
    (11211, "Memcached"),
    (27017, "MongoDB"),
];

pub struct Scanner {
    inodes: HashSet<u64>,
    owners: HashMap<u64, Vec<i32>>,
    /// CPU ticks of each PID at the last scan.
    ticks: HashMap<i32, u64>,
    at: Option<Instant>,
    docker: Vec<docker::Container>,
    docker_at: Option<Instant>,
    boot: i64,
    hz: u64,
    uid: u32,
}

impl Scanner {
    pub fn new() -> Scanner {
        Scanner {
            inodes: HashSet::new(),
            owners: HashMap::new(),
            ticks: HashMap::new(),
            at: None,
            docker: Vec::new(),
            docker_at: None,
            boot: procs::boot_time(),
            hz: procs::ticks_per_second(),
            uid: procs::my_uid(),
        }
    }

    /// Runs on the next scan again, also inside `DOCKER_EVERY`.
    pub fn forget(&mut self) {
        self.docker_at = None;
        self.inodes.clear();
    }

    pub fn scan(&mut self) -> Vec<Server> {
        let socks = sockets::read();
        let inodes: HashSet<u64> = socks.iter().map(|s| s.inode).collect();
        // Reading every process's files is the slow part, so it runs only when a socket came or went.
        if inodes != self.inodes {
            self.owners = procs::owners(&inodes);
            self.inodes = inodes;
        }
        if self.docker_at.is_none_or(|t| t.elapsed() > DOCKER_EVERY) {
            self.docker = docker::read().unwrap_or_default();
            self.docker_at = Some(Instant::now());
        }
        let all = procs::all();
        let secs = self.at.map(|t| t.elapsed().as_secs_f32());
        let mut out = self.servers(&socks, &all);
        for s in &mut out {
            let now: u64 = s.procs.iter().filter_map(|p| Some(all.get(&p.pid)?.ticks)).sum();
            let before: u64 =
                s.procs.iter().filter_map(|p| Some(*self.ticks.get(&p.pid).unwrap_or(&all.get(&p.pid)?.ticks))).sum();
            if let Some(secs) = secs.filter(|s| *s > 0.1) {
                s.cpu = now.saturating_sub(before) as f32 / self.hz as f32 / secs * 100.0;
            }
        }
        self.ticks = all.values().map(|i| (i.pid, i.ticks)).collect();
        self.at = Some(Instant::now());
        out
    }

    fn servers(&self, socks: &[Socket], all: &HashMap<i32, Info>) -> Vec<Server> {
        // Sockets by the root of their process tree. Sockets without a readable owner stand alone.
        let mut trees: BTreeMap<i32, Vec<(&Socket, i32)>> = BTreeMap::new();
        let mut unknown: BTreeMap<(u32, u16), Vec<&Socket>> = BTreeMap::new();
        for s in socks {
            let pids = self.owners.get(&s.inode).map(Vec::as_slice).unwrap_or_default();
            // Workers share the socket of their parent. The topmost holder is the owner.
            let owner = pids.iter().copied().find(|p| all.get(p).is_some_and(|i| !pids.contains(&i.ppid)));
            match owner {
                Some(o) => trees.entry(climb(o, all, self.uid)).or_default().push((s, o)),
                None => unknown.entry((s.uid, s.port)).or_default().push(s),
            }
        }
        let mut out: Vec<Server> = trees.into_iter().filter_map(|(root, v)| self.tree_server(root, &v, all)).collect();
        let published: HashSet<u16> = self.docker.iter().flat_map(|c| c.ports.iter().map(|p| p.1)).collect();
        for ((uid, port), v) in unknown {
            if published.contains(&port) {
                continue;
            }
            let repo = SERVICES.iter().find(|(p, _)| *p == port).map_or("System service", |(_, n)| n);
            out.push(Server {
                key: format!("u{uid}-{port}"),
                repo: repo.into(),
                ports: ports(&v),
                user: procs::user(uid),
                ..blank(Kind::Other)
            });
        }
        out.extend(self.docker.iter().filter(|c| !c.ports.is_empty()).map(container));
        out.sort_by(|a, b| {
            let k = |s: &Server| {
                (s.kind == Kind::Other, s.repo.to_lowercase(), s.worktree.clone(), s.sub.clone(), s.ports[0].port)
            };
            k(a).cmp(&k(b))
        });
        out
    }

    fn tree_server(&self, root: i32, socks: &[(&Socket, i32)], all: &HashMap<i32, Info>) -> Option<Server> {
        let top = all.get(&root)?;
        let owner = all.get(&socks.iter().min_by_key(|(s, _)| (s.port >= 32768, s.port))?.1)?;
        let list: Vec<&Socket> = socks.iter().map(|(s, _)| *s).collect();
        let ports = ports(&list);
        let tree = procs::tree(root, all);
        let infos: Vec<&Info> = std::iter::once(owner)
            .chain(tree.iter().filter_map(|(p, _)| all.get(p)).filter(|i| i.pid != owner.pid))
            .collect();
        let dir = project_dir(owner);
        let home = dirs::home_dir().unwrap_or_default();
        let checkout = git::find(&dir).filter(|c| c.top != home);
        let project = checkout.as_ref().map_or(dir.as_path(), |c| c.top.as_path());
        let kind = kind(owner, project, self.uid, &ports);
        let framework = if kind == Kind::Dev { framework::detect(&infos, &dir, project) } else { String::new() };
        let procs: Vec<Proc> = tree
            .iter()
            .filter_map(|(p, depth)| {
                let i = all.get(p)?;
                Some(Proc { pid: i.pid, start: i.start, cmd: i.cmd(), rss: i.rss, depth: *depth })
            })
            .collect();
        let mut s = Server {
            key: format!("p{root}-{}", top.start),
            ports,
            framework,
            cwd: dir.clone(),
            user: procs::user(owner.uid),
            started: self.boot + (top.start / self.hz) as i64,
            rss: procs.iter().map(|p| p.rss).sum(),
            procs,
            mine: owner.uid == self.uid,
            ..blank(kind)
        };
        if kind == Kind::Other {
            s.repo = app_name(owner);
            s.cwd = owner.cwd.clone();
            return Some(s);
        }
        match checkout {
            Some(c) => {
                s.sub = dir.strip_prefix(&c.top).map(|p| p.display().to_string()).unwrap_or_default();
                (s.repo, s.worktree, s.branch, s.in_git) = (c.repo, c.worktree, c.branch, true);
            }
            None if dir == home || dir.as_os_str().is_empty() => s.repo = s.framework.clone(),
            None => s.repo = folder_name(&dir),
        }
        Some(s)
    }
}

fn blank(kind: Kind) -> Server {
    Server {
        key: String::new(),
        kind,
        repo: String::new(),
        sub: String::new(),
        worktree: None,
        branch: String::new(),
        in_git: false,
        cwd: PathBuf::new(),
        framework: String::new(),
        ports: Vec::new(),
        procs: Vec::new(),
        user: String::new(),
        container: None,
        started: 0,
        cpu: 0.0,
        rss: 0,
        mine: false,
    }
}

fn container(c: &docker::Container) -> Server {
    let project = if c.project.is_empty() { c.name.clone() } else { c.project.clone() };
    let ports = c
        .ports
        .iter()
        .map(|(a, p)| {
            let ip = a.parse().unwrap_or(IpAddr::from([0, 0, 0, 0]));
            Port { port: *p, host: host(ip), lan: !ip.is_loopback(), probe: None }
        })
        .collect();
    Server {
        key: format!("c{}", c.id),
        repo: project,
        sub: if c.project.is_empty() { String::new() } else { c.name.clone() },
        cwd: PathBuf::from(&c.workdir),
        framework: c.image.clone(),
        ports,
        container: Some(c.id.clone()),
        ..blank(Kind::Container)
    }
}

fn host(ip: IpAddr) -> String {
    let localhost = [IpAddr::from([127, 0, 0, 1]), IpAddr::from([0u16, 0, 0, 0, 0, 0, 0, 1])];
    match ip {
        _ if ip.is_unspecified() || localhost.contains(&ip) => "localhost".into(),
        IpAddr::V4(v) => v.to_string(),
        IpAddr::V6(v) => format!("[{v}]"),
    }
}

/// One entry per port. The same port on IPv4 and IPv6 is one port.
fn ports(socks: &[&Socket]) -> Vec<Port> {
    let mut by: BTreeMap<u16, Port> = BTreeMap::new();
    for s in socks {
        let h = host(s.ip);
        let p = by.entry(s.port).or_insert(Port { port: s.port, host: h.clone(), lan: false, probe: None });
        p.lan |= !s.ip.is_loopback();
        if h == "localhost" {
            p.host = h;
        }
    }
    let mut v: Vec<Port> = by.into_values().collect();
    v.sort_by_key(|p| (p.ephemeral(), p.port));
    v
}

/// The top of the server's own process tree: the parents that only exist to run it, like `npm run dev`.
fn climb(owner: i32, all: &HashMap<i32, Info>, uid: u32) -> i32 {
    let mut cur = owner;
    while let Some(i) = all.get(&cur) {
        let Some(parent) = all.get(&i.ppid) else { break };
        if runs_child(parent, i, uid) {
            cur = parent.pid;
            continue;
        }
        // npm starts scripts through `sh -c`.
        let via_shell = parent.args.get(1).is_some_and(|a| a == "-c") && parent.cwd == i.cwd;
        match all.get(&parent.ppid).filter(|g| via_shell && runs_child(g, i, uid)) {
            Some(g) => cur = g.pid,
            None => break,
        }
    }
    cur
}

fn runs_child(parent: &Info, child: &Info, uid: u32) -> bool {
    let exe = parent.exe_name();
    // An agent or an editor that started the server is not part of it.
    let agent = parent.args.iter().take(3).any(|a| a.contains("claude") && !a.contains("/worktrees/"));
    parent.uid == uid
        && parent.pid > 1
        && !agent
        && parent.cwd == child.cwd
        && (framework::runtime(exe).is_some() || RUNNERS.contains(&exe))
}

fn kind(owner: &Info, project: &Path, uid: u32, ports: &[Port]) -> Kind {
    let runtime = framework::runtime(owner.exe_name()).is_some();
    let built_here = project.components().count() > 2 && owner.exe.starts_with(project);
    let go_run = owner.exe.to_string_lossy().contains("go-build");
    let installed = script(owner).is_some_and(|s| ["/usr", "/opt", "/run"].iter().any(|d| s.starts_with(d)));
    let dev = owner.uid == uid && (runtime || built_here || go_run) && !installed;
    if dev && ports.iter().any(|p| !p.ephemeral()) { Kind::Dev } else { Kind::Other }
}

/// The program file of an interpreter, if the command line has its full path.
fn script(i: &Info) -> Option<PathBuf> {
    i.args
        .iter()
        .skip(1)
        .filter(|a| a.starts_with('/') && !a.contains("/node_modules/"))
        .map(PathBuf::from)
        .find(|p| p.is_file())
}

/// Where the project is. A script outside the working folder's project counts more than the working folder.
fn project_dir(i: &Info) -> PathBuf {
    if let Some(n) = i.args.iter().position(|a| a == "--directory")
        && let Some(d) = i.args.get(n + 1)
    {
        return i.cwd.join(d);
    }
    let Some(s) = script(i) else { return i.cwd.clone() };
    let top = git::find(&i.cwd).map_or_else(|| i.cwd.clone(), |c| c.top);
    match s.parent() {
        Some(p) if !s.starts_with(&top) => p.to_path_buf(),
        _ => i.cwd.clone(),
    }
}

fn folder_name(dir: &Path) -> String {
    let names = dir.ancestors().filter_map(|a| a.file_name()?.to_str());
    names.into_iter().find(|n| !GENERIC.contains(n)).unwrap_or("unknown").to_string()
}

/// A readable name for a program that is not a dev server.
fn app_name(i: &Info) -> String {
    let exe = i.exe_name();
    // Claude Code installs one binary per version, named after the version.
    if exe.starts_with(|c: char| c.is_ascii_digit()) {
        let parts: Vec<&str> = i.exe.iter().filter_map(|p| p.to_str()).collect();
        if let Some(n) = parts.iter().rev().skip(1).find(|p| **p != "versions") {
            return n.to_string();
        }
    }
    if !exe.is_empty() {
        return exe.to_string();
    }
    let arg0 = i.args.first().map_or("", String::as_str);
    let word = arg0.split([':', ' ']).next().unwrap_or_default();
    word.rsplit('/').next().unwrap_or_default().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(pid: i32, ppid: i32, exe: &str, cwd: &str, args: &[&str]) -> (i32, Info) {
        let args = args.iter().map(|a| a.to_string()).collect();
        (pid, Info { pid, ppid, uid: 1000, exe: exe.into(), cwd: cwd.into(), args, ..Info::default() })
    }

    #[test]
    fn climbs_to_the_runner_and_stops_at_shells_and_agents() {
        let all = HashMap::from([
            info(5, 1, "/opt/claude/versions/2.1", "/p", &["claude"]),
            info(10, 5, "/usr/bin/bash", "/p", &["bash", "-c", "npm run dev"]),
            info(11, 10, "/usr/bin/node", "/p", &["npm run dev"]),
            info(12, 11, "/usr/bin/sh", "/p", &["sh", "-c", "vite"]),
            info(13, 12, "/usr/bin/node", "/p", &["node", "/p/node_modules/.bin/vite"]),
            info(20, 11, "/usr/bin/node", "/p/apps/web", &["node", "server.js"]),
            info(30, 10, "/usr/bin/node", "/p", &["node", "/usr/lib/claude/cli.js"]),
            info(31, 30, "/usr/bin/node", "/p", &["node", "x.js"]),
        ]);
        assert_eq!(climb(13, &all, 1000), 11);
        assert_eq!(climb(20, &all, 1000), 20);
        assert_eq!(climb(31, &all, 1000), 31);
    }

    #[test]
    fn one_port_for_both_ip_versions() {
        let sock = |ip: &str, port| Socket { ip: ip.parse().unwrap(), port, uid: 0, inode: 1 };
        let (a, b, c) = (sock("::1", 3000), sock("0.0.0.0", 3000), sock("127.0.0.53", 53));
        let v = ports(&[&a, &b, &c]);
        assert_eq!((v[1].host.as_str(), v[1].lan, v[0].host.as_str()), ("localhost", true, "127.0.0.53"));
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].url(), "http://127.0.0.53:53");
    }

    #[test]
    fn dev_servers_only() {
        let port = |port| [Port { port, host: "localhost".into(), lan: false, probe: None }];
        let k = |exe: &str, p| {
            kind(&info(1, 0, exe, "/home/me/shop", &["x"]).1, Path::new("/home/me/shop"), 1000, &port(p))
        };
        assert_eq!(k("/usr/bin/node", 3000), Kind::Dev);
        assert_eq!(k("/usr/bin/node", 40000), Kind::Other);
        assert_eq!(k("/home/me/shop/target/debug/api", 3000), Kind::Dev);
        assert_eq!(k("/usr/lib/slack/slack", 3000), Kind::Other);
    }

    #[test]
    fn folder_names() {
        assert_eq!(folder_name(Path::new("/home/me/.cache/before-after/app")), "before-after");
        let i = info(1, 0, "/home/me/.local/share/claude/versions/2.1.3", "/", &[]).1;
        assert_eq!(app_name(&i), "claude");
    }
}
