#[macro_use]
extern crate soroi_desktop_report;

mod access;
mod address;
mod apps;
mod browser;
mod demo;
mod extension;
mod keys;
mod links;
mod lists;
mod mcp;
mod names;
mod pages;
mod plain;
mod rules;
mod search;
mod settings;
mod tabs;
mod theme;
mod tools;
mod trim;

use std::path::Path;

use browser::Start;
use settings::{Dirs, Run};

const ERRORS_DSN: &str = "https://309aeae345f445c01bfb287049f03ee9@monitor.soroi.dev/desktop-rove";

const USAGE: &str = "usage: rove [--space=NAME] [URL or file]
       rove --demo
       rove mcp --key KEY [--space=NAME | --demo]

  URL      opens the page in a new tab. Without it, Rove opens a new window
  --space  opens a second Rove with its own logins, like --space=work. a-z, 0-9 and - only
  --demo   opens test pages with ads and cookie banners, with no saved data
  mcp      runs the MCP server for an AI app. It works while Rove is open.

rove://settings connects an AI app and gives the command with its key.";

fn main() {
    if browser::is_helper_process() {
        return;
    }
    let reports = settings::crash_reports();
    soroi_desktop_report::init("rove", ERRORS_DSN, env!("CARGO_PKG_VERSION"), reports);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let space = args.iter().find_map(|a| a.strip_prefix("--space="));
    if space.is_some_and(|name| !settings::is_space(name)) {
        fail(USAGE, 2);
    }
    let run =
        if args.iter().any(|a| a == "--demo") { Run::Demo } else { space.map_or(Run::Main, |s| Run::Space(s.into())) };
    let is_input = |a: &&str| *a != "--demo" && !a.starts_with("--space=");
    let rest: Vec<&str> = args.iter().map(String::as_str).filter(is_input).collect();
    match rest[..] {
        ["-h" | "--help"] => println!("{USAGE}"),
        ["-V" | "--version"] => println!("rove {}", env!("CARGO_PKG_VERSION")),
        ["mcp"] | ["mcp", "--key", _] => match access::socket_path(&run) {
            Ok(path) => mcp::serve(&path, rest.get(2).unwrap_or(&"")),
            Err(e) => fail(&format!("rove: {e}"), 1),
        },
        [] => open(None, run),
        [input] if !input.starts_with('-') => match typed_address(Path::new(""), input) {
            Some(url) => open(Some(url), run),
            None => fail(&format!("rove: {input} is no web address and no file"), 1),
        },
        _ => fail(USAGE, 2),
    }
}

/// `dir` is the folder where the person typed it.
fn typed_address(dir: &Path, input: &str) -> Option<String> {
    let file = std::fs::canonicalize(dir.join(input)).ok().map(|path| address::of_file(&path));
    file.or_else(|| address::resolve(input))
}

fn fail(text: &str, code: i32) {
    eprintln!("{text}");
    std::process::exit(code);
}

fn open(url: Option<String>, run: Run) {
    if cfg!(no_cef) {
        fail("rove: this build has no Chromium. See apps/rove/README.md for the CEF_PATH of the build.", 1);
    }
    let dirs = Dirs::new(&run);
    let data = (run == Run::Demo).then(|| dirs.data.parent().map(Path::to_path_buf)).flatten();
    if let Err(e) = browser::run(Start { dirs, run, url }) {
        fail(&format!("rove: {e}"), 1);
    }
    if let Some(data) = data {
        let _ = std::fs::remove_dir_all(data);
    }
}
