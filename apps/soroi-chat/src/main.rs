#[macro_use]
extern crate soroi_desktop_report;

mod account;
mod api;
mod app;
mod backend;
mod client;
mod compose;
mod demo;
mod drafts;
mod emoji;
mod files;
mod instance;
mod live;
mod model;
mod notify;
mod pictures;
mod settings;
mod signin;
mod text;
mod theme;
#[cfg(target_os = "linux")]
mod tray;
#[cfg(not(target_os = "linux"))]
mod tray {
    pub fn running() -> bool {
        false
    }

    pub fn keep() {}

    pub fn stop() {}
}
mod views;
mod watch;

use eframe::egui;

const USAGE: &str = "usage: soroi-chat [--tray] [--server <url>] [--theme <name>] [--demo]

Chat shows your personal chats, and the channels and direct messages of your Soroi workspaces. It needs a
Soroi account.

  --tray    Shows only the icon in the tray (Linux), and notifies about messages for you. Chat starts it by itself.
  --demo    Shows made-up chats in memory, to try the app and for screenshots. Nothing is saved.
  --server  The Soroi Chat address to connect to. Default: https://chat.soroi.dev, or SOROI_CHAT_URL.
            Local development: http://chat.soroi.localhost:3205
  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula

Keys: Ctrl+K jump to a channel or person, Alt+Up/Down previous or next channel, Alt+Shift+Up/Down
unread ones, Up in an empty field picks a message, Ctrl+/ shows all shortcuts.";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://373d22bd00930aeca0e3bcb341304aa1@monitor.soroi.dev/desktop-chat";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("soroi-chat", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("soroi-chat {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => {}
    }
    #[cfg(target_os = "linux")]
    if args.first().is_some_and(|a| a == "--tray") {
        return tray::run();
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("soroi-chat: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    if !opts.demo && instance::wake(opts.open.as_ref()) {
        return Ok(());
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Chat")
        .with_app_id("soroi-chat")
        .with_inner_size([1240.0, 820.0])
        .with_min_inner_size([480.0, 420.0])
        .with_drag_and_drop(true);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let native = eframe::NativeOptions {
        viewport: theme::window::viewport(viewport),
        ..Default::default()
    };
    eframe::run_native("Chat", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts))))).map_err(|e| e.to_string())
}

fn icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(include_bytes!("../assets/icons/soroi-chat-256.png"))
        .ok()?
        .into_rgba8();
    Some(egui::IconData {
        width: img.width(),
        height: img.height(),
        rgba: img.into_raw(),
    })
}
