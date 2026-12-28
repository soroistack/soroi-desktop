#[macro_use]
extern crate soroi_desktop_report;

mod account;
mod api;
mod app;
mod demo;
mod doc;
mod docx;
mod editor;
mod files;
mod fonts;
mod images;
mod layout;
mod md;
mod model;
mod pdf;
mod settings;
mod signin;
mod store;
mod sync;
mod theme;
mod views;
mod zip;

use eframe::egui;

const USAGE: &str = "usage: soroi-docs [file.docx|file.md] [--doc <title or id>] [--demo] [--theme <name>] [--list]
       soroi-docs --print <file.docx|file.md>

  file       Opens a Word (.docx) or Markdown (.md) file as a new document.
  --doc      Opens the document with this title or id. Without it, Docs opens the newest document.
  --demo     Shows made-up documents kept in memory, for screenshots. Nothing is saved.
  --list     Opens on the list of documents.
  --print    Prints the text of a Word or Markdown file, with # before headings and - before list items.
  --theme    system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
             catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula

Documents are saved in ~/.local/share/soroi-docs. Connect Soroi in Settings to sync them with
the web app at docs.soroi.dev.

Keys: Ctrl+B bold, Ctrl+I italic, Ctrl+U underline, Ctrl+Shift+S strikethrough, Ctrl+Alt+1-4
headings, Ctrl+Alt+0 normal text, Ctrl+Shift+8 bullets, Ctrl+Shift+7 numbers, Tab and Shift+Tab
indent list items, Shift+Enter line break, Ctrl+Enter page break, Ctrl+Shift+L/E/R/J align,
Ctrl+\\ clear formatting, Ctrl+Z undo, Ctrl+Y redo, Ctrl+N new document, Ctrl+O open a .docx or .md file,
Ctrl+P save as PDF. Ctrl+click opens a link.";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://30f55753c8428e2a7eb610e86fe5cb30@errors.soroi.dev/desktop-docs";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("soroi-docs", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("soroi-docs {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--print") => return print_file(args.get(1).ok_or("--print needs a file")?),
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("soroi-docs: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    if !opts.demo && opts.screenshot.is_none() {
        files::claim_markdown();
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Docs")
        .with_app_id("soroi-docs")
        .with_inner_size([1280.0, 900.0])
        .with_min_inner_size([480.0, 480.0])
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
    eframe::run_native("Docs", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts))))).map_err(|e| e.to_string())
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/soroi-docs-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}

fn print_file(path: &str) -> Result<(), String> {
    let (d, _) = files::read(std::path::Path::new(path)).map_err(|e| format!("{path}: {e}"))?;
    for b in &d.blocks {
        match b {
            doc::Block::Para(p) => match &p.kind {
                doc::Kind::Heading(n) => println!("{} {}", "#".repeat(*n as usize), p.text),
                doc::Kind::Item { depth, .. } => println!("{}- {}", "  ".repeat(*depth as usize), p.text),
                _ => println!("{}", p.text),
            },
            doc::Block::Other(v) => println!("{}", doc::json::node_text(v)),
            doc::Block::PageBreak | doc::Block::Rule => println!("---"),
        }
    }
    Ok(())
}
