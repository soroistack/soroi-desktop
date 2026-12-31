#[macro_use]
extern crate soroi_desktop_report;

mod app;
mod demo;
mod format;
mod http;
mod preview;
mod server;
mod service;
mod settings;
mod smtp;
mod store;
mod tables;
mod theme;
mod views;

use eframe::egui;
use serde_json::{Value, json};
use server::Listen;
use settings::Settings;
use store::Store;

const USAGE: &str = "usage: mailroom [--theme <name>] [--search <text>] [--tab preview|text|html|headers|source] [--demo]
       mailroom --serve | --list | --json | --clear | --show <id>

Catches the mail your local apps send over SMTP and keeps it instead of sending it.

  --serve   Catches mail without a window, for a login service. A window opened
            later shows the same mail. The window's switch sets this service up.
  --list    Prints the caught mail as text and exits.
  --json    Prints the caught mail as JSON and exits.
  --show    Prints one mail: its headers, its text and its links.
  --clear   Deletes every caught mail and exits.
  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --search  Starts with this search.
  --demo    Shows made-up mail, for screenshots. Does not listen.

Ports and the number of kept mails are in ~/.config/mailroom/settings.

Keys: / search, arrows or J K select, O or Enter open in browser, 1-4 tabs,
U read or unread, D or Delete delete.";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://83d739aa6d2ea6f2464f068b3206f11c@monitor.soroi.dev/desktop-mailroom";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("mailroom", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    if has("-h") || has("--help") {
        println!("{USAGE}");
        return Ok(());
    }
    if has("-V") || has("--version") {
        println!("mailroom {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if has("--serve") {
        return serve();
    }
    if let Some(id) = args.iter().position(|a| a == "--show").map(|i| args.get(i + 1)) {
        let id = id.ok_or("--show needs a mail id")?;
        let st = Store::open(store::default_dir());
        let m = st.load(id).ok_or("no mail with this id; mailroom --list shows them")?;
        let s = &m.summary;
        let addrs = |v: &[store::Addr]| v.iter().map(|a| a.full()).collect::<Vec<_>>().join(", ");
        println!("From: {}\nTo: {}\nSubject: {}", s.from.full(), addrs(&s.to), s.subject);
        if !s.cc.is_empty() {
            println!("Cc: {}", addrs(&s.cc));
        }
        // Some apps send HTML as the text part.
        let html = m.html.clone().or_else(|| store::looks_like_html(&m.text).then(|| m.text.clone()));
        let text = match &html {
            Some(h) if store::looks_like_html(&m.text) || m.text.trim().is_empty() => mail_parser::html_to_text(h),
            _ => m.text.clone(),
        };
        println!("\n{}", text.trim());
        if let Some(html) = &html {
            let links: Vec<&str> = html.split("href=\"").skip(1).filter_map(|r| r.split('"').next()).filter(|l| l.starts_with("http")).collect();
            if !links.is_empty() {
                println!("\nLinks:\n{}", links.join("\n"));
            }
        }
        for p in m.files() {
            println!("Attachment: {}", p.name);
        }
        return Ok(());
    }
    if has("--list") || has("--json") || has("--clear") {
        let mut st = Store::open(store::default_dir());
        if has("--clear") {
            println!("Deleted {}.", format::count(st.remove_all(), "mail"));
        } else if has("--json") {
            let all: Vec<Value> = st.list().iter().map(to_json).collect();
            println!("{:#}", Value::Array(all));
        } else {
            list(&st.list());
        }
        return Ok(());
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("mailroom: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Mailroom")
        .with_app_id("mailroom")
        .with_inner_size([1200.0, 780.0])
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
    eframe::run_native("Mailroom", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts)))))
        .map_err(|e| e.to_string())
}

/// `--serve`: both listeners in the foreground until killed. A taken port is tried again every
/// two seconds, so the service takes over when the window closes.
fn serve() -> Result<(), String> {
    let s = Settings::load();
    let dir = store::default_dir();
    eprintln!("mailroom: saving mail in {}", dir.display());
    let (mut http, mut smtp) = (Listen::Off, Listen::Off);
    let say = |what: &str, l: &Listen| match l {
        Listen::Ours(a) => eprintln!("mailroom: {what} on {a}"),
        Listen::Shared(a) => eprintln!("mailroom: a Mailroom window holds {a}, {what} waits for it to close"),
        Listen::Taken(a) => eprintln!("mailroom: {a} is taken by another program, {what} waits for it"),
        Listen::Failed(e) => eprintln!("mailroom: {what} failed: {e}"),
        Listen::Off => eprintln!("mailroom: {what} is off"),
    };
    loop {
        if !s.http.is_empty() && !matches!(http, Listen::Ours(_)) {
            let next = server::http(&s.http, dir.clone());
            if next != http {
                say("HTTP", &next);
            }
            http = next;
        }
        if !matches!(smtp, Listen::Ours(_)) {
            let next =
                server::smtp(&s.smtp, &s.http, dir.clone(), s.keep, |id: &str| eprintln!("mailroom: caught {id}"));
            if next != smtp {
                say("SMTP", &next);
            }
            smtp = next;
        }
        if let Listen::Failed(e) = &smtp {
            return Err(e.clone());
        }
        let http_done = s.http.is_empty() || matches!(http, Listen::Ours(_) | Listen::Failed(_));
        if matches!(smtp, Listen::Ours(_)) && http_done {
            break;
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    loop {
        std::thread::park();
    }
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/mailroom-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}

fn list(mails: &[store::Summary]) {
    if mails.is_empty() {
        println!("No mail yet.");
        return;
    }
    let now = format::now_ms();
    let rows: Vec<[String; 5]> = mails
        .iter()
        .map(|s| {
            [
                s.id.clone(),
                format::short_time(s.received, now),
                s.from.label().to_string(),
                s.to.first().map_or(String::new(), |a| a.address.clone()),
                if s.subject.is_empty() { "(no subject)".into() } else { s.subject.clone() },
            ]
        })
        .collect();
    let head = ["ID", "WHEN", "FROM", "TO", "SUBJECT"].map(str::to_string);
    let all: Vec<&[String; 5]> = std::iter::once(&head).chain(&rows).collect();
    let w: Vec<usize> = (0..5).map(|i| all.iter().map(|r| r[i].chars().count()).max().unwrap_or(0)).collect();
    for r in all {
        let line: Vec<String> = r.iter().zip(&w).map(|(c, w)| format!("{c:<w$}", w = *w)).collect();
        println!("{}", line.join("  ").trim_end());
    }
}

fn to_json(s: &store::Summary) -> Value {
    let addrs = |l: &[store::Addr]| l.iter().map(|a| a.full()).collect::<Vec<_>>();
    json!({
        "id": s.id, "received": format::rfc3339(s.received), "read": s.read,
        "from": s.from.full(), "to": addrs(&s.to), "cc": addrs(&s.cc), "bcc": addrs(&s.bcc),
        "subject": s.subject, "snippet": s.snippet, "size": s.size, "attachments": s.attachments,
    })
}
