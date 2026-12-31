#[macro_use]
extern crate soroi_desktop_report;

mod actions;
mod app;
mod cache;
mod demo;
mod format;
mod mounts;
mod scan;
mod settings;
mod sunburst;
mod theme;
mod tree;
mod views;

use std::io::Write;

use eframe::egui;

const USAGE: &str = "usage: headroom [folder] [--disks] [--theme <name>] [--demo] [--print <folder>]

  folder    Scans this folder. Without it Headroom scans the disk that holds your home folder.
  --disks   Opens on the list of disks instead of scanning one.
  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --demo    Shows a made-up home folder instead of this machine's, for screenshots.
  --print   Scans the folder, prints its largest items as text and saves the scan.

Keys: click a folder to zoom in, Backspace up, arrows select, Enter open, Ctrl+O show in the
file manager, Ctrl+C copy path, Del move to trash, Ctrl+R or F5 refresh, Ctrl+D disks.";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://382c7c62a32c25808ca45d8da96835ad@monitor.soroi.dev/desktop-headroom";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("headroom", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("headroom {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--print") => {
            let path = args.get(1).map(std::path::PathBuf::from).or_else(dirs::home_dir).ok_or("no folder given")?;
            return print(path);
        }
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("headroom: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Headroom")
        .with_app_id("headroom")
        .with_inner_size([1360.0, 860.0])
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
    eframe::run_native("Headroom", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts)))))
        .map_err(|e| e.to_string())
}

/// `--print`: the folder's total, then its twenty largest items.
fn print(path: std::path::PathBuf) -> Result<(), String> {
    let started = std::time::Instant::now();
    let path = std::fs::canonicalize(&path).unwrap_or(path);
    let t = scan::run_now(path)?;
    let took = started.elapsed().as_secs_f64();
    let bytes = cache::encode(&t, took);
    cache::write(&t.root_path, &bytes);
    let root = t.root();
    // `headroom --print | head` closes the pipe early. That is not an error.
    let mut out = std::io::stdout().lock();
    let _ = writeln!(
        out,
        "{}  {}  {}  in {}",
        t.root_path.display(),
        format::size(root.size),
        format::count(root.files.into(), "file", "files"),
        format::duration(took)
    );
    if t.denied > 0 {
        let _ = writeln!(out, "{}", format::count(t.denied, "folder unreadable", "folders unreadable"));
    }
    for &id in t.children(tree::ROOT).iter().take(20) {
        let n = t.get(id);
        let mark = match n.kind {
            tree::Kind::Dir => "/",
            tree::Kind::Mount => "  (other filesystem)",
            tree::Kind::Denied => "  (cannot read)",
            tree::Kind::File => "",
            tree::Kind::Rest => "  (merged)",
        };
        let _ = writeln!(out, "{:>10}  {:>5}  {}{mark}", format::size(n.size), format::percent(n.size, root.size), t.name(id));
    }
    Ok(())
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/headroom-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}
