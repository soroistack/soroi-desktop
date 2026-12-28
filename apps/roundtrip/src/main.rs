#[macro_use]
extern crate soroi_desktop_report;

mod app;
mod cli;
mod demo;
mod drift;
mod format;
mod http;
mod json;
mod keys;
mod model;
mod openapi;
mod run;
mod settings;
mod store;
#[cfg(test)]
mod tests;
mod theme;
mod values;
mod views;

use eframe::egui;

const USAGE: &str = "usage: roundtrip [<project>] [--theme <name>]
       roundtrip --demo

Shows a project's HTTP API: the endpoints, inputs to try and flows that go through several
calls. Your AI agent reads the code, writes the description and keeps it up to date.

  --demo   A made-up café with a server that really answers. Nothing is kept.
  --theme  system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
           catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula

For agents, without a window. The project is the one of the folder, or --project <name>:
  --guide                    How to describe an API. Start here
  --list                     The projects
  --show [<endpoint|flow>]   What the project has, or all of one part. --show --all is everything
  --save [<file>]            Adds and changes parts, from a JSON file or stdin
  --import <file|URL>        Reads an OpenAPI 3 file
  --check                    Route files that changed after the description was written
  --cases <endpoint> [<case>]   Sends the cases and compares the status
  --run <flow>               Runs a flow
  --calls [<n>]              The last calls, with what was sent and answered
  --forget <project>         Removes a project from Roundtrip. The code stays
  --server <name>            Another server for --cases and --run
  --hook                     A Stop hook for Claude Code: asks for an update after route changes

Files: ~/.local/share/roundtrip, ~/.config/roundtrip/settings";

/// Where crash reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://9a1d2880d75d5867c2bfe868408e5842@monitor.soroi.dev/desktop-roundtrip";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("roundtrip", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("roundtrip {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => {}
    }
    if args.iter().any(|a| cli::COMMANDS.contains(&a.as_str())) {
        let store = store::Store::open().ok_or("There is no home folder")?;
        match cli::run(&store, &args) {
            Ok(out) if out.is_empty() => {}
            Ok(out) => println!("{out}"),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("roundtrip: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Roundtrip")
        .with_app_id("roundtrip")
        .with_inner_size([1360.0, 840.0])
        .with_min_inner_size([420.0, 480.0])
        .with_drag_and_drop(true);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let viewport = crate::theme::window::viewport(viewport);
    let native = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("Roundtrip", native, Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts)))))
        .map_err(|e| e.to_string())
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/roundtrip-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData { rgba: buf, width: info.width, height: info.height })
}
