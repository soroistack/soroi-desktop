mod account;
mod api;
mod app;
mod csv;
mod days;
mod demo;
mod files;
mod ids;
mod model;
mod money;
mod settings;
mod signin;
mod store;
mod sync;
mod theme;
mod views;

use eframe::egui;

const USAGE: &str = "usage: soroi-split [--group <name or id>] [--demo] [--theme <name>]

  --group   Opens this group. Without it, Split opens the group with the newest expense.
  --demo    Shows made-up groups kept in memory, for screenshots. Nothing is saved or synced.
  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula

Split keeps your groups in Soroi Split (split.soroi.dev). Sign in on first start. The app keeps a
copy in ~/.local/share/soroi-split, so it opens fast and works offline; edits made offline go to
the web app when the connection is back.

Keys: type an expense in the top row and press Enter. Ctrl+N full expense form, Ctrl+P payment,
Ctrl+L back to the top row, Alt+Up/Down other group, Ctrl+E download CSV, F5 sync now.";

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("soroi-split {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("soroi-split: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Split")
        .with_app_id("soroi-split")
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([900.0, 520.0]);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let mut native = eframe::NativeOptions { viewport, ..Default::default() };
    if opts.screenshot.is_some() {
        // Without vsync the app renders on a hidden workspace too.
        native.glow_options.vsync = false;
    }
    eframe::run_native("Split", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts))))).map_err(|e| e.to_string())
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/soroi-split-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}
