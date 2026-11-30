use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use crate::theme::Palette;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A server you started from a project or with a language runtime.
    Dev,
    /// A published port of a Docker container.
    Container,
    /// Databases, system services and desktop apps. Hidden by default.
    Other,
}

/// Premultiplied RGBA.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    /// Answers HTTP with a status below 400.
    Up,
    /// Answers HTTP with 400 or more.
    Error,
    /// Speaks TLS, so the page is at https.
    Tls,
    /// Accepts connections but speaks something else.
    NotHttp,
    /// Takes the connection and never answers, or refuses it.
    Silent,
}

#[derive(Clone, Debug)]
pub struct Probe {
    pub health: Health,
    /// The status of the page, after redirects on the same port.
    pub status: u16,
    pub reason: String,
    pub title: String,
    pub server: String,
    /// Where `/` redirects to, if it does.
    pub redirect: String,
    /// The virtual host that `/` redirects to on the same port.
    pub host: Option<String>,
    /// The page behind a redirect did not answer in time.
    pub incomplete: bool,
    pub millis: u32,
    pub icon: Option<Arc<Image>>,
    pub at: Instant,
}

#[derive(Clone, Debug)]
pub struct Port {
    pub port: u16,
    /// The host for the URL and for the probe.
    pub host: String,
    /// Other computers on the network can reach it.
    pub lan: bool,
    /// Set after the first probe. Ports of `Kind::Other` are not probed.
    pub probe: Option<Probe>,
}

impl Port {
    pub fn url(&self) -> String {
        let s = if self.probe.as_ref().is_some_and(|p| p.health == Health::Tls) { "https" } else { "http" };
        format!("{s}://{}", self.label())
    }

    /// Like the URL, without the scheme.
    pub fn label(&self) -> String {
        {
            let host = self.probe.as_ref().and_then(|p| p.host.as_ref()).unwrap_or(&self.host);
            format!("{host}:{}", self.port)
        }
    }

    /// Ports the kernel hands out at random. Tools use them for debuggers and internal sockets.
    pub fn ephemeral(&self) -> bool {
        self.port >= 32768
    }

    pub fn is_page(&self) -> bool {
        self.probe.as_ref().is_some_and(|p| matches!(p.health, Health::Up | Health::Error | Health::Tls))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Proc {
    pub pid: i32,
    /// Clock ticks since boot. With the PID it names one process for sure.
    pub start: u64,
    pub cmd: String,
    pub rss: u64,
    pub depth: usize,
}

#[derive(Clone, Debug)]
pub struct Server {
    pub key: String,
    pub kind: Kind,
    /// The repository or folder name, or the service name.
    pub repo: String,
    /// The folder inside the checkout, like "apps/web". Empty at its root.
    pub sub: String,
    /// The worktree name. `None` in the main checkout.
    pub worktree: Option<String>,
    pub branch: String,
    pub in_git: bool,
    pub cwd: PathBuf,
    pub framework: String,
    /// Best URL first.
    pub ports: Vec<Port>,
    /// The process tree, root first. Empty for containers and other users' processes.
    pub procs: Vec<Proc>,
    pub user: String,
    /// The container ID.
    pub container: Option<String>,
    /// Unix seconds. 0 if unknown.
    pub started: i64,
    /// Percent of one core.
    pub cpu: f32,
    pub rss: u64,
    pub mine: bool,
}

impl Server {
    pub fn main_port(&self) -> Option<&Port> {
        self.ports.first()
    }

    pub fn probe(&self) -> Option<&Probe> {
        self.main_port()?.probe.as_ref()
    }

    /// The row name: the app's folder in a monorepo, else the repository.
    pub fn name(&self) -> &str {
        match self.sub.rsplit('/').find(|s| !GENERIC.contains(s) && !s.is_empty()) {
            Some(s) => s,
            None => &self.repo,
        }
    }

    pub fn root_pid(&self) -> Option<i32> {
        self.procs.first().map(|p| p.pid)
    }

    /// The process that the user can stop.
    pub fn can_stop(&self) -> bool {
        self.container.is_some() || (self.mine && !self.procs.is_empty())
    }

    pub fn search_text(&self) -> String {
        let ports: Vec<String> = self.ports.iter().map(Port::label).collect();
        format!(
            "{} {} {} {} {} {} {} {}",
            self.repo,
            self.sub,
            self.worktree.as_deref().unwrap_or_default(),
            self.branch,
            self.framework,
            ports.join(" "),
            self.probe().map_or("", |p| p.title.as_str()),
            self.procs.first().map_or("", |p| p.cmd.as_str()),
        )
        .to_lowercase()
    }

    /// Puts the port with a page first, then the low ports, then the rest.
    pub fn sort_ports(&mut self) {
        self.ports.sort_by_key(|p| {
            let good = p.probe.as_ref().is_some_and(|x| matches!(x.health, Health::Up | Health::Tls));
            let titled = p.probe.as_ref().is_some_and(|x| !x.title.is_empty());
            (p.ephemeral(), !(good && titled), !good, !p.is_page(), p.port)
        });
    }
}

/// Folder names that say nothing about the project.
pub const GENERIC: &[&str] =
    &["app", "src", "server", "dist", "build", "public", "client", "bin", "out", "www", "htdocs"];

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub servers: Vec<Server>,
    pub system_theme: Option<Option<Palette>>,
}

#[cfg(test)]
pub fn test_server(repo: &str, sub: &str, port: u16) -> Server {
    Server {
        key: format!("{repo}-{port}"),
        kind: Kind::Dev,
        repo: repo.into(),
        sub: sub.into(),
        worktree: None,
        branch: "main".into(),
        in_git: true,
        cwd: PathBuf::new(),
        framework: "Vite".into(),
        ports: vec![Port { port, host: "localhost".into(), lan: false, probe: None }],
        procs: Vec::new(),
        user: String::new(),
        container: None,
        started: 0,
        cpu: 0.0,
        rss: 0,
        mine: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_skip_generic_folders() {
        assert_eq!(test_server("soroi", "apps/notes", 1).name(), "notes");
        assert_eq!(test_server("desktop", "site/dist/client", 1).name(), "site");
        assert_eq!(test_server("rada", "", 1).name(), "rada");
        assert_eq!(test_server("x", "server", 1).name(), "x");
    }

    #[test]
    fn page_port_comes_first() {
        let probe = |health, title: &str| {
            Some(Probe {
                health,
                status: 200,
                reason: String::new(),
                title: title.into(),
                server: String::new(),
                redirect: String::new(),
                host: None,
                incomplete: false,
                millis: 1,
                icon: None,
                at: Instant::now(),
            })
        };
        let mut s = test_server("a", "", 40000);
        s.ports[0].probe = probe(Health::Up, "debug");
        let port = |port, probe| Port { port, host: "localhost".into(), lan: false, probe };
        s.ports.push(port(24678, probe(Health::Error, "")));
        s.ports.push(port(8000, probe(Health::Up, "Shop")));
        s.sort_ports();
        assert_eq!(s.ports.iter().map(|p| p.port).collect::<Vec<_>>(), vec![8000, 24678, 40000]);
    }
}
