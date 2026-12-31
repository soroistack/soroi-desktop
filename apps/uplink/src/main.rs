#[macro_use]
extern crate soroi_desktop_report;

mod actions;
mod app;
mod demo;
mod format;
mod mac;
mod model;
mod nm;
mod poller;
mod settings;
mod share;
mod theme;
mod views;

use eframe::egui;

const USAGE: &str = "usage: uplink [--theme <name>] [--connect <ssid>] [--demo]
       uplink --networks

  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --connect Connects to this Wi-Fi network, or asks for its password first.
  --networks
            Prints the Wi-Fi networks in range, one per line: SSID, SSID and details, split by
            tabs. For Beacon. It does not scan, so it is fast.
  --demo    Shows made-up networks instead of this machine's, for screenshots.

Keys: / filter, arrows select, Enter connect or disconnect, Del forget, S share as a QR code,
R scan.
Needs NetworkManager and nmcli.";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://1e521def803cf0ad7bafa964d2ff3a8a@monitor.soroi.dev/desktop-uplink";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("uplink", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("uplink {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--networks") => {
            print_networks();
            return Ok(());
        }
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("uplink: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Uplink")
        .with_app_id("uplink")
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
    eframe::run_native("Uplink", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts))))).map_err(|e| e.to_string())
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/uplink-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}

fn print_networks() {
    let Ok(text) = nm::run(&["-t", "-e", "yes", "-f", nm::AP_FIELDS, "device", "wifi", "list", "--rescan", "no"])
    else {
        return;
    };
    let mut list = model::networks(&nm::parse_aps(&text));
    list.sort_by(|a, b| b.in_use.cmp(&a.in_use).then(b.signal.cmp(&a.signal)));
    for n in list {
        println!("{}", network_line(&n));
    }
}

fn network_line(n: &model::Network) -> String {
    let ssid = n.ssid.replace(['\t', '\n'], " ");
    let mut details = vec![format!("{}%", n.signal)];
    details.push(if n.security.needs_password() { n.security_text.clone() } else { "Open".into() });
    if n.in_use {
        details.push("Connected".into());
    }
    format!("{ssid}\t{ssid}\t{}", details.join(" · "))
}
