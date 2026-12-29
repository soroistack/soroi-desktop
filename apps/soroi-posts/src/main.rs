#[macro_use]
extern crate soroi_desktop_report;

mod account;
mod app;
mod autostart;
mod claude;
mod demo;
mod icon;
mod identity;
mod mcp;
mod model;
mod prompts;
mod remote;
mod rove;
mod settings;
mod signin;
mod status;
mod theme;
mod tray;
mod tray_menu;
mod views;
mod window;
mod worker;

use eframe::egui;

const USAGE: &str = "usage: soroi-posts [--tray | --hyprland] [--demo] [--settings] [--theme <name>]

  (none)    Opens the window: the replies to go through and what Claude did.
  --tray    Works in the background with an icon in the tray: looks for threads at the time you set,
            and fills in the ones you pick. The window starts it by itself.
  --hyprland Prints the Hyprland window rule that makes the window float at the top right.
  --demo    Shows made-up threads, for screenshots. Nothing is saved or posted.
  --settings Opens on Settings.
  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula

It needs Claude Code, and the Rove browser connected to it in Rove's settings.
Your accounts, the brief and the queue live in Soroi Posts.";

const HYPRLAND: &str = r#"-- ~/.config/hypr/hyprland.lua: show the Posts window under the bar, at the top right.
hl.window_rule({
  name = "soroi-posts",
  match = { class = "^(soroi-posts)$" },
  float = true,
  size = "460 720",
  move = "(monitor_w-window_w-5) 43",
})"#;

fn fail(e: impl std::fmt::Display) -> ! {
    eprintln!("soroi-posts: {e}");
    std::process::exit(1);
}

fn bad_usage(e: impl std::fmt::Display) -> ! {
    eprintln!("soroi-posts: {e}\n\n{USAGE}");
    std::process::exit(2);
}

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "";

fn main() {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("soroi-posts", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    if has("-h") || has("--help") {
        println!("{USAGE}");
        return;
    }
    if has("-V") || has("--version") {
        println!("soroi-posts {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let mut theme = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--theme" => {
                i += 1;
                let key = args.get(i).map(String::as_str).unwrap_or_default();
                theme = Some(theme::Choice::from_key(key).unwrap_or_else(|| bad_usage(format!("unknown theme {key}"))));
            }
            "--mcp" => {
                let job = args.get(i + 1).map(String::as_str).unwrap_or_default();
                return mcp::serve(job).unwrap_or_else(|e| fail(e));
            }
            "--tray" | "--demo" | "--settings" | "--hyprland" => {}
            other => bad_usage(format!("unknown argument {other}")),
        }
        i += 1;
    }
    if has("--hyprland") {
        println!("{HYPRLAND}");
        return;
    }
    if has("--tray") {
        return tray::run().unwrap_or_else(|e| fail(e));
    }
    let _guard = window::claim();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Posts")
        .with_app_id("soroi-posts")
        .with_inner_size([460.0, 720.0])
        .with_min_inner_size([380.0, 440.0]);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(p) = icon::app() {
        viewport = viewport.with_icon(egui::IconData { rgba: p.rgba, width: p.width, height: p.height });
    }
    let native = eframe::NativeOptions { viewport: theme::window::viewport(viewport), ..Default::default() };
    let opts = app::Options { demo: has("--demo"), theme, settings: has("--settings") };
    if let Err(e) = eframe::run_native("Posts", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts))))) {
        fail(e);
    }
}
