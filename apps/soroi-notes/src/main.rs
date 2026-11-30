mod account;
mod api;
mod app;
mod backend;
mod demo;
mod doc;
mod editor;
mod format;
mod images;
mod settings;
mod signin;
mod store;
mod sync;
mod theme;
mod views;

use eframe::egui;

const USAGE: &str = "usage: soroi-notes [--server <url>] [--theme <name>] [--demo]

Notes keeps every page on this computer. Connect a Soroi account in Settings to sync.

  --server  The Soroi Notes address that Settings connects to. Default: https://notes.soroi.dev,
            or SOROI_NOTES_URL. Local development: http://notes.soroi.localhost:3070
  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --demo    Shows made-up pages in memory, for screenshots.

Keys: Ctrl K search, Ctrl N new page, Ctrl S save now, Ctrl B bold, Ctrl I italic,
[[ link a page, Ctrl+click follow a link.";

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("soroi-notes {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("soroi-notes: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Notes")
        .with_app_id("soroi-notes")
        .with_inner_size([1240.0, 820.0])
        .with_min_inner_size([720.0, 480.0]);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let mut native = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    if opts.screenshot.is_some() {
        // Without vsync the app renders on a hidden workspace too.
        native.glow_options.vsync = false;
    }
    eframe::run_native("Notes", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts))))).map_err(|e| e.to_string())
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/soroi-notes-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData {
        rgba: buf,
        width: info.width,
        height: info.height,
    })
}
