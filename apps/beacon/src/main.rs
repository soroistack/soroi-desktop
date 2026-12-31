#[macro_use]
extern crate soroi_desktop_report;

mod app;
mod features;
mod items;
mod platform;
mod search;
mod settings;
mod theme;
mod ui;

use eframe::egui;

use platform::instance;

const USAGE: &str = "usage: beacon [--theme <name>] [--query <text> | --ask <text> | --clipboard | --emoji]
       beacon --clipboard-watch

Opens the launcher. Run it again while it is open to close it, so one key can toggle it.

  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --query   Starts with this text in the search field.
  --ask     Opens a Claude chat and asks this question.
  --clipboard
            Opens the clipboard history.
  --emoji   Opens the emoji picker.
  --clipboard-watch
            Records each text you copy, for the clipboard history. Start it once at login.
  --stay    Stays open when another window takes the focus.

Keys: type to search, Enter opens, Ctrl+K lists actions, Tab asks Claude, Esc clears, then closes.";

const SIZE: [f32; 2] = [760.0, 500.0];

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://9970c97cde33287f133d2b79b5793cee@monitor.soroi.dev/desktop-beacon";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("beacon", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("beacon {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--clipboard-watch") => return features::clipboard::watch(),
        Some("--clipboard-store") => return features::clipboard::store(),
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("beacon: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let shot = opts.screenshot.is_some();
    // Screenshots run beside a real window, so only normal runs take the toggle socket.
    let listener = if shot {
        None
    } else {
        match instance::claim() {
            Some(l) => Some(l),
            None if instance::socket_path().exists() => return Ok(()),
            None => None,
        }
    };
    // A fixed size makes tiling compositors such as Hyprland float and center the window.
    let viewport = egui::ViewportBuilder::default()
        .with_title("Beacon")
        .with_app_id("beacon")
        .with_inner_size(SIZE)
        .with_min_inner_size(SIZE)
        .with_max_inner_size(SIZE)
        .with_resizable(false)
        .with_decorations(false);
    let mut native = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    if shot {
        // Without vsync the app renders on a hidden workspace too.
        native.glow_options.vsync = false;
    }
    // Reading desktop files and the GTK theme overlaps with window and GL setup.
    let preload = std::thread::spawn(app::preload);
    let owns_socket = listener.is_some();
    let result = eframe::run_native(
        "Beacon",
        native,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts, listener, preload)))),
    )
    .map_err(|e| e.to_string());
    if owns_socket {
        instance::release();
    }
    platform::paste::run();
    result
}
