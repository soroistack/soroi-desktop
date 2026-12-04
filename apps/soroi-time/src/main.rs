mod account;
mod app;
mod autostart;
mod backend;
mod demo;
mod icon;
mod local;
#[cfg(target_os = "macos")]
mod menubar;
mod model;
mod remote;
mod settings;
mod signin;
mod theme;
#[cfg(target_os = "linux")]
mod tray;
mod tray_menu;
mod window;

use chrono::Utc;
use eframe::egui;

use crate::backend::{Backend, Cmd, Failure};

const USAGE: &str = "usage: soroi-time [--tray | --status | --toggle] [--demo] [--settings] [--theme <name>]

  (none)    Opens the timer window.
  --tray    Shows the timer in the tray (Linux) or the menu bar (macOS), with start and stop in its menu.
  --status  Prints the running timer, like `1:23:45 Code review · Website`, or nothing. For status bars.
  --toggle  Stops the running timer, or starts the last one again. For a keyboard shortcut.
  --demo    Shows made-up hours kept in memory, for screenshots. Nothing is saved.
  --settings Opens on Settings.
  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula

Hours are saved in ~/.local/share/soroi-time/time.json. Connect Soroi in Settings to use the timer of
your Soroi Time workspace at time.soroi.dev instead.";

fn fail(e: impl std::fmt::Display) -> ! {
    eprintln!("soroi-time: {e}");
    std::process::exit(1);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    if has("-h") || has("--help") {
        println!("{USAGE}");
        return;
    }
    if has("-V") || has("--version") {
        println!("soroi-time {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let mut theme = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--theme" => {
                i += 1;
                let key = args.get(i).map(String::as_str).unwrap_or_default();
                theme = Some(theme::Choice::from_key(key).unwrap_or_else(|| fail(format!("unknown theme {key}\n\n{USAGE}"))));
            }
            "--tray" | "--status" | "--toggle" | "--demo" | "--settings" => {}
            other => fail(format!("unknown argument {other}\n\n{USAGE}")),
        }
        i += 1;
    }
    if has("--status") || has("--toggle") {
        return once(has("--toggle"));
    }
    if has("--tray") {
        #[cfg(target_os = "linux")]
        let res = tray::run();
        #[cfg(target_os = "macos")]
        let res = menubar::run();
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        let res: Result<(), String> = Err("the tray needs Linux or macOS".into());
        if let Err(e) = res {
            fail(e);
        }
        return;
    }
    let _guard = window::claim();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Time")
        .with_app_id("soroi-time")
        .with_inner_size([440.0, 640.0])
        .with_min_inner_size([360.0, 420.0]);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(p) = icon::app() {
        viewport = viewport.with_icon(egui::IconData { rgba: p.rgba, width: p.width, height: p.height });
    }
    let native = eframe::NativeOptions { viewport, ..Default::default() };
    let opts = app::Options { demo: has("--demo"), theme, settings: has("--settings") };
    if let Err(e) = eframe::run_native("Time", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts))))) {
        fail(e);
    }
}

/// `--status` and `--toggle`: one call, no window.
fn once(toggle: bool) {
    let mut backend = Backend::from_saved().unwrap_or_else(|e| fail(e));
    let explain = |f: Failure| match f {
        Failure::SignedOut => fail("Soroi Time refused the token. Connect again in the app's Settings."),
        Failure::Other(e) => fail(e),
    };
    let mut state = backend.run(&Cmd::Refresh).unwrap_or_else(explain);
    if toggle {
        let cmd = tray_menu::toggle_cmd(&state);
        state = backend.run(&cmd).unwrap_or_else(explain);
    }
    if let Some(r) = &state.running {
        let work = model::Work { description: r.description.clone(), project_id: r.project_id.clone() };
        println!("{} {}", model::clock(r.length_ms(Utc::now())), state.label(&work));
    }
}
