#[macro_use]
extern crate soroi_desktop_report;

mod app;
mod clipboard;
mod date;
mod demo;
mod format;
mod fs;
mod net;
mod pick;
mod places;
#[cfg(target_os = "linux")]
mod portal;
/// The file chooser portal is a freedesktop.org service. Other systems keep their own dialogs.
#[cfg(not(target_os = "linux"))]
mod portal {
    pub const SERVE: &str = "--portal";
    pub const PICK: &str = "--pick";

    pub fn serve() -> Result<(), String> {
        Err("the file chooser portal runs on Linux only".into())
    }

    pub mod install {
        pub fn install() -> Result<(), String> {
            super::serve()
        }

        pub fn remove() -> Result<(), String> {
            super::serve()
        }
    }
}
mod preview;
mod remote;
mod search;
mod settings;
mod soroi;
mod theme;
mod thumbs;
mod views;

use eframe::egui;

const USAGE: &str = "usage: burrow [PATH] [--theme <name>] [--hidden] [--demo]
       burrow --search <text> [--inside] [--scope everywhere|home|here]
       burrow --find <text>
       burrow --grep <text>
       burrow --trash <path>...
       burrow --install-portal | --remove-portal

  PATH      The folder to open, or a file to show in its folder. A file:// URI works too.
  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --hidden  Shows hidden files.
  --search  Opens with a search of the whole system.
  --inside  Searches the text in the files too.
  --find    Prints the best matches in the whole system, without a window.
  --grep    Prints the files that have the text in them, without a window.
  --trash   Moves these files or folders to the trash, without a window.
  --install-portal
            Makes Burrow the file chooser of this user's apps. --remove-portal undoes it.
  --demo    Opens a made-up home folder instead of yours, for screenshots.

Keys: Enter open, Backspace up, Alt+Left back, F2 rename, Del trash, Ctrl+Z undo trash,
Ctrl+C/X/V copy, cut and paste, Ctrl+Shift+C copy the path,
Ctrl+Shift+N new folder, Ctrl+F search everything,
Ctrl+Shift+F search the text in files too,
/ filter this folder, Ctrl+L type a path,
Ctrl+H hidden files, Tab next list, F4 terminal, F5 reload.";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://089205b94747d073cc16ab6d4f640a31@monitor.soroi.dev/desktop-burrow";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("burrow", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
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
        Some(mode @ ("--find" | "--grep")) => {
            let home = dirs::home_dir().ok_or("no home folder")?;
            let text = args.get(1..).unwrap_or_default().join(" ");
            let place = search::Place::system(&home);
            return if mode == "--grep" { search::grep(&place, &text) } else { search::find(&place, &text) };
        }
        Some("--trash") => return trash(&args[1..]),
        Some(clipboard::SERVE) => return clipboard::serve(args.get(1).map(String::as_str)),
        Some(portal::SERVE) => return portal::serve(),
        Some("--install-portal") => return portal::install::install(),
        Some("--remove-portal") => return portal::install::remove(),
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
        .with_min_inner_size([480.0, 480.0])
        .with_drag_and_drop(true);
    if opts.pick.is_some() {
        viewport = pick::viewport(viewport);
    }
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
    eframe::run_native("Burrow", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts))))).map_err(|e| e.to_string())
}

/// `--trash`: moves each path and prints it. It stops at the first one that fails.
fn trash(paths: &[String]) -> Result<(), String> {
    if paths.is_empty() {
        return Err("--trash needs a path".into());
    }
    let bin = fs::trash::Trash::home().ok_or("no trash folder")?;
    for p in paths {
        bin.put(std::path::Path::new(p)).map_err(|e| format!("{p}: {e}"))?;
        println!("Moved {p} to the trash");
    }
    Ok(())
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
