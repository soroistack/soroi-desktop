#[macro_use]
extern crate soroi_desktop_report;

mod actions;
mod addhost;
mod app;
mod client;
mod config;
mod demo;
mod format;
mod history;
mod model;
mod poller;
mod probe;
mod settings;
mod sources;
mod theme;
mod views;

use eframe::egui;
use model::{Host, Reach};
use serde_json::{Value, json};

const USAGE: &str = "usage: gangway [--theme <name>] [--filter <text>] [--select <host>] [--add] [--demo]
       gangway --list | --json [--no-check]
       gangway connect [-p port] [-l user] [user@]host

  --theme    system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
             catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --filter   Starts with this filter.
  --select   Starts with this host selected.
  --add      Opens the \"Add host\" form.
  --demo     Shows made-up hosts, for screenshots.
  --list     Prints the hosts as text and exits.
  --json     Prints the hosts as JSON and exits.
  --no-check Does not check the SSH ports for --list and --json.
  connect    Connects with the built-in SSH client, for systems without OpenSSH.

Keys: / filter, arrows select, Enter connect, Ctrl C copy the ssh command, P pin, E edit in the
config, N add a host, R read and check again.";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://3109965d8784cb123e72b9dd0ff6c855@monitor.soroi.dev/desktop-gangway";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("gangway", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("connect") {
        std::process::exit(client::main(&args[1..]));
    }
    let has = |f: &str| args.iter().any(|a| a == f);
    if has("-h") || has("--help") {
        println!("{USAGE}");
        return Ok(());
    }
    if has("-V") || has("--version") {
        println!("gangway {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if has("--list") || has("--json") {
        let s = settings::Settings::load();
        let opts = poller::Opts {
            demo: has("--demo"),
            check: s.check && !has("--no-check"),
            tailscale: s.tailscale,
            lan: s.lan && !cfg!(target_os = "macos"),
        };
        let snap = poller::once(opts);
        for p in &snap.problems {
            eprintln!("gangway: {p}");
        }
        if has("--json") {
            println!("{:#}", Value::Array(snap.hosts.iter().map(to_json).collect()));
        } else {
            list(&snap.hosts);
        }
        return Ok(());
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("gangway: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Gangway")
        .with_app_id("gangway")
        .with_inner_size([1120.0, 740.0])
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
    eframe::run_native("Gangway", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts)))))
        .map_err(|e| e.to_string())
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/gangway-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}

fn state(h: &Host) -> String {
    match &h.probe {
        Some(p) => match &p.reach {
            Reach::Up => format!("up {} ms", p.ms),
            Reach::NotSsh => "not ssh".into(),
            Reach::Down(why) => why.to_lowercase(),
        },
        None if !h.direct() => "via proxy".into(),
        None => "-".into(),
    }
}

/// `--list`: one line per host, in columns.
fn list(hosts: &[Host]) {
    if hosts.is_empty() {
        println!("No SSH hosts. Add Host blocks to ~/.ssh/config.");
        return;
    }
    let rows: Vec<[String; 5]> = hosts
        .iter()
        .map(|h| {
            let server = h.probe.as_ref().map_or(String::new(), |p| p.software.clone());
            [h.alias.clone(), h.address(), state(h), h.source.label().to_string(), server]
        })
        .collect();
    let head = ["HOST", "ADDRESS", "STATE", "FROM", "SERVER"].map(str::to_string);
    let all: Vec<&[String; 5]> = std::iter::once(&head).chain(&rows).collect();
    let w: Vec<usize> = (0..5).map(|i| all.iter().map(|r| r[i].chars().count()).max().unwrap_or(0)).collect();
    for r in all {
        let line: Vec<String> = r.iter().zip(&w).map(|(c, w)| format!("{c:<w$}", w = *w)).collect();
        println!("{}", line.join("  ").trim_end());
    }
}

fn to_json(h: &Host) -> Value {
    let probe = h.probe.as_ref().map(|p| {
        json!({
            "state": match &p.reach { Reach::Up => "up", Reach::NotSsh => "not-ssh", Reach::Down(_) => "down" },
            "reason": match &p.reach { Reach::Down(w) => Some(w.as_str()), _ => None },
            "ms": p.ms, "address": p.addr, "software": p.software, "os": p.os,
        })
    });
    json!({
        "name": h.alias, "source": h.source.label(), "hostname": h.hostname,
        "user": (!h.user.is_empty()).then_some(&h.user), "port": h.port,
        "jump": (!h.jump.is_empty()).then_some(&h.jump), "note": h.note, "command": h.command(),
        "file": h.file.as_ref().map(|f| f.display().to_string()), "line": (h.line > 0).then_some(h.line),
        "known_host_key": h.known, "online": h.online, "check": probe,
        "options": h.opts.iter().map(|o| json!([o.key, o.value])).collect::<Vec<_>>(),
    })
}
