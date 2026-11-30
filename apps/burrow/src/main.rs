mod app;
mod date;
mod demo;
mod format;
mod fs;
mod places;
mod preview;
mod search;
mod settings;
mod theme;
mod views;

use eframe::egui;

const USAGE: &str = "usage: burrow [PATH] [--theme <name>] [--hidden] [--demo]
       burrow --search <text> [--scope everywhere|home|here]
       burrow --find <text>

  PATH      The folder to open, or a file to show in its folder. A file:// URI works too.
  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --hidden  Shows hidden files.
  --search  Opens with a search of the whole system.
  --find    Prints the best matches in the whole system, without a window.
  --demo    Opens a made-up home folder instead of yours, for screenshots.

Keys: Enter open, Backspace up, Alt+Left back, F2 rename, Del trash, Ctrl+Z undo trash,
Ctrl+C/X/V copy, cut and paste, Ctrl+Shift+N new folder, Ctrl+F search everything,
/ filter this folder, Ctrl+L type a path,
Ctrl+H hidden files, Tab next list, F4 terminal, F5 reload.";

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("burrow {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--find") => {
            let home = dirs::home_dir().ok_or("no home folder")?;
            let text = args.get(1..).unwrap_or_default().join(" ");
            return search::find(&search::Place::system(&home), &text);
        }
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("burrow: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Burrow")
        .with_app_id("burrow")
        .with_inner_size([1360.0, 860.0])
        .with_min_inner_size([820.0, 520.0])
        .with_drag_and_drop(true);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let mut native = eframe::NativeOptions { viewport, ..Default::default() };
    if opts.screenshot.is_some() {
        // Without vsync the app renders on a hidden workspace too.
        native.glow_options.vsync = false;
    }
    eframe::run_native("Burrow", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts))))).map_err(|e| e.to_string())
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/burrow-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}
