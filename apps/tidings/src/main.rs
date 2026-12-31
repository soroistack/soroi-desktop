#[macro_use]
extern crate soroi_desktop_report;

mod actions;
mod app;
mod archive;
#[cfg(not(target_os = "macos"))]
mod client;
#[cfg(target_os = "macos")]
#[path = "client_mac.rs"]
mod client;
mod daemon;
mod demo;
mod format;
mod model;
mod poller;
mod rules;
mod settings;
mod theme;
mod views;

use eframe::egui;

const USAGE: &str = "usage: tidings [--theme <name>] [--demo] [--filter <text>] [--app <name>]
       tidings daemon
       tidings dnd [on|off|toggle]
       tidings close
       tidings send [--app <name>] [--urgency low|normal|critical] <summary> [body]

  (no command)  Opens the window.
  daemon        Receives notifications and shows the popups. Start it with your session.
  dnd           Prints or changes do not disturb.
  close         Closes every popup.
  send          Sends a notification, like notify-send. On macOS it goes through the daemon.

  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --demo    Shows made-up notifications, for screenshots.
  --filter  Starts with this filter.
  --app     Shows only this app's notifications.
  --list    Prints the history as text and exits.

Keys: / filter, arrows select, Enter show again, Delete delete, D do not disturb, Ctrl C copy.
History: ~/.local/share/tidings/history.jsonl. App rules: ~/.config/tidings/rules.";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://381fb42681af2ce8dbd2904867488246@monitor.soroi.dev/desktop-tidings";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("tidings", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let word = |i: usize| args.get(i).map(String::as_str);
    let fail = |e: String| -> ! {
        eprintln!("tidings: {e}");
        std::process::exit(1)
    };
    match word(0) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("daemon") => {
            let output = (word(1) == Some("--output")).then(|| word(2).map(String::from)).flatten();
            daemon::run(output).unwrap_or_else(|e| fail(e));
            return Ok(());
        }
        Some("dnd") => {
            dnd(word(1)).unwrap_or_else(|e| fail(e));
            return Ok(());
        }
        Some("send") => {
            send(&args[1..]).unwrap_or_else(|e| fail(e));
            return Ok(());
        }
        Some("close") => {
            client::close_all().unwrap_or_else(|e| fail(e));
            return Ok(());
        }
        // Draws the sample popups to a PNG file, for the README: popups <out.png> [theme] [scale].
        Some("popups") => {
            let choice = word(2).and_then(theme::Choice::from_key).unwrap_or(theme::Choice::System);
            let palette = settings::Settings { theme: choice, ..Default::default() }.palette();
            let scale = word(3).and_then(|s| s.parse().ok()).unwrap_or(2.0);
            let out = word(1).unwrap_or("popups.png");
            let pix = daemon::preview::draw(palette.theme(), scale).unwrap_or_else(|| fail("cannot draw".into()));
            pix.save_png(out).unwrap_or_else(|e| fail(format!("cannot write {out}: {e}")));
            return Ok(());
        }
        Some("--list") => {
            list();
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("tidings {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("tidings: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Tidings")
        .with_app_id("tidings")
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
    eframe::run_native("Tidings", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts)))))
        .map_err(|e| e.to_string())
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/tidings-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}

fn send(args: &[String]) -> Result<(), String> {
    let mut app = "Script".to_string();
    let mut urgency = "normal".to_string();
    let mut text = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--app" => app = it.next().ok_or("--app needs a name")?.clone(),
            "--urgency" => urgency = it.next().ok_or("--urgency needs low, normal or critical")?.clone(),
            _ => text.push(a.clone()),
        }
    }
    let summary = text.first().ok_or("send needs a summary")?;
    client::send(&app, summary, text.get(1).map_or("", String::as_str), &urgency)
}

fn dnd(to: Option<&str>) -> Result<(), String> {
    let now = client::status();
    if !now.running {
        return Err("the daemon does not run. Start it with: tidings daemon".into());
    }
    let on = match to {
        None => now.paused,
        Some("on") => true,
        Some("off") => false,
        Some("toggle") => !now.paused,
        Some(other) => return Err(format!("unknown argument {other}. Use on, off or toggle.")),
    };
    if on != now.paused {
        client::set_paused(on)?;
    }
    println!("{}", if on { "on" } else { "off" });
    Ok(())
}

/// `--list`: the history as text, newest first, grouped by day.
fn list() {
    let s = poller::collect();
    if !s.daemon.running {
        eprintln!("tidings: the daemon does not run, so this is the saved history only.");
    }
    let now = format::now();
    let mut day = String::new();
    for n in &s.notes {
        let d = format::day_heading(n.at, now);
        if d != day {
            println!("\n{d}");
            day = d;
        }
        let tag = if n.urgency == model::Urgency::Critical { "  [critical]" } else { "" };
        println!("  {}  {}: {}{tag}", format::clock(n.at), n.app, n.summary);
        for line in n.body.lines().filter(|l| !l.trim().is_empty()) {
            println!("         {line}");
        }
    }
    if s.notes.is_empty() {
        println!("No notifications.");
    }
}
