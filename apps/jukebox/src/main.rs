#[macro_use]
extern crate soroi_desktop_report;

mod api;
mod app;
mod art;
mod auth;
mod demo;
mod drops;
mod fresh;
mod kept;
mod local;
mod mixes;
mod model;
mod near;
mod player;
mod settings;
mod sound;
mod theme;
mod views;

use eframe::egui;

const USAGE: &str = "usage: jukebox [--theme <name>] [--page <page>]
       jukebox --demo

  --page   home (default), now, search, liked, mixes, settings or connect (the sign-in guide)
  --demo   Plays made-up songs without a network or a sound. Every control works.
  --theme  system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
           catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula

Keys: Space play or pause, N next, B previous, arrows seek and select, Enter play, Q queue,
L save, F radio, / search, P playlists, D devices, - and + volume, M mute, S shuffle, R repeat, ? all keys.

Settings: ~/.config/jukebox/settings. Sign-in and mixes: ~/.local/share/jukebox";

/// Where crash and bug reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://6d9a64bc40a6769b3d4b8e45e784673b@monitor.soroi.dev/desktop-jukebox";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("jukebox", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("jukebox {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("jukebox: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Jukebox")
        .with_app_id("jukebox")
        .with_inner_size([1120.0, 740.0])
        .with_min_inner_size([480.0, 460.0]);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(icon) = picture(include_bytes!("../assets/icons/jukebox-256.png")) {
        viewport = viewport.with_icon(icon);
    }
    let viewport = crate::theme::window::viewport(viewport);
    let native = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("Jukebox", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts)))))
        .map_err(|e| e.to_string())
}

fn picture(png: &[u8]) -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(png));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}
