//! Made-up servers for screenshots.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use crate::format;
use crate::model::{Health, Image, Kind, Port, Probe, Proc, Server};
use crate::probe;

struct Demo {
    kind: Kind,
    repo: &'static str,
    sub: &'static str,
    worktree: &'static str,
    branch: &'static str,
    framework: &'static str,
    port: u16,
    health: Health,
    status: u16,
    title: &'static str,
    cmd: &'static str,
    minutes: i64,
    lan: bool,
    /// The favicon color, or empty for a letter tile.
    color: &'static str,
}

const fn d(repo: &'static str, sub: &'static str, port: u16, title: &'static str) -> Demo {
    Demo {
        kind: Kind::Dev,
        repo,
        sub,
        worktree: "",
        branch: "main",
        framework: "Vite",
        port,
        health: Health::Up,
        status: 200,
        title,
        cmd: "node node_modules/vite/bin/vite.js dev",
        minutes: 60,
        lan: false,
        color: "",
    }
}

const LIST: &[Demo] = &[
    Demo {
        framework: "Next.js",
        minutes: 22,
        color: "#ea9a97",
        cmd: "node node_modules/next/dist/bin/next dev --port 3000",
        ..d("harbor-shop", "", 3000, "Harbor Shop, boat gear and rope")
    },
    Demo {
        framework: "Next.js",
        worktree: "fix-cart-total",
        branch: "fix-cart-total",
        minutes: 184,
        color: "#ea9a97",
        cmd: "node node_modules/next/dist/bin/next dev --port 3001",
        ..d("harbor-shop", "", 3001, "Harbor Shop, boat gear and rope")
    },
    Demo { minutes: 41, color: "#9ccfd8", lan: true, ..d("logbook", "apps/web", 5173, "Logbook") },
    Demo {
        framework: "Hono",
        health: Health::Error,
        status: 404,
        minutes: 41,
        cmd: "node --import tsx src/server.ts",
        ..d("logbook", "apps/api", 8787, "")
    },
    Demo {
        framework: "TanStack Start",
        worktree: "dark-mode",
        branch: "dark-mode",
        minutes: 9,
        color: "#9ccfd8",
        ..d("logbook", "apps/web", 5174, "Logbook")
    },
    Demo {
        framework: "Static files",
        minutes: 60 * 74,
        cmd: "python3 -m http.server 4000",
        ..d("sail-docs", "", 4000, "Sail docs, getting started")
    },
    Demo {
        framework: "Laravel",
        minutes: 60 * 27,
        color: "#f6c177",
        cmd: "php artisan serve --port=8000",
        branch: "develop",
        ..d("tide-tables", "", 8000, "Tide tables, log in")
    },
    Demo {
        framework: "Django",
        health: Health::Error,
        status: 500,
        minutes: 6,
        cmd: "python3 manage.py runserver 8001",
        ..d("weather-desk", "", 8001, "OperationalError at /")
    },
];

fn favicon(color: &str) -> Option<Arc<Image>> {
    if color.is_empty() {
        return None;
    }
    let svg = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'><path d='M12 2v14H4zM14 6l6 10h-6zM2 18h20l-3 4H5z' fill='{color}'/></svg>"
    );
    probe::decode_icon(svg.as_bytes()).map(Arc::new)
}

fn server(i: usize, x: &Demo) -> Server {
    let home = dirs::home_dir().unwrap_or_default();
    let mut cwd: PathBuf = home.join("Code").join(x.repo);
    if !x.worktree.is_empty() {
        cwd = cwd.join(".claude/worktrees").join(x.worktree);
    }
    let pid = 41_200 + i as i32 * 37;
    let answer = Probe {
        health: x.health,
        status: x.status,
        reason: match x.status {
            404 => "Not Found".into(),
            500 => "Internal Server Error".into(),
            _ => "OK".into(),
        },
        title: x.title.into(),
        server: if x.framework == "Next.js" { "Next.js".into() } else { String::new() },
        redirect: if x.framework == "Laravel" { "/login".into() } else { String::new() },
        host: None,
        incomplete: false,
        millis: 12 + i as u32 * 9,
        icon: favicon(x.color),
        at: Instant::now(),
    };
    let mut ports = vec![Port { port: x.port, host: "localhost".into(), lan: x.lan, probe: Some(answer.clone()) }];
    if x.sub == "apps/web" && x.worktree.is_empty() {
        let hmr = Probe {
            health: Health::Error,
            status: 426,
            reason: "Upgrade Required".into(),
            title: String::new(),
            icon: None,
            ..answer
        };
        ports.push(Port { port: 24678, host: "localhost".into(), lan: false, probe: Some(hmr) });
    }
    let mb = 1024 * 1024;
    let one =
        |n: i32, cmd: &str, rss: u64, depth| Proc { pid: pid + n, start: 0, cmd: cmd.into(), rss: rss * mb, depth };
    let mut procs = vec![one(0, x.cmd, 96 + i as u64 * 11, 0)];
    if x.cmd.starts_with("node") {
        procs = vec![
            one(0, "pnpm dev", 42, 0),
            one(12, x.cmd, 180 + i as u64 * 14, 1),
            one(25, "node_modules/@esbuild/linux-x64/bin/esbuild --service=0.28.2 --ping", 24, 2),
        ];
    }
    Server {
        key: format!("demo-{i}"),
        kind: x.kind,
        repo: x.repo.into(),
        sub: x.sub.into(),
        worktree: (!x.worktree.is_empty()).then(|| x.worktree.into()),
        branch: x.branch.into(),
        in_git: true,
        cwd: if x.sub.is_empty() { cwd } else { cwd.join(x.sub) },
        framework: x.framework.into(),
        ports,
        rss: procs.iter().map(|p| p.rss).sum(),
        procs,
        user: String::new(),
        container: None,
        started: format::now() - x.minutes * 60,
        cpu: 0.4 + i as f32 * 0.3,
        mine: true,
    }
}

pub fn servers() -> Vec<Server> {
    let mut v: Vec<Server> = LIST.iter().enumerate().map(|(i, x)| server(i, x)).collect();
    v.push(Server {
        key: "demo-db".into(),
        kind: Kind::Other,
        repo: "PostgreSQL".into(),
        sub: String::new(),
        worktree: None,
        branch: String::new(),
        in_git: false,
        cwd: PathBuf::new(),
        framework: String::new(),
        ports: vec![Port { port: 5432, host: "localhost".into(), lan: false, probe: None }],
        procs: Vec::new(),
        user: "postgres".into(),
        container: None,
        started: 0,
        cpu: 0.0,
        rss: 0,
        mine: false,
    });
    v
}
