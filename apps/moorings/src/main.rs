#[macro_use]
extern crate soroi_desktop_report;

mod actions;
mod app;
mod demo;
mod format;
mod model;
mod poller;
mod probe;
mod scan;
mod settings;
mod theme;
mod views;

use eframe::egui;
use model::{Health, Kind, Server};
use serde_json::{Value, json};

const USAGE: &str = "usage: moorings [--theme <name>] [--all] [--filter <text>] [--select <port or name>] [--demo]

  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --all     Shows databases, system services and desktop apps too.
  --filter  Starts with this filter.
  --select  Starts with this port or server selected.
  --demo    Shows made-up servers, for screenshots.
  --list    Prints the servers as text and exits. --all works here too.
  --json    Prints the servers as JSON and exits.

Keys: / filter, arrows select, Enter open, Ctrl C copy the URL, F folder, T terminal,
Delete twice stop, A all ports, R ask again.";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://64aef5395803e6ffd2f5f5b7cb38fff0@monitor.soroi.dev/desktop-moorings";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("moorings", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    if has("-h") || has("--help") {
        println!("{USAGE}");
        return Ok(());
    }
    if has("-V") || has("--version") {
        println!("moorings {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if has("--list") || has("--json") {
        let servers: Vec<Server> =
            poller::once().into_iter().filter(|s| has("--all") || s.kind != Kind::Other).collect();
        if has("--json") {
            println!("{:#}", Value::Array(servers.iter().map(to_json).collect()));
        } else {
            list(&servers);
        }
        return Ok(());
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("moorings: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Moorings")
        .with_app_id("moorings")
        .with_inner_size([1180.0, 780.0])
        .with_min_inner_size([480.0, 480.0]);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let viewport = crate::theme::window::viewport(viewport);
    let mut native = eframe::NativeOptions { viewport, ..Default::default() };
    if opts.screenshot.is_some() {
        // Without vsync the app renders on a hidden workspace too.
        native.glow_options.vsync = false;
    }
    eframe::run_native("Moorings", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts)))))
        .map_err(|e| e.to_string())
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/moorings-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}

fn state(s: &Server) -> String {
    match s.probe() {
        None => "-".into(),
        Some(p) => match p.health {
            Health::Up | Health::Error => p.status.to_string(),
            Health::Tls => "https".into(),
            Health::NotHttp => "not http".into(),
            Health::Silent => "no answer".into(),
        },
    }
}

fn place(s: &Server) -> String {
    let mut v = s.repo.clone();
    if !s.sub.is_empty() {
        v.push_str(&format!("/{}", s.sub));
    }
    if let Some(w) = &s.worktree {
        v.push_str(&format!(" ({w})"));
    }
    v
}

/// `--list`: one line per server, in columns.
fn list(servers: &[Server]) {
    if servers.is_empty() {
        println!("No dev servers run.");
        return;
    }
    let now = format::now();
    let rows: Vec<[String; 7]> = servers
        .iter()
        .map(|s| {
            let p = s.main_port();
            let cell = |v: String| if v.is_empty() { "-".to_string() } else { v };
            [
                p.map_or("-".into(), |p| p.url()),
                state(s),
                place(s),
                cell(s.framework.clone()),
                if s.started > 0 { format::short_age(s.started, now) } else { "-".into() },
                s.root_pid().map_or("-".into(), |p| p.to_string()),
                s.probe().map_or(String::new(), |p| p.title.clone()),
            ]
        })
        .collect();
    let head = ["URL", "STATE", "PROJECT", "TOOL", "UP", "PID", "TITLE"].map(str::to_string);
    let all: Vec<&[String; 7]> = std::iter::once(&head).chain(&rows).collect();
    let w: Vec<usize> = (0..7).map(|i| all.iter().map(|r| r[i].chars().count()).max().unwrap_or(0)).collect();
    for r in all {
        let line: Vec<String> = r.iter().zip(&w).map(|(c, w)| format!("{c:<w$}", w = *w)).collect();
        println!("{}", line.join("  ").trim_end());
    }
}

fn to_json(s: &Server) -> Value {
    let ports: Vec<Value> = s
        .ports
        .iter()
        .map(|p| {
            let x = p.probe.as_ref();
            json!({
                "port": p.port, "url": p.url(), "lan": p.lan, "page": p.is_page(),
                "status": x.map(|x| x.status).filter(|n| *n > 0), "title": x.map(|x| &x.title),
            })
        })
        .collect();
    json!({
        "name": s.name(), "repo": s.repo, "folder": s.sub, "worktree": s.worktree, "branch": s.branch,
        "cwd": s.cwd, "tool": s.framework, "state": state(s), "url": s.main_port().map(|p| p.url()),
        "ports": ports, "pid": s.root_pid(), "pids": s.procs.iter().map(|p| p.pid).collect::<Vec<_>>(),
        "started": s.started, "memory": s.rss, "container": s.container,
        "kind": match s.kind { Kind::Dev => "dev", Kind::Container => "container", Kind::Other => "other" },
    })
}
