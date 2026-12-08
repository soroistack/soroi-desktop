mod app;
mod demo;
mod draft;
mod settings;
mod state;
mod sys;
mod theme;
mod views;
mod worker;

use eframe::egui;

const USAGE: &str = "usage: tailor [--page <name>] [--theme <name>] [--demo]

  --page    appearance (default), fonts, cursor, keyboard, shortcuts, pointer, display or apps
            (shortcuts needs Hyprland with a hyprland.lua)
  --theme   Tailor's own colors: system (default), rose-pine, rose-pine-moon, rose-pine-dawn,
            catppuccin-mocha, catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --demo    Shows made-up settings and changes nothing, for screenshots.
  --print   Prints the tailor.lua that Tailor would write from the current settings.

Every change applies at once. GTK settings go to gsettings and settings.ini, Qt settings to
qt6ct, qt5ct and Kvantum, Hyprland settings to ~/.config/hypr/tailor.lua.
Keys: Ctrl+1..8 or Ctrl+Up/Down switch pages, F5 reads everything again.";

/// Where crash and bug reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://5a0f20d9d3de119e9a6f7c41d3ff00ba@errors.soroi.dev/desktop-tailor";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("tailor", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("tailor {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--print") => {
            let s = state::read(&sys::Paths::system());
            print!("{}", sys::hypr::render(&s.sidecar()));
            return Ok(());
        }
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("tailor: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Tailor")
        .with_app_id("tailor")
        .with_inner_size([1240.0, 820.0])
        .with_min_inner_size([860.0, 600.0]);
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
    eframe::run_native("Tailor", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts))))).map_err(|e| e.to_string())
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/tailor-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}
