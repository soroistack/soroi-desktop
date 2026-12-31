#[macro_use]
extern crate soroi_desktop_report;

mod actions;
mod app;
mod demo;
mod hypr;
mod layout;
mod poller;
mod screens;
mod settings;
mod theme;
mod views;

use eframe::egui;

const USAGE: &str = "usage: lineup [--theme <name>] [--demo]
       lineup --list | --brightness <percent> [<screen>]

  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --demo    Shows made-up screens instead of this machine's, for screenshots.
  --list    Prints the screens: name, model, mode, place, scale and brightness.
  --brightness
            Sets the brightness of a screen, or of every screen that allows it. A screen is any
            part of its name or model.

Drag screens to arrange them. Keys: arrows select, Ctrl+arrows move, Ctrl+D on or off,
Enter apply, Esc undo changes, R refresh.

Works on Hyprland, GNOME, KDE Plasma, Sway, niri, other wlroots desktops (wlr-randr) and X11
(xrandr). LINEUP_BACKEND=gnome|kde|sway|niri|wlr|x11|hyprland picks one by hand.
Brightness of external screens needs ddcutil.";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://dacf71b690da03c25c4644ba0e9136ec@monitor.soroi.dev/desktop-lineup";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("lineup", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("lineup {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--list") => return print_screens(),
        Some("--brightness") => return set_brightness(&args[1..]),
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("lineup: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Lineup")
        .with_app_id("lineup")
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([480.0, 480.0]);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    viewport = theme::window::viewport(viewport);
    let mut native = eframe::NativeOptions { viewport, ..Default::default() };
    if opts.screenshot.is_some() {
        // Without vsync the app renders on a hidden workspace too.
        native.glow_options.vsync = false;
    }
    eframe::run_native("Lineup", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts))))).map_err(|e| e.to_string())
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/lineup-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}

fn print_screens() -> Result<(), String> {
    for m in screens::current().monitors()? {
        if m.disabled {
            println!("{}  {}  off", m.name, m.description);
            continue;
        }
        let light = match soroi_desktop_brightness::read(&m.name, m.internal()) {
            soroi_desktop_brightness::State::Ready { percent, .. } => format!("brightness {percent}%"),
            soroi_desktop_brightness::State::Blocked(why) => why,
        };
        println!(
            "{}  {}  {}x{} {:.0} Hz  at {},{}  scale {}  {light}",
            m.name, m.description, m.mode.w, m.mode.h, m.mode.hz, m.x, m.y, m.scale
        );
    }
    Ok(())
}

fn set_brightness(args: &[String]) -> Result<(), String> {
    let percent: u32 = args.first().and_then(|p| p.trim_end_matches('%').parse().ok()).ok_or("--brightness needs a percent")?;
    let want = args.get(1).map(|s| s.to_lowercase());
    let mut done = 0;
    for m in screens::current().monitors()?.into_iter().filter(|m| !m.disabled) {
        if want.as_ref().is_some_and(|w| !m.name.to_lowercase().contains(w) && !m.description.to_lowercase().contains(w)) {
            continue;
        }
        match soroi_desktop_brightness::read(&m.name, m.internal()) {
            soroi_desktop_brightness::State::Ready { control, .. } => {
                soroi_desktop_brightness::set(&control, percent)?;
                println!("{} is at {percent}%.", m.name);
                done += 1;
            }
            soroi_desktop_brightness::State::Blocked(why) if want.is_some() => return Err(why),
            soroi_desktop_brightness::State::Blocked(_) => {}
        }
    }
    if done == 0 {
        return Err("no screen took the brightness; lineup --list shows why".into());
    }
    Ok(())
}
