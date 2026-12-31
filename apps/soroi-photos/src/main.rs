#[macro_use]
extern crate soroi_desktop_report;

mod account;
mod api;
mod app;
mod autostart;
mod demo;
mod engine;
mod icon;
mod index;
mod instance;
#[cfg(target_os = "macos")]
mod menubar;
mod pick;
mod scan;
mod settings;
mod signin;
mod status;
mod theme;
#[cfg(target_os = "linux")]
mod tray;
mod tray_menu;
mod ui;

use eframe::egui;

const USAGE: &str = "usage: soroi-photos [--tray | --sync-once | --status] [--demo] [--settings] [--theme <name>] [--screenshot <png>]

  (none)       Opens the window: the folders to back up, progress and Settings.
  --tray       Runs the backup in the tray (Linux) or the menu bar (macOS). Its menu shows progress,
               pause and \"last synced\". The backup keeps running when the window closes.
               \"Start at login\" in Settings runs it as the systemd user service soroi-photos.service.
  --sync-once  Backs the folders up once in the foreground, then exits. For scripts and cron.
  --status     Prints what the backup does now and when it last finished. For status bars.
  --demo       Shows made-up folders and progress, for screenshots. Nothing is saved or sent.
  --settings   Opens on Settings.
  --screenshot Saves the window as a PNG and exits. Use it with --demo.
  --theme      system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
               catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula

Photos uploads new and changed photos and videos from the folders you pick to Soroi Photos at
photos.soroi.dev. It never deletes anything, here or in the library.";

fn fail(e: impl std::fmt::Display) -> ! {
    eprintln!("soroi-photos: {e}");
    std::process::exit(1);
}

fn bad_usage(e: impl std::fmt::Display) -> ! {
    eprintln!("soroi-photos: {e}\n\n{USAGE}");
    std::process::exit(2);
}

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://de8578247db47c7661384a20cc393370@monitor.soroi.dev/desktop-photos";

pub fn now_ms() -> i64 {
    scan::millis(std::time::SystemTime::now())
}

/// The library on the web: the connected server, else the one in Settings.
pub fn web_url() -> String {
    account::Account::load().map_or_else(|| settings::Settings::load().server, |a| a.server)
}

fn main() {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("soroi-photos", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    if has("-h") || has("--help") {
        println!("{USAGE}");
        return;
    }
    if has("-V") || has("--version") {
        println!("soroi-photos {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let mut theme = None;
    let mut screenshot = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--theme" => {
                i += 1;
                let key = args.get(i).map(String::as_str).unwrap_or_default();
                theme = Some(theme::Choice::from_key(key).unwrap_or_else(|| bad_usage(format!("unknown theme {key}"))));
            }
            "--screenshot" => {
                i += 1;
                let path = args.get(i).unwrap_or_else(|| bad_usage("--screenshot needs a file"));
                screenshot = Some(std::path::PathBuf::from(path));
            }
            "--tray" | "--sync-once" | "--status" | "--demo" | "--settings" => {}
            other => bad_usage(format!("unknown argument {other}")),
        }
        i += 1;
    }
    if has("--status") {
        return print_status();
    }
    if has("--sync-once") {
        if instance::is_running(instance::Kind::Tray) {
            fail("the tray runs the backup already. Use \"Sync now\" in its menu.");
        }
        let s = engine::once().unwrap_or_else(|e| fail(e));
        println!("{} of {} photos and videos are in Soroi Photos. {} sent now.", s.on_server, s.found, s.uploaded);
        for (file, why) in &s.refused {
            println!("Refused: {file}: {why}");
        }
        if let Some(p) = &s.problem {
            fail(p);
        }
        return;
    }
    if has("--tray") {
        if instance::is_running(instance::Kind::Tray) {
            eprintln!("soroi-photos: the backup runs in the tray already.");
            // 2 tells systemd not to start it again. See autostart::unit_text.
            std::process::exit(2);
        }
        autostart::migrate();
        let _claim = instance::claim(instance::Kind::Tray);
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
    let _claim = (!has("--demo")).then(|| instance::claim(instance::Kind::Window));
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Photos")
        .with_app_id("soroi-photos")
        .with_inner_size([520.0, 640.0])
        .with_min_inner_size([400.0, 440.0]);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(p) = icon::app() {
        viewport = viewport.with_icon(egui::IconData { rgba: p.rgba, width: p.width, height: p.height });
    }
    let viewport = crate::theme::window::viewport(viewport);
    let mut native = eframe::NativeOptions { viewport, ..Default::default() };
    if screenshot.is_some() {
        // Without vsync the app renders on a hidden workspace too.
        native.glow_options.vsync = false;
    }
    let opts = app::Options { demo: has("--demo"), theme, settings: has("--settings"), screenshot };
    if let Err(e) = eframe::run_native("Photos", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts))))) {
        fail(e);
    }
}

fn print_status() {
    let Some(s) = status::Status::load().filter(|s| s.engine_runs()) else {
        println!("The backup does not run. Start it with soroi-photos --tray.");
        return;
    };
    let mut line = s.headline();
    if let Some(p) = tray_menu::progress(&s) {
        line.push_str(&format!(" · {p}"));
    }
    println!("{line}. {}.", tray_menu::last_synced(&s, now_ms()));
}
