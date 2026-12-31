#[macro_use]
extern crate soroi_desktop_report;

mod account;
mod api;
mod app;
mod backend;
mod demo;
mod doc;
mod editor;
mod format;
mod images;
mod instance;
mod plan;
mod settings;
mod signin;
mod store;
mod sync;
mod theme;
mod views;

use eframe::egui;
use instance::Ask;

const USAGE: &str = "usage: soroi-notes [--open <page id> | --new] [--server <url>] [--theme <name>] [--demo]
       soroi-notes --done <page id> | --undone <page id>
       soroi-notes --search <text> | --show <page id> | --add <title>

Notes keeps every page on this computer. Connect a Soroi account in Settings to sync.

  --open    Opens this page. A Notes that already runs opens it in its window.
  --new     Starts a new page, in the running Notes when there is one.
  --done    Checks a task off without a window. --undone opens it again.
  --search  Prints the pages whose title or text has this text: id, title and snippet, split by tabs.
  --show    Prints a page as Markdown.
  --add     Adds a page with this title. Its text comes as Markdown on stdin. A running Notes adds it.
  --server  The Soroi Notes address that Settings connects to. Default: https://notes.soroi.dev,
            or SOROI_NOTES_URL. Local development: http://notes.soroi.localhost:3070
  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --demo    Shows made-up pages in memory, for screenshots.

Keys: Ctrl K search, Ctrl N new page, Ctrl S save now, Ctrl B bold, Ctrl I italic,
Ctrl D date and reminder, Ctrl T task, Shift Tab from the text to the title,
[[ link a page, Ctrl+click follow a link.";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://ec65241b5dd13d875f49d99a06089637@monitor.soroi.dev/desktop-notes";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("soroi-notes", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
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
        Some("--search") => return search(&args[1..].join(" ")),
        Some("--show") => return show(args.get(1).ok_or("--show needs a page id")?),
        Some("--add") => return add(&args[1..].join(" ")),
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("soroi-notes: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    if let Some((id, done)) = &opts.done {
        return mark_done(id, *done);
    }
    if !opts.demo && opts.screenshot.is_none() {
        let ask = if opts.new {
            Ask::New
        } else {
            opts.open.clone().map_or(Ask::Focus, Ask::Open)
        };
        if instance::send(&ask) {
            return Ok(());
        }
    }
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Notes")
        .with_app_id("soroi-notes")
        .with_inner_size([1240.0, 820.0])
        .with_min_inner_size([480.0, 480.0]);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let viewport = soroi_desktop_theme::window::viewport(viewport);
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

/// A running Notes holds the pages in memory, so it makes the change. Else the page file changes here.
fn open_store() -> Result<store::Store, String> {
    store::Store::open(store::Store::default_dir().ok_or("No data folder.")?)
}

/// `--search`: one line per page. An empty text lists every page.
fn search(text: &str) -> Result<(), String> {
    let store = open_store()?;
    for h in store.search(text.trim()) {
        println!("{}\t{}\t{}", h.id, h.title, h.snippet.unwrap_or_default());
    }
    Ok(())
}

fn show(id: &str) -> Result<(), String> {
    let store = open_store()?;
    let p = store.find(id).ok_or("Page not found.")?;
    println!("# {}\n\n{}", p.title, doc::to_markdown(&p.doc, &doc::Links::default()));
    Ok(())
}

/// `--add`: a running Notes adds the page itself, so its open copy of the pages stays right.
fn add(title: &str) -> Result<(), String> {
    let title = title.trim();
    if title.is_empty() {
        return Err("--add needs a title".into());
    }
    let mut markdown = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut markdown).map_err(|e| e.to_string())?;
    let file = std::env::temp_dir().join(format!("soroi-notes-add-{}.json", std::process::id()));
    let page = serde_json::json!({ "title": title, "markdown": markdown.trim() });
    std::fs::write(&file, page.to_string()).map_err(|e| e.to_string())?;
    if instance::send(&Ask::Add(file.clone())) {
        println!("Added \"{title}\".");
        return Ok(());
    }
    let _ = std::fs::remove_file(&file);
    let s = open_store()?.insert(title, doc::from_markdown(markdown.trim(), &doc::Links::default()));
    println!("Added \"{title}\" as {}.", s.id);
    Ok(())
}

fn mark_done(id: &str, done: bool) -> Result<(), String> {
    if instance::send(&Ask::Done(id.to_string(), done)) {
        return Ok(());
    }
    let mut store = store::Store::open(store::Store::default_dir().ok_or("No data folder.")?)?;
    let plan = store.find(id).ok_or("Page not found.")?.plan;
    if plan.done.is_none() {
        return Err("The page is not a task.".into());
    }
    store
        .set_plan(id, plan::Plan { done: Some(done), ..plan })
        .map(|_| ())
        .map_err(|e| e.to_string())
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
