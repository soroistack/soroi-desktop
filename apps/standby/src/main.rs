#[macro_use]
extern crate soroi_desktop_report;

mod actions;
mod app;
mod demo;
mod model;
mod poller;
mod settings;
mod sys;
mod theme;
mod views;

use eframe::egui;

const USAGE: &str = "usage: standby [--theme <name>] [--demo]
       standby --print-system <key=value>...
       standby --print-idle

  --theme          system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
                   catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --demo           Shows a made-up laptop instead of this one, for screenshots.
  --print-system   Prints the files and commands an Apply would run as root. Changes nothing.
  --print-idle     Prints hypridle.conf as Standby would write it with today's timers.

Power profiles and the charge limit go through TLP. Idle timers live in hypridle.conf.
Lid actions go to systemd-logind. Applying system settings asks for your password once.
Keys: Enter apply, Esc undo changes, R refresh.";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://140edcb029f2ac6017ef3a70c1aea0c6@monitor.soroi.dev/desktop-standby";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("standby", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("standby {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        // pkexec runs this part as root. It never opens a window.
        Some("--apply-system") => std::process::exit(sys::helper::main(&args[1..], false)),
        Some("--print-system") => std::process::exit(sys::helper::main(&args[1..], true)),
        Some("--print-idle") => {
            let f = sys::hypridle::read();
            print!("{}", f.render(&f.idle));
            return Ok(());
        }
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("standby: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Standby")
        .with_app_id("standby")
        .with_inner_size([1180.0, 860.0])
        .with_min_inner_size([480.0, 480.0]);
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
    eframe::run_native("Standby", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts))))).map_err(|e| e.to_string())
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/standby-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}
