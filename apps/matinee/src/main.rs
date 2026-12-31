#[macro_use]
extern crate soroi_desktop_report;

mod app;
mod awake;
mod demo;
mod fmt;
mod history;
mod keys;
#[cfg(not(target_os = "macos"))]
mod mpris;
mod mpv;
mod pick;
mod player;
mod playlist;
mod settings;
mod theme;
mod thumbs;
mod video;
mod views;

use eframe::egui;

const USAGE: &str = "usage: matinee [<file, folder or link>...] [--start <seconds>] [--fullscreen] [--theme <name>]
       matinee --demo

  (none)       Opens the start screen with the recent files.
  <file>       Plays the file with the other videos of its folder as the playlist.
  <folder>     Plays the folder from the first file you have not watched to the end.
  <link>       Plays an http or HLS link, or a YouTube page through yt-dlp.
  --start      Starts at this second instead of where the file stopped last time.
  --fullscreen Opens in fullscreen.
  --demo       Makes three short episodes with ffmpeg in a temp folder and plays them.
  --theme      system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
               catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula

Keys: Space plays or pauses. Arrows seek and change the volume. F fullscreen, M mute,
[ ] speed, , . frame step, L loop, S saves the frame, T P I open the panels. I lists every key.

Needs libmpv (the mpv package). ffmpeg makes the seek bar previews.
Settings: ~/.config/matinee/settings. Positions: ~/.local/state/matinee/history";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://fc10ac8b9edc4364202d346672ec3622@monitor.soroi.dev/desktop-matinee";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("matinee", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("matinee {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--demo") => {
            let dir = demo::write().map_err(|e| format!("cannot make the demo: {e}"))?;
            args[0] = dir.display().to_string();
        }
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| fail(&e));
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Matinee")
        .with_app_id("matinee")
        .with_inner_size([1120.0, 680.0])
        .with_min_inner_size([420.0, 300.0])
        .with_drag_and_drop(true);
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
    eframe::run_native("Matinee", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts)))))
        .map_err(|e| e.to_string())
}

fn fail(e: &str) -> ! {
    eprintln!("matinee: {e}\n\n{USAGE}");
    std::process::exit(2);
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/matinee-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}
