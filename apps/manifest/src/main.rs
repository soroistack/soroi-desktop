#[macro_use]
extern crate soroi_desktop_report;

mod actions;
mod app;
mod demo;
mod format;
mod hw;
mod pairing;
mod poller;
mod settings;
mod theme;
mod uevent;
mod views;

use eframe::egui;

const USAGE: &str = "usage: manifest [--theme <name>] [--demo] [--filter <text>] [--select <name>] [--pair]

  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --demo    Shows made-up devices instead of this machine's, for screenshots.
  --filter  Starts with this filter.
  --select  Selects the first device whose name contains this text.
  --pair    Opens the window that adds a Bluetooth device. With --demo, --pair-with <name> also
            starts pairing that device, for screenshots.
  --list    Prints the devices as text and exits. Add --details for every value.

Keys: / filter, arrows select, Enter eject or connect, Ctrl C copy details, R scan again.
Reads sysfs. Eject needs udisks2, Bluetooth needs BlueZ.";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://31a52deee157c6d481ab9cbda42a9498@monitor.soroi.dev/desktop-manifest";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("manifest", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("--list") => {
            list(args.get(1).map(String::as_str) == Some("--details"));
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("manifest {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("manifest: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Manifest")
        .with_app_id("manifest")
        .with_inner_size([1280.0, 820.0])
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
    eframe::run_native("Manifest", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts))))).map_err(|e| e.to_string())
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/manifest-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}

/// `--list`: the device list as text, for terminals and bug reports.
fn list(details: bool) {
    let raws = hw::scan::Scanner::new().scan();
    let cpu = hw::system::CpuReader::default().read();
    let devices = hw::build::devices(&raws, &cpu);
    let mut last = None;
    for d in &devices {
        if last != Some(d.category) {
            println!("\n{}", d.category.title());
            last = Some(d.category);
        }
        let state = match &d.status {
            hw::Status::Ok => String::new(),
            hw::Status::NoDriver { .. } => "  [no driver]".into(),
            hw::Status::Off(s) => format!("  [{}]", s.to_lowercase()),
        };
        let value = if d.value.is_empty() { String::new() } else { format!("  {}", d.value) };
        println!("  {}{value}{state}\n      {}", d.title, d.subtitle());
        if details {
            for line in d.details_text().lines().skip(1).filter(|l| !l.is_empty()) {
                println!("        {line}");
            }
        }
    }
}
