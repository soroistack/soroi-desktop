#[macro_use]
extern crate soroi_desktop_report;

mod actions;
mod app;
mod ask;
mod demo;
mod diff;
mod format;
mod git;
mod graph;
mod keys;
mod pick;
mod repo;
mod settings;
#[cfg(test)]
mod tests;
mod theme;
mod views;

use eframe::egui;

const USAGE: &str = "usage: bough [<folder>] [--theme <name>]
       bough --demo

Shows a git repository as a graph: branches, commits with their diffs, staging and the
everyday actions. Without a folder it opens the repository you are in, or the last one.

  --demo   A made-up repository in a temp folder. Every button works on it, and nothing
           else can change. It is deleted when the window closes.
  --theme  system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
           catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula

Keys: arrows or J K move, Enter files, / search, O check out, B branch, C message,
Space stage, F fetch, P pull, Shift P push. ? shows all of them.

Settings: ~/.config/bough/settings";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://c715d86efabfd69334112f47edf23698@monitor.soroi.dev/desktop-bough";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("bough", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("bough {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("bough: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Bough")
        .with_app_id("bough")
        .with_inner_size([1360.0, 840.0])
        .with_min_inner_size([480.0, 480.0])
        .with_drag_and_drop(true);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let viewport = crate::theme::window::viewport(viewport);
    let native = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("Bough", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts)))))
        .map_err(|e| e.to_string())
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/bough-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}
