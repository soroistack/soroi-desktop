#[macro_use]
extern crate soroi_desktop_report;

mod cli;
mod features;
mod image;
mod launch;
mod platform;
mod settings;
mod shell;
mod theme;

use cli::{Cmd, Options, USAGE};

/// Where crash and bug reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://ae6234ce8d856040e0c659adfb0dc42a@monitor.soroi.dev/desktop-viewfinder";

fn main() {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("viewfinder", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return;
        }
        Some("-V" | "--version") => {
            println!("viewfinder {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        _ => {}
    }
    let opts = Options::parse(&args).unwrap_or_else(|e| {
        eprintln!("viewfinder: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    let result = match opts.cmd.clone() {
        Cmd::Launch => launch::launch(&opts),
        Cmd::Select if cfg!(target_os = "macos") && opts.frozen.is_none() => launch::capture_mac(&opts),
        Cmd::Select => features::select::run(opts),
        Cmd::Edit(path) => features::edit::run(path, opts),
        Cmd::Trim(path) => features::trim::run(path, opts),
        Cmd::Record(geometry) => features::record::run(&geometry, &opts),
        Cmd::Shot(path) => features::select::shot(&path, opts.monitor.as_deref()),
        Cmd::Stop => {
            features::record::stop();
            Ok(())
        }
    };
    if let Err(e) = result {
        eprintln!("viewfinder: {e}");
        std::process::exit(1);
    }
}
