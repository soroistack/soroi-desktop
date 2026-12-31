#[macro_use]
extern crate soroi_desktop_report;

mod account;
mod api;
mod app;
mod csv;
mod demo;
mod files;
mod formats;
mod formula;
mod model;
mod sel;
mod settings;
mod signin;
mod store;
mod sync;
mod theme;
mod views;

use eframe::egui;

const USAGE: &str = "usage: soroi-sheets [file.xlsx|.ods|.csv|.tsv] [--book <title or id>] [--demo] [--theme <name>] [--list]
       soroi-sheets --print <file> [<tab>]

  file      Opens an .xlsx, .ods, .csv or .tsv file as a new sheet. Semicolon CSV works too.
  --book    Opens the sheet with this title or id. Without it, Sheets opens the newest sheet.
  --demo    Shows made-up sheets kept in memory, for screenshots. Nothing is saved.
  --list    Opens on the list of sheets.
  --print   Prints one tab of an .xlsx, .ods, .csv or .tsv file as CSV, with the computed values.
            Lists the tabs first. The first tab by default.
  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula

Sheets are saved in ~/.local/share/soroi-sheets. Connect Soroi in Settings to sync them with
the web app at sheets.soroi.dev.

Keys: arrows move, Shift selects, Ctrl+arrow jumps, Enter or F2 edits, typing replaces, Tab,
Delete clears, Ctrl+B bold, Ctrl+I italic, Ctrl+D fill down, Ctrl+R fill right, Ctrl+Z undo, Ctrl+Y redo,
Ctrl+C/X/V copy, cut and paste, Ctrl+T new tab, Ctrl+N new sheet, Ctrl+O open a file.";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://2620b2675169d1eba57a7621d6c20791@monitor.soroi.dev/desktop-sheets";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("soroi-sheets", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("soroi-sheets {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--print") => return print_file(&args[1..]),
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("soroi-sheets: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Sheets")
        .with_app_id("soroi-sheets")
        .with_inner_size([1360.0, 860.0])
        .with_min_inner_size([480.0, 420.0])
        .with_drag_and_drop(true);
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
    eframe::run_native("Sheets", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts))))).map_err(|e| e.to_string())
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/soroi-sheets-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}

fn print_file(args: &[String]) -> Result<(), String> {
    let path = std::path::Path::new(args.first().ok_or("--print needs a file")?);
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let wb = formats::import("print", &bytes, formats::Format::of_path(path))?;
    let names: Vec<&str> = wb.tabs.iter().map(|t| t.name.as_str()).collect();
    let tab = match args.get(1) {
        Some(t) => names
            .iter()
            .position(|n| n.eq_ignore_ascii_case(t))
            .or_else(|| t.parse::<usize>().ok().map(|n| n.saturating_sub(1)))
            .filter(|&i| i < names.len())
            .ok_or(format!("no tab {t}; tabs: {}", names.join(", ")))?,
        None => 0,
    };
    if names.len() > 1 {
        println!("Tabs: {}. This is {}.", names.join(", "), names[tab]);
    }
    print!("{}", String::from_utf8_lossy(&formats::export(&wb, tab, formats::Format::Csv)));
    Ok(())
}
