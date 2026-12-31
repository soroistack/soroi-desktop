#[macro_use]
extern crate soroi_desktop_report;

mod account;
mod api;
mod app;
mod engine;
mod files;
mod library;
mod plan;
mod settings;
mod signin;
mod sync;
mod text;
mod theme;
mod util;
mod views;

use eframe::egui;

const USAGE: &str = "usage: soroi-pdf [file.pdf] [--page <n>] [--search <text>] [--zoom <percent>] [--theme <name>] [--list]
       soroi-pdf --text <file.pdf> [<first page> [<last page>]]

  file      Opens this PDF file. Saving writes over it; \"Save as new\" makes a new file.
  --page    Opens on this page.
  --search  Opens with this search.
  --zoom    Opens at this zoom, like 100. Without it, pages fit the window's width.
  --list    Opens on the list of PDFs.
  --text    Prints the text of a PDF, page by page, without a window.
  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula

Your PDFs are kept in ~/.local/share/soroi-pdf. Connect Soroi in Settings to sync them with the
web app at pdf.soroi.dev.

Keys: V select, H highlight, D draw, T text, N note, Ctrl+F search, Ctrl+C copy, Ctrl+Z undo,
Ctrl+Y redo, Ctrl+S save, Ctrl+Shift+S save as new, Ctrl+P print, Ctrl+O open, Ctrl+plus and
Ctrl+minus zoom, Ctrl+0 fit the width, Page Up and Page Down.";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://038cec3083b81a42ec5465e676687ca5@monitor.soroi.dev/desktop-pdf";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("soroi-pdf", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("soroi-pdf {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--text") => return print_text(&args[1..]),
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("soroi-pdf: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("PDF")
        .with_app_id("soroi-pdf")
        .with_inner_size([1360.0, 900.0])
        .with_min_inner_size([480.0, 460.0])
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
    eframe::run_native("PDF", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts))))).map_err(|e| e.to_string())
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/soroi-pdf-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}

fn print_text(args: &[String]) -> Result<(), String> {
    use engine::{Reply, Req};
    let path = args.first().ok_or("--text needs a file")?;
    let bytes = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let e = engine::start(egui::Context::default())?;
    e.send(Req::Open { key: 1, bytes: std::sync::Arc::new(bytes) });
    let pages = match e.rx.recv().map_err(|e| e.to_string())? {
        Reply::Opened { result, .. } => result?.pages.len() as u32,
        _ => return Err("PDFium did not open the file".into()),
    };
    let num = |i: usize, default: u32| args.get(i).and_then(|n| n.parse::<u32>().ok()).unwrap_or(default).clamp(1, pages.max(1));
    let (first, last) = (num(1, 1), num(2, pages));
    for page in first - 1..last {
        e.send(Req::Text { key: 1, page });
        if let Ok(Reply::Text { chars, .. }) = e.rx.recv() {
            println!("--- page {} of {pages}\n{}", page + 1, text::text_of(&chars, 0, chars.len()));
        }
    }
    Ok(())
}
