#[macro_use]
extern crate soroi_desktop_report;

mod app;
mod backend;
mod builtin;
#[cfg(not(target_os = "macos"))]
mod ipc;
mod library;
mod paint;
mod rotation;
mod settings;
mod theme;
mod thumbs;
mod views;
#[cfg(not(target_os = "macos"))]
mod wall;

use eframe::egui;

const USAGE: &str = "usage: backdrop [--apply | --daemon | --status] [--at HH:MM] [--theme <name>]
       backdrop --set <image file or set name>

  (none)    Opens the window.
  --apply   Shows the image for this time once, then exits. Use it at login and on resume.
  --daemon  Keeps the image in step with the clock. Only one runs at a time.
  --status  Prints the picture or the set, the image for now and the next change.
  --set     Shows this image from now on, or this set from the library, and saves it.
  --at      Pretends the clock shows this time (with --status or the window).
  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula

Settings: ~/.config/backdrop/settings.";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://6b98a6bc255df7e6588c1841d189e029@monitor.soroi.dev/desktop-backdrop";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("backdrop", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let at = args
        .iter()
        .position(|a| a == "--at")
        .and_then(|i| args.get(i + 1))
        .map(|v| app::parse_at(v))
        .transpose()
        .unwrap_or_else(|e| fail(&e));
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("backdrop {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--apply") => {
            let img = rotation::apply_now(app::now(at)).unwrap_or_else(|e| {
                eprintln!("backdrop: {e}");
                std::process::exit(1);
            });
            println!("{}", img.display());
            return Ok(());
        }
        Some("--daemon") => return rotation::daemon(),
        Some("--set") => return set(&args[1..].join(" ")),
        Some("--status") => {
            status(app::now(at));
            return Ok(());
        }
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| fail(&e));
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Backdrop")
        .with_app_id("backdrop")
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([480.0, 480.0]);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let viewport = crate::theme::window::viewport(viewport);
    let mut native = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    if opts.screenshot.is_some() {
        // Without vsync the app renders on a hidden workspace too.
        native.glow_options.vsync = false;
    }
    eframe::run_native(
        "Backdrop",
        native,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts)))),
    )
    .map_err(|e| e.to_string())
}

fn fail(e: &str) -> ! {
    eprintln!("backdrop: {e}\n\n{USAGE}");
    std::process::exit(2);
}

fn set(what: &str) -> Result<(), String> {
    let mut s = settings::Settings::load();
    let file = std::path::Path::new(what.trim());
    if file.is_file() {
        if !library::is_image(file) {
            return Err(format!("{} is not an image", file.display()));
        }
        s.mode = settings::Mode::Picture;
        s.picture = settings::Picture::File(std::fs::canonicalize(file).map_err(|e| e.to_string())?);
    } else {
        let set = library::find(&s.library, what.trim()).ok_or_else(|| {
            let names: Vec<String> = library::scan_all(&s.library).into_iter().map(|x| x.name).collect();
            format!("no image file or set named \"{what}\"; sets: {}", names.join(", "))
        })?;
        s.mode = settings::Mode::Timed;
        s.set = set.name;
    }
    s.save();
    let shown = rotation::apply_now(chrono::Local::now())?;
    println!("Shows {}", shown.display());
    Ok(())
}

fn status(now: chrono::DateTime<chrono::Local>) {
    let s = settings::Settings::load();
    println!("library  {}", s.library.display());
    match s.mode {
        settings::Mode::Picture => println!("picture  {}", s.picture.label()),
        settings::Mode::Timed => {
            println!("set      {}", if s.set.is_empty() { "-" } else { &s.set });
            if let Some(set) = library::find(&s.library, &s.set) {
                let kind = match set.kind {
                    library::Kind::ByHour => "by hour".to_string(),
                    library::Kind::Cycle => format!("every {} min", s.every),
                };
                println!("rotation {kind}, {} images", set.images.len());
            }
        }
    }
    match rotation::plan(&s, now) {
        Ok(p) => {
            println!("now      {}", p.image.display());
            let next = p
                .next
                .map_or("-".to_string(), |n| n.format("%Y-%m-%d %H:%M").to_string());
            println!("next     {next}");
        }
        Err(e) => println!("now      {e}"),
    }
    println!(
        "link     {}",
        s.link
            .as_ref()
            .map_or("-".to_string(), |l| l.display().to_string())
    );
    println!(
        "daemon   {}",
        if rotation::daemon_running() {
            "running"
        } else {
            "not running"
        }
    );
    for shown in backend::query() {
        println!("shown    {}", shown.display());
    }
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!(
        "../assets/icons/backdrop-256.png"
    )));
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
