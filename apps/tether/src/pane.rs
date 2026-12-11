//! One shell: its PTY, the terminal state, and the threads that read and write the PTY.

use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use alacritty_terminal::event::{Event, EventListener, OnResize, WindowSize};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{self, Config as TermConfig, Osc52};
use alacritty_terminal::tty::{self, Options, Pty, Shell};
use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};
use eframe::egui;

use crate::graphics;
use crate::scan::{Mark, Scanner, Seg};
use crate::shell;

pub type Term = term::Term<Listener>;

/// Invisible marks in the first cell of a prompt line and of a command line.
pub const PROMPT_MARK: char = '\u{FDD0}';
pub const INPUT_MARK: char = '\u{FDD1}';

pub fn is_hidden_mark(c: char) -> bool {
    c == PROMPT_MARK || c == INPUT_MARK || graphics::is_mark(c)
}

#[derive(Clone)]
pub struct Listener {
    id: u64,
    tx: Sender<(u64, Event)>,
    ctx: egui::Context,
}

impl EventListener for Listener {
    fn send_event(&self, e: Event) {
        let _ = self.tx.send((self.id, e));
        self.ctx.request_repaint();
    }
}

#[derive(Default)]
pub struct Shared {
    pub graphics: graphics::Store,
    /// From OSC 7.
    pub cwd: Option<String>,
    /// Cell size in pixels, for picture sizes.
    pub cell: (u32, u32),
    pub exited: bool,
    pub last_exit: Option<i32>,
    /// History position of the last OSC 133 A, to find the prompt's first line at B.
    prompt_at: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub cols: usize,
    pub rows: usize,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

pub struct Pane {
    pub id: u64,
    pub term: Arc<FairMutex<Term>>,
    pub shared: Arc<Mutex<Shared>>,
    pty: Pty,
    writer: Sender<Vec<u8>>,
    pub size: Size,
    pub cell: (u32, u32),
    pub title: String,
}

pub struct Spawn {
    pub shell: Option<String>,
    /// A program to run instead of the shell.
    pub command: Option<Vec<String>>,
    pub cwd: Option<PathBuf>,
    pub size: Size,
    pub cell: (u32, u32),
    pub scrollback: usize,
    pub integration: bool,
}

fn terminfo() -> &'static str {
    let dirs = [
        dirs::home_dir().map(|h| h.join(".terminfo")),
        Some(PathBuf::from("/usr/share/terminfo")),
        Some(PathBuf::from("/usr/lib/terminfo")),
        Some(PathBuf::from("/etc/terminfo")),
        Some(PathBuf::from("/opt/homebrew/share/terminfo")),
    ];
    let found = dirs.iter().flatten().any(|d| {
        d.join("x").join("xterm-kitty").exists() || d.join("78").join("xterm-kitty").exists()
    });
    // Programs turn on Kitty features (keyboard protocol, graphics, undercurl) for xterm-kitty.
    if found {
        "xterm-kitty"
    } else {
        "xterm-256color"
    }
}

pub fn term_config(scrollback: usize) -> TermConfig {
    TermConfig {
        scrolling_history: scrollback,
        kitty_keyboard: true,
        osc52: Osc52::OnlyCopy,
        ..Default::default()
    }
}

/// Starts the shell in a new PTY. Its output waits in the PTY until `Pane::attach` reads it.
pub fn start(id: u64, s: &Spawn) -> std::io::Result<Pty> {
    let mut env = std::collections::HashMap::new();
    env.insert("TERM".into(), terminfo().into());
    env.insert("COLORTERM".into(), "truecolor".into());
    env.insert("TERM_PROGRAM".into(), "tether".into());
    env.insert(
        "TERM_PROGRAM_VERSION".into(),
        env!("CARGO_PKG_VERSION").into(),
    );
    let login_shell = s
        .shell
        .clone()
        .or_else(|| std::env::var("SHELL").ok())
        .unwrap_or_else(|| "/bin/sh".into());
    let (program, args) = match &s.command {
        Some(cmd) if !cmd.is_empty() => (cmd[0].clone(), cmd[1..].to_vec()),
        _ => {
            let mut words = login_shell.split_whitespace().map(String::from);
            let program = words.next().unwrap_or_else(|| "/bin/sh".into());
            let mut args: Vec<String> = words.collect();
            if s.integration && args.is_empty() {
                shell::inject(&program, &mut args, &mut env);
            }
            (program, args)
        }
    };
    let opts = Options {
        shell: Some(Shell::new(program, args)),
        working_directory: s.cwd.clone().filter(|d| d.is_dir()),
        drain_on_exit: true,
        env,
    };
    tty::new(&opts, window_size(s.size, s.cell), id)
}

impl Pane {
    pub fn spawn(
        id: u64,
        s: Spawn,
        tx: Sender<(u64, Event)>,
        ctx: egui::Context,
    ) -> std::io::Result<Pane> {
        let pty = start(id, &s)?;
        Pane::attach(id, s, pty, tx, ctx)
    }

    /// Wraps a running shell, from `start`, in a pane and starts reading its output.
    pub fn attach(
        id: u64,
        s: Spawn,
        mut pty: Pty,
        tx: Sender<(u64, Event)>,
        ctx: egui::Context,
    ) -> std::io::Result<Pane> {
        pty.on_resize(window_size(s.size, s.cell));
        let listener = Listener {
            id,
            tx,
            ctx: ctx.clone(),
        };
        let term = Arc::new(FairMutex::new(term::Term::new(
            term_config(s.scrollback),
            &s.size,
            listener.clone(),
        )));
        let shared = Arc::new(Mutex::new(Shared {
            cell: s.cell,
            ..Default::default()
        }));
        let (wtx, wrx) = channel::<Vec<u8>>();
        let read_file = pty.file().try_clone()?;
        let write_file = pty.file().try_clone()?;
        {
            let (term, shared, wtx) = (term.clone(), shared.clone(), wtx.clone());
            std::thread::Builder::new()
                .name("tether-pty-read".into())
                .spawn(move || reader(read_file, term, shared, wtx, listener, ctx))?;
        }
        std::thread::Builder::new()
            .name("tether-pty-write".into())
            .spawn(move || writer(write_file, wrx))?;
        Ok(Pane {
            id,
            term,
            shared,
            pty,
            writer: wtx,
            size: s.size,
            cell: s.cell,
            title: String::new(),
        })
    }

    pub fn write(&self, bytes: impl Into<Vec<u8>>) {
        let _ = self.writer.send(bytes.into());
    }

    pub fn resize(&mut self, size: Size, cell: (u32, u32)) {
        if size == self.size && cell == self.cell {
            return;
        }
        self.size = size;
        self.cell = cell;
        self.term.lock().resize(size);
        self.pty.on_resize(window_size(size, cell));
        if let Ok(mut sh) = self.shared.lock() {
            sh.cell = cell;
        }
    }

    pub fn exited(&self) -> bool {
        self.shared.lock().map(|s| s.exited).unwrap_or(true)
    }

    #[cfg(target_os = "linux")]
    fn fd(&self) -> RawFd {
        self.pty.file().as_raw_fd()
    }

    /// The working folder of the program in front, for new tabs and panes.
    pub fn cwd(&self) -> Option<PathBuf> {
        #[cfg(target_os = "linux")]
        {
            // SAFETY: tcgetpgrp only reads the PTY's foreground process group.
            let pgrp = unsafe { libc::tcgetpgrp(self.fd()) };
            for pid in [pgrp, self.pty.child().id() as i32] {
                if pid > 0
                    && let Ok(p) = std::fs::read_link(format!("/proc/{pid}/cwd"))
                {
                    return Some(p);
                }
            }
        }
        self.shared.lock().ok()?.cwd.clone().map(PathBuf::from)
    }

    /// The name of the program in front, like `nvim`, for the tab title.
    pub fn foreground(&self) -> Option<String> {
        #[cfg(target_os = "linux")]
        {
            // SAFETY: as in `cwd`.
            let pgrp = unsafe { libc::tcgetpgrp(self.fd()) };
            if pgrp > 0 {
                return std::fs::read_to_string(format!("/proc/{pgrp}/comm"))
                    .ok()
                    .map(|s| s.trim().to_string());
            }
        }
        None
    }
}

pub fn window_size(s: Size, cell: (u32, u32)) -> WindowSize {
    WindowSize {
        num_lines: s.rows as u16,
        num_cols: s.cols as u16,
        cell_width: cell.0 as u16,
        cell_height: cell.1 as u16,
    }
}

fn poll(fd: RawFd, events: i16, timeout_ms: i32) -> i32 {
    let mut p = libc::pollfd {
        fd,
        events,
        revents: 0,
    };
    // SAFETY: one valid pollfd on the stack.
    unsafe { libc::poll(&mut p, 1, timeout_ms) }
}

fn reader(
    mut file: File,
    term: Arc<FairMutex<Term>>,
    shared: Arc<Mutex<Shared>>,
    wtx: Sender<Vec<u8>>,
    listener: Listener,
    ctx: egui::Context,
) {
    let fd = file.as_raw_fd();
    let mut parser: Processor<StdSyncHandler> = Processor::new();
    let mut scanner = Scanner::default();
    let mut buf = vec![0u8; 1 << 16];
    let mut segs = Vec::new();
    loop {
        // Synchronized output holds bytes back until the program ends it, or until a timeout.
        let timeout = parser
            .sync_timeout()
            .sync_timeout()
            .map(|t| t.saturating_duration_since(Instant::now()).as_millis() as i32);
        let r = poll(fd, libc::POLLIN, timeout.unwrap_or(-1));
        if r == 0 {
            parser.stop_sync(&mut *term.lock());
            ctx.request_repaint();
            continue;
        }
        if r < 0 {
            if std::io::Error::last_os_error().kind() == ErrorKind::Interrupted {
                continue;
            }
            break;
        }
        let n = match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                continue;
            }
            // EIO: the shell and everything it started have exited.
            Err(_) => break,
        };
        scanner.feed(&buf[..n], &mut segs);
        let mut t = term.lock();
        for seg in segs.drain(..) {
            match seg {
                Seg::Bytes(r) => parser.advance(&mut *t, &buf[r]),
                Seg::Esc => parser.advance(&mut *t, b"\x1b"),
                Seg::Mark(m) => {
                    // Marks apply at their place in the stream, so held-back output goes first.
                    if parser.sync_timeout().sync_timeout().is_some() {
                        parser.stop_sync(&mut *t);
                    }
                    mark(m, &mut t, &mut parser, &shared, &wtx);
                }
            }
        }
        drop(t);
        ctx.request_repaint();
    }
    if let Ok(mut s) = shared.lock() {
        s.exited = true;
    }
    listener.send_event(Event::Exit);
}

fn history_pos(t: &Term) -> i64 {
    t.grid().history_size() as i64 + t.grid().cursor.point.line.0 as i64
}

fn push_mark(t: &mut Term, line: Line, col: usize, c: char) {
    if line < t.topmost_line() || line > t.bottommost_line() || col >= t.columns() {
        return;
    }
    let cell = &mut t.grid_mut()[line][Column(col)];
    if !cell.zerowidth().is_some_and(|z| z.contains(&c)) {
        cell.push_zerowidth(c);
    }
}

fn mark(
    m: Mark,
    t: &mut Term,
    parser: &mut Processor<StdSyncHandler>,
    shared: &Mutex<Shared>,
    wtx: &Sender<Vec<u8>>,
) {
    let Ok(mut sh) = shared.lock() else { return };
    match m {
        Mark::PromptStart => sh.prompt_at = Some(history_pos(t)),
        Mark::CommandStart => {
            let line = t.grid().cursor.point.line;
            let up = sh
                .prompt_at
                .take()
                .map(|a| (history_pos(t) - a).clamp(0, 50) as i32)
                .unwrap_or(0);
            push_mark(t, line - up, 0, PROMPT_MARK);
            push_mark(t, line, 0, INPUT_MARK);
        }
        Mark::OutputStart => {}
        Mark::CommandEnd(code) => sh.last_exit = code,
        Mark::Cwd(dir) => sh.cwd = Some(dir),
        Mark::Graphics(body) => {
            let cell = sh.cell;
            let out = sh.graphics.command(&body, cell);
            drop(sh);
            if let Some(r) = out.reply {
                let _ = wtx.send(r.into_bytes());
            }
            if let Some((slot, cols, rows, advance)) = out.place {
                let p = t.grid().cursor.point;
                push_mark(
                    t,
                    p.line,
                    p.column.0,
                    char::from_u32(graphics::MARK_BASE + slot).unwrap_or(' '),
                );
                if advance {
                    // Like printing: down to the picture's last row, then right of it.
                    for _ in 1..rows {
                        parser.advance(t, b"\n");
                    }
                    let col = (p.column.0 + cols as usize).min(t.columns().saturating_sub(1)) + 1;
                    parser.advance(t, format!("\x1b[{col}G").as_bytes());
                }
            }
        }
    }
}

fn writer(mut file: File, rx: Receiver<Vec<u8>>) {
    let fd = file.as_raw_fd();
    while let Ok(bytes) = rx.recv() {
        let mut rest = &bytes[..];
        while !rest.is_empty() {
            match file.write(rest) {
                Ok(0) => return,
                Ok(n) => rest = &rest[n..],
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    poll(fd, libc::POLLOUT, 1000);
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::Encoder;
    use alacritty_terminal::term::TermMode;
    use eframe::egui::{Key, Modifiers};

    fn screen(p: &Pane) -> String {
        let t = p.term.lock();
        let mut s = String::new();
        for l in 0..t.screen_lines() as i32 {
            for c in 0..t.columns() {
                s.push(t.grid()[Line(l)][Column(c)].c);
            }
            s.push('\n');
        }
        s
    }

    #[test]
    fn early_shell_keeps_its_output_until_attached() {
        let s = Spawn {
            shell: None,
            command: Some(
                ["sh", "-c", "printf early-hello; sleep 5"]
                    .map(String::from)
                    .to_vec(),
            ),
            cwd: None,
            size: Size { cols: 40, rows: 5 },
            cell: (1, 1),
            scrollback: 100,
            integration: false,
        };
        let pty = start(1, &s).unwrap();
        // The window and the GPU start here.
        std::thread::sleep(std::time::Duration::from_millis(300));
        let (tx, _rx) = channel();
        let p = Pane::attach(1, s, pty, tx, egui::Context::default()).unwrap();
        let deadline = Instant::now() + std::time::Duration::from_secs(3);
        while !screen(&p).contains("early-hello") && Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(screen(&p).contains("early-hello"), "{}", screen(&p));
    }

    fn wait(p: &Pane, what: impl Fn(&str) -> bool) -> String {
        for _ in 0..200 {
            let s = screen(p);
            if what(&s) {
                return s;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        screen(p)
    }

    fn spawn(cmd: &str) -> Pane {
        let (tx, _rx) = channel();
        let s = Spawn {
            shell: None,
            command: Some(vec!["sh".into(), "-c".into(), cmd.into()]),
            cwd: None,
            size: Size { cols: 60, rows: 10 },
            cell: (10, 20),
            scrollback: 100,
            integration: false,
        };
        Pane::spawn(1, s, tx, egui::Context::default()).unwrap()
    }

    /// Estonian layout: Shift plus the key left of 1, twice, types `~`. Through the PTY and parser.
    fn type_tilde(p: &Pane, enc: &mut Encoder) {
        let mode = *p.term.lock().mode();
        let shift = Modifiers::SHIFT;
        for (text, pressed) in [
            (None, true),
            (None, false),
            (Some("~"), true),
            (None, false),
        ] {
            if let Some(b) = enc.key(Key::Backtick, pressed, false, shift, text, mode) {
                p.write(b);
            }
        }
    }

    #[test]
    fn dead_tilde_reaches_the_program() {
        let p = spawn("stty -echo; printf 'ready\\n'; head -c 12 | od -An -c");
        wait(&p, |s| s.contains("ready"));
        let mut enc = Encoder::default();
        type_tilde(&p, &mut enc);
        p.write(enc.text("/x"));
        p.write(
            enc.key(
                Key::Enter,
                true,
                false,
                Modifiers::NONE,
                None,
                *p.term.lock().mode(),
            )
            .unwrap(),
        );
        p.write(b"\x04\x04".to_vec());
        let s = wait(&p, |s| s.contains("~"));
        assert!(s.contains("~   /   x  \\n"), "{s}");
    }

    #[test]
    fn dead_tilde_with_kitty_keyboard_protocol() {
        // The program asks for the Kitty protocol (disambiguate), like Neovim and Claude Code do.
        let p = spawn("stty raw -echo; printf '\\033[>1uready\\n'; head -c 6 | od -An -c");
        wait(&p, |s| s.contains("ready"));
        assert!(
            p.term
                .lock()
                .mode()
                .contains(TermMode::DISAMBIGUATE_ESC_CODES)
        );
        let mut enc = Encoder::default();
        type_tilde(&p, &mut enc);
        p.write(
            enc.key(
                Key::Escape,
                true,
                false,
                Modifiers::NONE,
                None,
                *p.term.lock().mode(),
            )
            .unwrap(),
        );
        let s = wait(&p, |s| s.contains("~"));
        // `~` as plain text, then Escape as CSI 27 u.
        assert!(s.contains("~ 033   [   2   7   u"), "{s}");
    }
}
