mod actions;
mod app;
mod archive;
mod demo;
mod dunst;
mod format;
mod model;
mod poller;
mod rules;
mod settings;
mod theme;
mod views;

use eframe::egui;

const USAGE: &str = "usage: tidings [--theme <name>] [--demo] [--filter <text>] [--app <name>]

  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --demo    Shows made-up notifications, for screenshots.
  --filter  Starts with this filter.
  --app     Shows only this app's notifications.
  --list    Prints the history as text and exits.
  --record  Runs without a window and saves each notification to the history.
            Start it with your session, so the history also fills while Tidings is closed.

Keys: / filter, arrows select, Enter show again, Delete delete, D do not disturb, Ctrl C copy.
Reads dunst through dunstctl. History: ~/.local/share/tidings/history.jsonl.";

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("--list") => {
            list();
            return Ok(());
        }
        Some("--record") => {
            poller::record();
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
        .with_min_inner_size([860.0, 540.0]);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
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

/// `--list`: the history as text, newest first, grouped by day.
fn list() {
    let s = poller::Collector::new().collect();
    if let Some(e) = &s.error {
        eprintln!("tidings: {e}");
    } else if !s.server.is_dunst() {
        let who = if s.server.name.is_empty() { "No notification daemon" } else { s.server.name.as_str() };
        eprintln!("tidings: {who} runs, not dunst. Showing the saved history only.");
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
