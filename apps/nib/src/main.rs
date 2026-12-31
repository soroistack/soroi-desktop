//! Nib, a small code editor with Vim keys, made to review the code an AI agent writes.

#[macro_use]
extern crate soroi_desktop_report;

mod buffer;
mod color;
mod command;
mod complete;
mod diffview;
mod editor;
mod format;
mod git;
mod graph;
mod grid;
mod gui;
mod icons;
mod insert;
mod key;
mod keymap;
mod lsp;
mod motion;
mod mouse;
mod normal;
mod object;
mod ops;
mod paint;
mod palette;
mod panel;
mod picker;
mod preview;
mod projects;
mod register;
mod review;
mod search;
mod session;
mod settings;
mod shell;
mod syntax;
mod text;
mod tree;
mod ui;
#[cfg(test)]
mod vim;
mod why;
mod window;

use std::io::{IsTerminal, Read};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;

use eframe::egui;

use editor::Editor;
use text::pos;

const ERRORS_DSN: &str = "https://263107943e11ee0e4083cc451d4996ab@monitor.soroi.dev/desktop-nib";

const HELP: &str = "\
Usage: nib [options] [file ...]

  nib                 Open the files of last time in this folder
  nib file:12         Open a file at a line. nib +12 file does the same
  nib folder          Work in a folder
  nib --review        Review the changes that are not committed
  nib --review main   Review the changes since a commit, a branch or in a range like main..HEAD
  nib -               Read the text from a pipe

Options:
  -w, --wait          Come back to the shell when the window closes. Files of git and
                      temporary files always do this, so nib works as $EDITOR
  -R, --readonly      Do not change the files
  -h, --help          Show this help
  -V, --version       Show the version

Keys: Space shows the keys of most tools, : finds every command by its name.
Settings: ~/.config/nib/settings";

#[derive(Default)]
struct Args {
    files: Vec<(PathBuf, Option<usize>)>,
    readonly: bool,
    pipe: bool,
    /// The commits to review. Empty stands for the changes that are not committed.
    review: Option<String>,
    /// The shell waits until the window closes.
    wait: bool,
}

fn args() -> Result<Args, String> {
    let mut a = Args::default();
    let mut line = None;
    let mut plain = false;
    let mut all = std::env::args_os().skip(1).peekable();
    while let Some(s) = all.next() {
        let t = s.to_string_lossy().into_owned();
        match t.as_str() {
            _ if plain || !(t.starts_with('-') || t.starts_with('+')) => {
                let (name, at) = if Path::new(&s).exists() { (t.as_str(), None) } else { command::split_line(&t) };
                let path = if at.is_some() { PathBuf::from(name) } else { PathBuf::from(&s) };
                a.files.push((path, line.take().or(at)));
            }
            "--" => plain = true,
            "-" => a.pipe = true,
            "-R" | "--readonly" => a.readonly = true,
            "-w" | "--wait" => a.wait = true,
            "--review" => {
                let range = all.next_if(|n| !n.to_string_lossy().starts_with('-'));
                a.review = Some(range.map(|r| r.to_string_lossy().into_owned()).unwrap_or_default());
            }
            "-h" | "--help" => {
                println!("{HELP}");
                std::process::exit(0);
            }
            "-V" | "--version" => {
                println!("nib {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            _ if t.starts_with('+') => line = Some(t[1..].parse().unwrap_or(usize::MAX)),
            _ => return Err(format!("nib: unknown option {t}\n\n{HELP}")),
        }
    }
    // `nib file +12` works too.
    if let (Some(l), Some(f)) = (line, a.files.first_mut()) {
        f.1 = Some(l);
    }
    Ok(a)
}

extern "C" fn stop(_: libc::c_int) {
    gui::STOP.store(true, Ordering::Relaxed);
}

/// Starts Nib again on its own, so the shell is free. Gives back when Nib should run here.
fn detach(a: &Args) {
    let waits = |p: &PathBuf| {
        let p = std::path::absolute(p).unwrap_or_else(|_| p.clone());
        p.starts_with(std::env::temp_dir()) || p.components().any(|c| c.as_os_str() == ".git")
    };
    if a.wait || a.pipe || !std::io::stdin().is_terminal() || a.files.iter().any(|f| waits(&f.0)) {
        return;
    }
    let Ok(me) = std::env::current_exe() else { return };
    let mut c = Command::new(me);
    c.args(std::env::args_os().skip(1)).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // Its own session keeps it open when the terminal closes.
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    if c.spawn().is_ok() {
        std::process::exit(0);
    }
}

fn main() {
    let mut args = match args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    detach(&args);
    let reports = settings::Settings::load().0.crash_reports;
    soroi_desktop_report::init("nib", ERRORS_DSN, env!("CARGO_PKG_VERSION"), reports);
    settings::claim_code_files();
    let mut pipe = Vec::new();
    if args.pipe && std::io::stdin().read_to_end(&mut pipe).is_err() {
        eprintln!("nib: cannot read the text from the pipe");
        std::process::exit(2);
    }
    unsafe {
        libc::signal(libc::SIGTERM, stop as *const () as libc::sighandler_t);
        libc::signal(libc::SIGHUP, stop as *const () as libc::sighandler_t);
    }
    args.wait &= !args.files.is_empty();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Nib")
        .with_app_id("nib")
        .with_inner_size([1360.0, 860.0])
        .with_min_inner_size([360.0, 240.0]);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let viewport = soroi_desktop_theme::window::viewport(viewport);
    let native = eframe::NativeOptions { viewport, ..Default::default() };
    let app = move |cc: &eframe::CreationContext<'_>| {
        let app = gui::App::new(cc, |ed| start(ed, args, pipe));
        Ok(Box::new(app) as Box<dyn eframe::App>)
    };
    if let Err(e) = eframe::run_native("nib", native, Box::new(app)) {
        eprintln!("nib: the window did not open: {e}");
        std::process::exit(1);
    }
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../assets/icons/nib-256.png")));
    let mut reader = decoder.read_info().ok()?;
    let mut rgba = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut rgba).ok()?;
    (info.color_type == png::ColorType::Rgba && info.bit_depth == png::BitDepth::Eight).then(|| {
        rgba.truncate(info.buffer_size());
        egui::IconData { rgba, width: info.width, height: info.height }
    })
}

fn start(ed: &mut Editor, args: Args, pipe: Vec<u8>) {
    ed.regs.window = Some(ed.tx.window.clone());
    ed.load_history();
    let mut files = args.files;
    // One folder is the place to work in.
    if let [(dir, _)] = &files[..]
        && dir.is_dir()
    {
        ed.cwd = ed.full_path(dir);
        let _ = std::env::set_current_dir(&ed.cwd);
        files.clear();
    }
    ed.keep = files.is_empty() && !args.pipe && !args.readonly && !args.wait;
    if ed.keep {
        ed.load_session();
        ed.take_rescued();
    }
    if args.pipe {
        let id = ed.buf_id();
        let lines: Vec<String> =
            String::from_utf8_lossy(&pipe).trim_end_matches('\n').split('\n').map(String::from).collect();
        ed.set_text(id, &lines);
        ed.buf_mut().mark_saved();
        ed.set_cur(pos(0, 0));
    }
    for (i, (path, line)) in files.iter().enumerate().rev() {
        if !ed.open(path) {
            continue;
        }
        if args.readonly {
            ed.buf_mut().readonly = true;
        }
        if let Some(l) = line {
            let last = ed.buf().text.last();
            ed.set_cur(pos(l.saturating_sub(1).min(last), 0));
            if i == 0 {
                ed.center();
            }
        }
    }
    if let Some(range) = args.review {
        ed.open_diff(&range);
    }
    ed.refresh_repo();
    ed.follow_theme();
    ed.scroll_to_cursor();
}
