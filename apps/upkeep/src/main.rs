#[macro_use]
extern crate soroi_desktop_report;

mod app;
mod apps;
mod auth;
mod browse;
mod check;
mod date;
mod demo;
mod format;
mod list;
mod pm;
mod progress;
mod risk;
mod settings;
mod theme;
mod upgrade;
mod version;
mod views;

use eframe::egui;

const USAGE: &str = "usage: upkeep [--theme <name>] [--page updates|packages] [--query <text>] [--update <package>] [--demo]
       upkeep --apps | --check

  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula
  --page    The page to open: updates (default) or packages.
  --query   Searches the repos and the AUR on the packages page.
  --update  Opens the updates page and asks to update this package alone, or these packages,
            split by commas.
            Beacon uses it for 'update <app>'.
  --apps    Prints the apps that packages installed, one per line: package, app name,
            subtitle and icon, split by tabs. Beacon's 'update <app>' lists them.
  --demo    Shows a made-up upgrade instead of this machine's, for screenshots.
  --check   Prints the check as text and exits. The exit code is 0 when nothing needs
            attention, 1 when the check fails and 3 when something needs attention.

Keys: F5 check again, Ctrl+U upgrade, Tab updates or packages, Ctrl+1 updates, Ctrl+2 packages,
      / search, arrows select (also while you type), Space marks for one install or update,
      Enter package page, Ctrl+I install, Ctrl+Shift+U update, Del remove.";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://7a415a4ac32004be922a9f9e6fd088fb@monitor.soroi.dev/desktop-upkeep";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("upkeep", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("--askpass") => std::process::exit(auth::askpass()),
        Some("--apps") => {
            apps::print();
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("upkeep {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => {}
    }
    pm::init(args.iter().any(|a| a == "--demo"));
    if args.iter().any(|a| a == "--check") {
        std::process::exit(print_check(args.iter().any(|a| a == "--demo")));
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("upkeep: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Upkeep")
        .with_app_id("upkeep")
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
    eframe::run_native("Upkeep", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts))))).map_err(|e| e.to_string())
}

fn print_check(demo: bool) -> i32 {
    let r = match check::run_now(demo) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("upkeep: {e}");
            return 1;
        }
    };
    let aur = r.count(check::Pkg::is_aur);
    let new = r.count(|p| p.old.is_none());
    if !pm::aur() {
        println!(
            "{}: {} packages ({new} new, {} removed), download {}, {} on disk",
            pm::os().name,
            r.pkgs.len(),
            r.removed.len(),
            format::size(r.download()),
            format::delta(r.size_delta())
        );
    } else {
        println!(
            "{} packages ({} repo, {aur} AUR, {new} new), download {}, {} on disk",
            r.pkgs.len(),
            r.pkgs.len() - aur,
            format::size(r.download()),
            format::delta(r.size_delta())
        );
    }
    if let Some(t) = r.last_upgrade {
        println!("Last full upgrade: {} ({})", date::day(t), date::ago(t, date::now()));
    }
    let label = |l: check::Level| match l {
        check::Level::Attention => "ATTENTION",
        check::Level::Caution => "caution",
        check::Level::Routine => "routine",
    };
    println!("Verdict: {}", label(r.verdict));
    for n in &r.notes {
        println!("\n[{}] {}: {}", label(n.level), n.tag, n.text);
        if !n.items.is_empty() {
            println!("    {}", n.items.join(" "));
        }
        if let Some(l) = &n.link {
            println!("    {l}");
        }
    }
    let flagged: Vec<_> = r.pkgs.iter().filter(|p| p.level != check::Level::Routine).collect();
    if !flagged.is_empty() {
        println!("\nFlagged packages:");
        for p in flagged {
            let tags: Vec<&str> = p.notes.iter().filter(|n| n.level != check::Level::Routine).map(|n| n.tag.as_str()).collect();
            println!("  {:<9} {:<28} {} -> {}  [{}]", label(p.level), p.name, p.old.as_deref().unwrap_or("new"), p.new, tags.join(", "));
        }
    }
    if r.verdict == check::Level::Attention { 3 } else { 0 }
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/upkeep-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}
