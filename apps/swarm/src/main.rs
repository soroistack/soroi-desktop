mod app;
mod demo;
mod engine;
mod fmt;
mod ipc;
mod model;
mod open;
mod search;
mod settings;
mod stream;
mod theme;
mod views;

use eframe::egui;

const USAGE: &str = "usage: swarm [<magnet link, torrent URL or .torrent file>...] [--theme <name>] [--page <page>]
       swarm --demo

  <link>   Adds the torrent. When Swarm already runs, the running window gets it.
  --page   downloads (default), search or settings
  --demo   Shows made-up torrents and search results, for screenshots.
  --theme  system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
           catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula

Keys: Ctrl V adds a copied magnet link, N link field, Space pause or resume, Enter play,
Delete remove, O open the folder, arrows select, Ctrl F or / search, Ctrl 1 2 3 pages.

Play streams a video while it downloads, in the player you pick in Settings.
Settings: ~/.config/swarm/settings. Torrents: ~/.local/share/swarm";

/// Where crash and bug reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://swarm@errors.soroi.dev/desktop-swarm";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("swarm", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("swarm {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("swarm: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    if !opts.demo && ipc::hand_off(&opts.links) {
        return Ok(());
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Swarm")
        .with_app_id("swarm")
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([720.0, 480.0])
        .with_drag_and_drop(true);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let viewport = crate::theme::window::viewport(viewport);
    let native = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("Swarm", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts)))))
        .map_err(|e| e.to_string())
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/swarm-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}
