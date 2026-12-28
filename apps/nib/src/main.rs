//! Nib, a modal editor for the terminal.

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
mod panel;
mod picker;
mod preview;
mod register;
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

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossterm::event::{self, Event, KeyboardEnhancementFlags as Flags};
use crossterm::{execute, terminal};

use editor::{Editor, Msg};
use grid::Screen;
use key::{Input, Key};
use text::pos;

const HELP: &str = "\
Usage: nib [options] [file ...]

  nib                 Open the files of last time in this folder
  nib file:12         Open a file at a line. nib +12 file does the same
  nib folder          Work in a folder
  nib -               Read the text from a pipe

Options:
  -R, --readonly      Do not change the files
  -h, --help          Show this help
  -V, --version       Show the version

Keys: Space shows the keys of most tools, :help lists all of them.
Settings: ~/.config/nib/settings";

#[derive(Default)]
struct Args {
    files: Vec<(PathBuf, Option<usize>)>,
    readonly: bool,
    pipe: bool,
}

fn args() -> Result<Args, String> {
    let mut a = Args::default();
    let mut line = None;
    let mut plain = false;
    for s in std::env::args_os().skip(1) {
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

/// Set by SIGTERM and SIGHUP.
static STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn stop(_: libc::c_int) {
    STOP.store(true, Ordering::Relaxed);
}

fn enter() -> std::io::Result<()> {
    terminal::enable_raw_mode()?;
    execute!(
        std::io::stdout(),
        terminal::EnterAlternateScreen,
        event::EnableBracketedPaste,
        event::EnableFocusChange,
        event::EnableMouseCapture,
        event::PushKeyboardEnhancementFlags(Flags::DISAMBIGUATE_ESCAPE_CODES),
    )
}

fn leave() {
    let _ = execute!(
        std::io::stdout(),
        event::PopKeyboardEnhancementFlags,
        event::DisableMouseCapture,
        event::DisableFocusChange,
        event::DisableBracketedPaste,
        terminal::LeaveAlternateScreen,
    );
    let _ = std::io::stdout().write_all(b"\x1b[0 q\x1b[?25h");
    let _ = std::io::stdout().flush();
    let _ = terminal::disable_raw_mode();
}

/// Lets another program read the terminal. While the lock is held, Nib reads no keys.
type Gate = Arc<Mutex<()>>;

fn read_terminal(tx: Sender<Msg>, gate: Gate, wants: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        loop {
            if wants.load(Ordering::Acquire) {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            let Ok(_open) = gate.lock() else { return };
            let next = match event::poll(Duration::from_millis(100)) {
                Ok(false) => continue,
                Ok(true) => event::read(),
                Err(e) => Err(e),
            };
            let (msg, end) = match next {
                Ok(e) => (Msg::Term(e), false),
                Err(_) => (Msg::Gone, true),
            };
            if tx.send(msg).is_err() || end {
                return;
            }
        }
    });
}

fn main() {
    let args = match args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let mut pipe = Vec::new();
    if args.pipe && std::io::stdin().read_to_end(&mut pipe).is_err() {
        eprintln!("nib: cannot read the text from the pipe");
        std::process::exit(2);
    }
    if let Err(e) = enter() {
        leave();
        eprintln!("nib: this is not a terminal: {e}");
        std::process::exit(2);
    }
    let crash = Arc::new(Mutex::new(String::new()));
    let note = crash.clone();
    std::panic::set_hook(Box::new(move |info| {
        if let Ok(mut n) = note.lock() {
            *n = format!("{info}\n{}", std::backtrace::Backtrace::force_capture());
        }
    }));
    unsafe {
        libc::signal(libc::SIGTERM, stop as *const () as libc::sighandler_t);
        libc::signal(libc::SIGHUP, stop as *const () as libc::sighandler_t);
    }
    let (tx, rx) = channel();
    let size = terminal::size().map_or((80, 24), |(w, h)| (w as usize, h as usize));
    let (settings, bad) = settings::Settings::load();
    let cwd = std::env::current_dir().unwrap_or_else(|_| "/".into());
    let mut ed = Editor::new(size, settings, cwd, tx.clone());
    if let Some(b) = bad.into_iter().next() {
        ed.error(b);
    }
    let run = std::panic::AssertUnwindSafe(|| {
        start(&mut ed, args, pipe);
        run(&mut ed, &rx, tx)
    });
    let done = std::panic::catch_unwind(run);
    leave();
    match done {
        Ok(keep) => {
            if keep {
                ed.save_session();
            }
            ed.save_history();
            if !keep && let Some(dir) = ed.rescue() {
                eprintln!("nib: unsaved text is in {}", dir.display());
            }
            ed.lsp_stop();
            std::process::exit(ed.exit_code);
        }
        Err(_) => {
            let text = crash.lock().map(|c| c.clone()).unwrap_or_default();
            eprintln!("nib crashed. This is a bug.\n{text}");
            if let Some(dir) = ed.rescue() {
                eprintln!("Unsaved text is in {}", dir.display());
            }
            std::process::exit(101);
        }
    }
}

fn start(ed: &mut Editor, args: Args, pipe: Vec<u8>) {
    ed.regs.clipboard = true;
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
    ed.keep = files.is_empty() && !args.pipe && !args.readonly;
    if ed.keep {
        ed.load_session();
    }
    if args.pipe {
        let id = ed.buf_id();
        let lines: Vec<String> =
            String::from_utf8_lossy(&pipe).trim_end_matches('\n').split('\n').map(String::from).collect();
        ed.set_text(id, &lines);
        ed.commit();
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
    ed.refresh_repo();
    ed.scroll_to_cursor();
}

/// Runs until the user quits. False when the terminal went away or the system ends the program.
fn run(ed: &mut Editor, rx: &Receiver<Msg>, tx: Sender<Msg>) -> bool {
    let mut screen = Screen::default();
    let gate = Gate::default();
    let wants = Arc::new(AtomicBool::new(false));
    read_terminal(tx, gate.clone(), wants.clone());
    let mut out = std::io::BufWriter::with_capacity(1 << 16, std::io::stdout());
    while !ed.quit {
        if ed.dirty {
            ed.dirty = false;
            ed.settle();
            let (grid, cursor) = ed.draw();
            if screen.draw(grid, cursor, &mut out).is_err() {
                return false;
            }
        }
        match rx.recv_timeout(ed.wait()) {
            Ok(m) => {
                if !take(ed, m, &mut screen) {
                    return false;
                }
                // Keys that came during a draw go in together.
                let from = Instant::now();
                while !ed.quit && from.elapsed() < Duration::from_millis(12) {
                    let Ok(m) = rx.try_recv() else { break };
                    if !take(ed, m, &mut screen) {
                        return false;
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return false,
        }
        if STOP.load(Ordering::Relaxed) {
            return false;
        }
        ed.tick();
        let job = ed.run.take();
        if job.is_some() || std::mem::take(&mut ed.suspend) {
            wants.store(true, Ordering::Release);
            let hold = gate.lock();
            leave();
            match job {
                Some((cmd, dir)) => {
                    let done = std::process::Command::new(&cmd[0]).args(&cmd[1..]).current_dir(dir).status();
                    if let Err(e) = done {
                        ed.error(format!("{}: {e}", cmd[0]));
                    }
                }
                None => unsafe {
                    libc::raise(libc::SIGTSTP);
                },
            }
            if enter().is_err() {
                return false;
            }
            drop(hold);
            wants.store(false, Ordering::Release);
            if let Ok((w, h)) = terminal::size() {
                ed.size = (w as usize, h as usize);
                ed.layout();
            }
            screen.reset();
            ed.came_back();
        }
    }
    ed.keep
}

/// Hands a message to the editor. False when the terminal is gone.
fn take(ed: &mut Editor, m: Msg, screen: &mut Screen) -> bool {
    match m {
        Msg::Term(Event::Key(e)) => {
            if e.kind != event::KeyEventKind::Release
                && let Some(k) = Key::from_event(e)
            {
                ed.key(k);
            }
        }
        Msg::Term(Event::Paste(s)) => ed.input(Input::Text(s.replace("\r\n", "\n").replace('\r', "\n"))),
        Msg::Term(Event::Mouse(m)) => ed.mouse(m),
        Msg::Term(Event::Resize(w, h)) => {
            ed.size = (w as usize, h as usize);
            ed.layout();
            ed.scroll_to_cursor();
            screen.reset();
            ed.dirty = true;
        }
        Msg::Term(Event::FocusGained) => ed.came_back(),
        Msg::Term(Event::FocusLost) => {
            ed.focused = false;
            let open: Vec<usize> = ed.bufs.keys().copied().collect();
            open.into_iter().for_each(|b| ed.autosave(b));
        }
        Msg::Job(f) => {
            f(ed);
            ed.dirty = true;
        }
        Msg::Lsp(id, v) => ed.lsp_message(id, v),
        Msg::LspGone(id) => ed.lsp_gone(id),
        Msg::Gone => return false,
    }
    true
}
