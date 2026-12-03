mod cli;
mod features;
mod image;
mod launch;
mod platform;
mod shell;
mod theme;

use cli::{Cmd, Options, USAGE};

fn main() {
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
