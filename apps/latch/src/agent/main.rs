#[macro_use]
extern crate soroi_desktop_report;

#[cfg(not(target_os = "macos"))]
mod bus;
#[cfg(not(target_os = "macos"))]
mod card;
#[cfg(not(target_os = "macos"))]
mod helper;
#[cfg(not(target_os = "macos"))]
mod popup;

use std::process::exit;

const HELP: &str = "latch-agent: the password window of your desktop, in the Soroi look.
It opens when an app asks polkit for admin rights. Start it with your session.

Usage:
  latch-agent                       run until the session ends
  latch-agent --preview FILE.png    draw the window to a PNG, without opening it
        [--scale 1] [--state idle|typing|checking|failed|caps]
  latch-agent --version

It takes the theme from ~/.config/latch/settings.";

#[cfg(target_os = "macos")]
fn main() {
    eprintln!("latch-agent: macOS has its own password window. This one is for Linux.\n\n{HELP}");
    exit(2);
}

#[cfg(not(target_os = "macos"))]
fn main() {
    latch::init_reports();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        None => popup::run(),
        Some("--preview") => card::preview(&args[1..]),
        Some("--version" | "-V") => {
            println!("latch-agent {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("--help" | "-h") => {
            println!("{HELP}");
            Ok(())
        }
        Some(other) => {
            eprintln!("latch-agent: unknown option {other}\n\n{HELP}");
            exit(2);
        }
    };
    if let Err(e) = result {
        eprintln!("latch-agent: {e}");
        exit(1);
    }
}
