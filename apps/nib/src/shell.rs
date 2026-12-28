//! Shells and programs in a window.

use std::collections::HashMap;
use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use alacritty_terminal::event::{Event, EventListener, OnResize, WindowSize};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::term::{self, Config, TermMode};
use alacritty_terminal::tty::{self, Options, Pty, Shell};
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Processor, StdSyncHandler};

use crate::buffer::{BufId, Buffer, Role, Span};
use crate::color::{BOLD, ITALIC, Rgb, STRIKE, Style, Theme, UNDERCURL, UNDERLINE};
use crate::editor::{Editor, Job, Mode, Msg, Tx};
use crate::grid::{Grid, Rect, Shape};
use crate::key::{Code, Input, Key};
use crate::mouse::{Button, Kind, MouseEvent};
use crate::register::{Reg, Shape as RegShape};
use crate::text::{Pos, Text, from_vis, pos};
use crate::window::{WinId, gutter};

type Term = term::Term<Listener>;

#[derive(Clone)]
pub struct Listener {
    id: BufId,
    tx: Tx,
    writer: Sender<Vec<u8>>,
}

impl Listener {
    fn job(&self, f: impl FnOnce(&mut Editor) + Send + 'static) {
        let job: Job = Box::new(f);
        let _ = self.tx.send(Msg::Job(job));
    }
}

impl EventListener for Listener {
    fn send_event(&self, e: Event) {
        let id = self.id;
        match e {
            Event::PtyWrite(s) => {
                let _ = self.writer.send(s.into_bytes());
            }
            Event::Title(s) => self.job(move |ed| {
                if ed.terms.get(&id).is_some_and(|t| t.command.is_none())
                    && let Some(b) = ed.bufs.get_mut(&id)
                {
                    b.title = s.chars().filter(|c| !c.is_control()).collect();
                }
            }),
            Event::ClipboardStore(_, text) => {
                self.job(move |ed| ed.regs.yank(Some('+'), Reg { text, shape: RegShape::Chars }))
            }
            Event::ColorRequest(i, show) => {
                let writer = self.writer.clone();
                self.job(move |ed| {
                    let th = &ed.theme;
                    let c = match i {
                        257 => th.base,
                        i if i < 256 => palette(th, i as u8),
                        _ => th.text,
                    };
                    let _ =
                        writer.send(show(alacritty_terminal::vte::ansi::Rgb { r: c.0, g: c.1, b: c.2 }).into_bytes());
                })
            }
            _ => {}
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Size {
    cols: usize,
    rows: usize,
}

impl Size {
    fn window(self) -> WindowSize {
        WindowSize { num_lines: self.rows as u16, num_cols: self.cols as u16, cell_width: 0, cell_height: 0 }
    }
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

pub struct Terminal {
    term: Arc<FairMutex<Term>>,
    pty: Option<Pty>,
    writer: Sender<Vec<u8>>,
    size: Size,
    /// What `:terminal make` runs. A shell has none.
    command: Option<String>,
    pub done: bool,
    /// There is output that the last copy of the text does not have.
    fresh: Arc<AtomicBool>,
    /// When Escape was pressed. It waits here, because a second one soon after goes to normal mode.
    esc: Option<Instant>,
    /// `C-\` was pressed.
    slash: bool,
}

impl Drop for Terminal {
    fn drop(&mut self) {
        // The PTY ends its program and waits for it, which can take long.
        let pty = self.pty.take();
        std::thread::spawn(move || drop(pty));
    }
}

impl Terminal {
    fn start(
        l: &Listener,
        rx: Receiver<Vec<u8>>,
        size: Size,
        command: Option<String>,
        dir: &std::path::Path,
    ) -> std::io::Result<Terminal> {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
        let args = command.as_ref().map_or(vec![], |c| vec!["-c".into(), c.clone()]);
        let env = [("TERM", "xterm-256color"), ("COLORTERM", "truecolor"), ("TERM_PROGRAM", "nib")];
        let options = Options {
            shell: Some(Shell::new(shell, args)),
            working_directory: Some(dir.to_path_buf()),
            drain_on_exit: true,
            env: env.map(|(k, v)| (k.into(), v.into())).into_iter().collect::<HashMap<String, String>>(),
        };
        let pty = tty::new(&options, size.window(), l.id as u64)?;
        let config = Config { scrolling_history: 5000, ..Config::default() };
        let term = Arc::new(FairMutex::new(Term::new(config, &size, l.clone())));
        let fresh = Arc::new(AtomicBool::new(false));
        let (read, write) = (pty.file().try_clone()?, pty.file().try_clone()?);
        let (t, l2, f, pid) = (term.clone(), l.clone(), fresh.clone(), pty.child().id());
        let shows_end = command.is_some();
        std::thread::spawn(move || reader(read, t, l2, f, shows_end.then_some(pid)));
        std::thread::spawn(move || writer(write, rx));
        let writer = l.writer.clone();
        Ok(Terminal { term, pty: Some(pty), writer, size, command, done: false, fresh, esc: None, slash: false })
    }

    fn write(&self, b: impl Into<Vec<u8>>) {
        let _ = self.writer.send(b.into());
    }

    fn paste(&self, s: &str) {
        // An escape code in the text could end the paste early and type keys.
        let s: String = s.chars().filter(|c| *c != '\x1b').collect();
        let s = s.replace('\n', "\r");
        if self.term.lock().mode().contains(TermMode::BRACKETED_PASTE) {
            self.write(format!("\x1b[200~{s}\x1b[201~"));
        } else {
            self.write(s);
        }
    }

    fn resize(&mut self, size: Size) {
        if size == self.size {
            return;
        }
        self.size = size;
        self.term.lock().resize(size);
        if let Some(p) = &mut self.pty {
            p.on_resize(size.window());
        }
        self.fresh.store(true, Ordering::Relaxed);
    }

    /// The program that closing would stop. A shell that waits for a command does not count.
    pub fn busy(&self) -> Option<i32> {
        let p = self.pty.as_ref().filter(|_| !self.done)?;
        // SAFETY: only reads which process group is in front.
        let front = unsafe { libc::tcgetpgrp(p.file().as_raw_fd()) };
        (self.command.is_some() || (front > 0 && front != p.child().id() as i32)).then_some(front)
    }

    pub fn cursor_shape(&self) -> Shape {
        match self.term.lock().cursor_style().shape {
            CursorShape::Beam => Shape::Bar,
            CursorShape::Underline => Shape::Underline,
            _ => Shape::Block,
        }
    }
}

fn poll(fd: RawFd, events: i16, ms: i32) -> i32 {
    let mut p = libc::pollfd { fd, events, revents: 0 };
    // SAFETY: one valid pollfd on the stack.
    unsafe { libc::poll(&mut p, 1, ms) }
}

/// The exit code of a program, without taking it from the PTY, which waits for it too.
fn exit_code(pid: u32) -> Option<i32> {
    // SAFETY: `info` is plain data that waitid fills.
    unsafe {
        let mut info: libc::siginfo_t = std::mem::zeroed();
        let done = libc::waitid(libc::P_PID, pid, &mut info, libc::WEXITED | libc::WNOWAIT);
        (done == 0 && info.si_code == libc::CLD_EXITED).then(|| info.si_status())
    }
}

/// Reads the output until the program ends. With a `pid` the end shows in the text.
fn reader(mut file: File, term: Arc<FairMutex<Term>>, l: Listener, fresh: Arc<AtomicBool>, pid: Option<u32>) {
    let fd = file.as_raw_fd();
    let mut parser: Processor<StdSyncHandler> = Processor::new();
    let mut buf = vec![0u8; 1 << 16];
    let drawn = Arc::new(AtomicBool::new(true));
    let show = || {
        fresh.store(true, Ordering::Relaxed);
        // One message is enough until the editor drew.
        if drawn.swap(false, Ordering::AcqRel) {
            let drawn = drawn.clone();
            l.job(move |_| drawn.store(true, Ordering::Release));
        }
    };
    loop {
        // Programs can hold back output until a frame is complete.
        let wait = parser.sync_timeout().sync_timeout();
        let ms = wait.map_or(-1, |t| t.saturating_duration_since(Instant::now()).as_millis() as i32);
        let ready = poll(fd, libc::POLLIN, ms);
        if ready == 0 {
            parser.stop_sync(&mut *term.lock());
            show();
            continue;
        }
        if ready < 0 {
            if std::io::Error::last_os_error().kind() == ErrorKind::Interrupted {
                continue;
            }
            break;
        }
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => parser.advance(&mut *term.lock(), &buf[..n]),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => continue,
            // The program and everything it started have ended.
            Err(_) => break,
        }
        show();
    }
    if let Some(pid) = pid {
        let end = match exit_code(pid) {
            Some(0) => "done".to_string(),
            Some(n) => format!("exit code {n}"),
            None => "stopped".to_string(),
        };
        let mut t = term.lock();
        let gap = if t.grid().cursor.point.column.0 > 0 { "\r\n" } else { "" };
        parser.advance(&mut *t, format!("{gap}\x1b[0;2m[{end}]\x1b[0m").as_bytes());
    }
    show();
    let id = l.id;
    l.job(move |ed| ed.terminal_done(id));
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

/// The bytes a terminal sends for a key.
fn key_bytes(k: Key, mode: TermMode) -> Vec<u8> {
    let mods = 1 + 2 * k.alt as u8 + 4 * k.ctrl as u8;
    let letter = |c: char| match mods {
        1 if mode.contains(TermMode::APP_CURSOR) => format!("\x1bO{c}"),
        1 => format!("\x1b[{c}"),
        m => format!("\x1b[1;{m}{c}"),
    };
    let tilde = |n: u8| if mods == 1 { format!("\x1b[{n}~") } else { format!("\x1b[{n};{mods}~") };
    let plain = |s: &str| if k.alt { format!("\x1b{s}") } else { s.to_string() };
    let s = match k.code {
        Code::Char(c) if k.ctrl => {
            let b = match c {
                'a'..='z' => c as u8 & 31,
                '@' | ' ' | '2' => 0,
                '[' | '3' => 27,
                '\\' | '4' => 28,
                ']' | '5' => 29,
                '^' | '6' => 30,
                '_' | '/' | '-' | '7' => 31,
                '?' | '8' => 127,
                c => return plain(&c.to_string()).into_bytes(),
            };
            plain(&(b as char).to_string())
        }
        Code::Char(c) => plain(&c.to_string()),
        Code::Esc => plain("\x1b"),
        Code::Enter => plain("\r"),
        Code::Tab => plain("\t"),
        Code::BackTab => "\x1b[Z".into(),
        Code::Backspace => plain(if k.ctrl { "\x08" } else { "\x7f" }),
        Code::Up => letter('A'),
        Code::Down => letter('B'),
        Code::Right => letter('C'),
        Code::Left => letter('D'),
        Code::Home => letter('H'),
        Code::End => letter('F'),
        Code::Insert => tilde(2),
        Code::Delete => tilde(3),
        Code::PageUp => tilde(5),
        Code::PageDown => tilde(6),
        Code::F(n @ 1..=4) if mods == 1 => format!("\x1bO{}", (b'O' + n) as char),
        Code::F(n @ 1..=4) => format!("\x1b[1;{mods}{}", (b'O' + n) as char),
        Code::F(n @ 5..=12) => tilde([15, 17, 18, 19, 20, 21, 23, 24][n as usize - 5]),
        Code::F(_) => String::new(),
    };
    s.into_bytes()
}

/// The 256 terminal colours. The first 16 come from the theme.
fn palette(th: &Theme, i: u8) -> Rgb {
    match i {
        0 => th.overlay,
        1 | 9 => th.love,
        2 | 10 => th.pine,
        3 | 11 => th.gold,
        4 | 12 => th.foam,
        5 | 13 => th.iris,
        6 | 14 => th.rose,
        7 | 15 => th.text,
        8 => th.muted,
        16..=231 => {
            let step = |n: u8| if n == 0 { 0 } else { 55 + 40 * n };
            let i = i - 16;
            Rgb(step(i / 36), step(i / 6 % 6), step(i % 6))
        }
        _ => {
            let v = 8 + 10 * (i - 232);
            Rgb(v, v, v)
        }
    }
}

fn cell_style(c: &Cell, th: &Theme, page: Style, own: &Colors) -> Style {
    let find = |c: Color| match c {
        Color::Spec(c) => Some(Rgb(c.r, c.g, c.b)),
        Color::Indexed(i) => Some(own[i as usize].map_or(palette(th, i), |c| Rgb(c.r, c.g, c.b))),
        Color::Named(NamedColor::Background | NamedColor::Foreground) => None,
        Color::Named(n) if (n as usize) < 16 => {
            Some(own[n as usize].map_or(palette(th, n as u8), |c| Rgb(c.r, c.g, c.b)))
        }
        Color::Named(_) => Some(th.text),
    };
    let mut st = page;
    st.fg = find(c.fg).or(page.fg);
    st.bg = find(c.bg).or(page.bg);
    let f = c.flags;
    if f.contains(Flags::INVERSE) {
        (st.fg, st.bg) = (find(c.bg).or(Some(th.base)), st.fg);
    }
    if f.contains(Flags::DIM) {
        st.fg = st.fg.map(|c| th.blend(c, 60));
    }
    if f.contains(Flags::HIDDEN) {
        st.fg = st.bg.or(Some(th.base));
    }
    for (flag, a) in [
        (Flags::BOLD, BOLD),
        (Flags::ITALIC, ITALIC),
        (Flags::STRIKEOUT, STRIKE),
        (Flags::UNDERCURL, UNDERCURL),
        (Flags::UNDERLINE | Flags::DOUBLE_UNDERLINE | Flags::DOTTED_UNDERLINE | Flags::DASHED_UNDERLINE, UNDERLINE),
    ] {
        if f.intersects(flag) {
            st.attrs |= a;
        }
    }
    st
}

/// The characters of a cell. `None` for the second half of a wide one.
fn cell_text(c: &Cell, out: &mut String) -> Option<()> {
    if c.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
        return None;
    }
    out.push(if c.c.is_control() { ' ' } else { c.c });
    out.extend(c.zerowidth().into_iter().flatten());
    Some(())
}

impl Editor {
    /// `:terminal` uses this window, `<leader>tt` one at the bottom.
    pub fn open_terminal(&mut self, command: Option<String>, dock: bool) {
        let name = command.clone().unwrap_or_else(|| {
            let shell = std::env::var("SHELL").unwrap_or_else(|_| "sh".into());
            shell.rsplit('/').next().unwrap_or("").to_string()
        });
        let id = self.add_buffer(|id| Buffer::new(id, Role::Terminal, &name, ""));
        if dock {
            let w = self.add_window(id);
            self.dock(w, false);
            self.focus(w);
        } else {
            self.focus_file_window();
            self.show(id);
        }
        let size = self.terminal_size(self.win_id());
        let (writer, rx) = channel();
        let l = Listener { id, tx: self.tx.clone(), writer };
        match Terminal::start(&l, rx, size, command, &self.cwd) {
            Ok(t) => {
                self.terms.insert(id, t);
                self.mode = Mode::Terminal;
                self.say("Esc Esc goes to normal mode, i back to the terminal");
            }
            Err(e) => {
                self.close_buffer(id, true);
                self.error(format!("The terminal did not start: {e}"));
            }
        }
    }

    pub fn toggle_terminal(&mut self) {
        if let Some(w) = self.panel_window(Role::Terminal) {
            if self.tabs[self.tab].windows().iter().any(|x| *x != w && self.wins[x].fixed.is_none()) {
                self.mode = Mode::Normal;
                self.close_window(w);
            }
            return;
        }
        let last = self.terms.iter().filter(|t| !t.1.done).max_by_key(|t| self.bufs.get(t.0).map(|b| b.used));
        match last.map(|t| *t.0) {
            Some(id) => {
                let w = self.add_window(id);
                self.dock(w, false);
                self.focus(w);
                self.mode = Mode::Terminal;
            }
            None => self.open_terminal(None, true),
        }
    }

    fn terminal_size(&self, w: WinId) -> Size {
        let r = self.wins[&w].rect;
        Size { cols: r.w.saturating_sub(gutter(&self.bufs[&self.wins[&w].buf])).max(2), rows: r.h.max(1) }
    }

    /// The name of a terminal that quitting would stop in the middle of its work.
    pub fn busy_terminal(&self) -> Option<String> {
        let (id, front) = self.terms.iter().find_map(|t| Some((t.0, t.1.busy()?)))?;
        let name = std::fs::read_to_string(format!("/proc/{front}/comm")).ok().map(|s| s.trim().to_string());
        name.or_else(|| Some(self.bufs.get(id)?.name()))
    }

    fn terminal_done(&mut self, id: BufId) {
        let Some(t) = self.terms.get_mut(&id) else { return };
        t.done = true;
        let keep = t.command.is_some();
        if self.buf_id() == id && self.mode == Mode::Terminal {
            self.mode = Mode::Normal;
        }
        if keep {
            return;
        }
        let shown: Vec<WinId> = self.wins.values().filter(|w| w.buf == id && w.alt.is_none()).map(|w| w.id).collect();
        for w in shown {
            let tab = self.tabs.iter().find(|t| t.windows().contains(&w));
            if tab.is_some_and(|t| t.windows().iter().any(|x| *x != w && self.wins[x].fixed.is_none())) {
                self.close_window(w);
            }
        }
        if self.bufs.contains_key(&id) {
            self.close_buffer(id, true);
        }
    }

    /// The window shows what the terminal shows now, and not the copy that normal mode works on.
    pub fn terminal_live(&self, w: WinId) -> bool {
        let w = &self.wins[&w];
        self.terms.contains_key(&w.buf) && (w.id != self.win_id() || self.mode == Mode::Terminal)
    }

    /// Fits the terminals to their windows and keeps the text for normal mode up to date.
    pub fn settle_terminals(&mut self) {
        if self.mode == Mode::Terminal && !self.terms.get(&self.buf_id()).is_some_and(|t| !t.done) {
            self.mode = Mode::Normal;
        }
        if self.terms.is_empty() {
            return;
        }
        let bufs = &self.bufs;
        self.terms.retain(|id, _| bufs.contains_key(id));
        let me = self.win_id();
        let mut wins = self.tabs[self.tab].windows();
        wins.sort_by_key(|w| *w == me);
        for w in wins {
            let size = self.terminal_size(w);
            if let Some(t) = self.terms.get_mut(&self.wins[&w].buf) {
                t.resize(size);
            }
        }
        let id = self.buf_id();
        let Some(t) = self.terms.get(&id).filter(|_| self.mode != Mode::Terminal) else {
            self.term_copy = None;
            return;
        };
        let first = self.term_copy != Some(id);
        let follows = self.mode == Mode::Normal && self.cur().line == self.buf().text.last();
        if first || (follows && t.fresh.load(Ordering::Relaxed)) {
            self.copy_terminal(id);
            self.term_copy = Some(id);
        }
    }

    /// Copies the screen and the history into the buffer.
    fn copy_terminal(&mut self, id: BufId) {
        let (th, page) = (self.theme, self.page());
        let Some(t) = self.terms.get(&id) else { return };
        t.fresh.store(false, Ordering::Relaxed);
        let term = t.term.lock();
        let grid = term.grid();
        let cursor = grid.cursor.point;
        let (first, last) = (term.topmost_line().0, term.bottommost_line().0);
        let mut lines = Vec::new();
        let mut spans: Vec<Vec<Span>> = Vec::new();
        let mut used = (cursor.line.0 - first) as usize + 1;
        for l in first..=last {
            let mut s = String::new();
            let mut row: Vec<Span> = Vec::new();
            let mut end = 0;
            for c in 0..term.columns() {
                let cell = &grid[Line(l)][Column(c)];
                let from = s.len();
                if cell_text(cell, &mut s).is_none() {
                    continue;
                }
                let st = cell_style(cell, &th, page, term.colors());
                if !s[from..].trim().is_empty() || st != page {
                    end = s.len();
                }
                match row.last_mut() {
                    Some((r, x)) if *x == st => r.end = s.len(),
                    _ => row.push((from..s.len(), st)),
                }
            }
            s.truncate(end);
            row.retain(|r| r.1 != page && r.0.start < end);
            if end > 0 {
                used = used.max(lines.len() + 1);
            }
            lines.push(s);
            spans.push(row);
        }
        lines.truncate(used);
        spans.truncate(used);
        let line = (cursor.line.0 - first) as usize;
        let top = grid.history_size() - grid.display_offset();
        drop(term);
        let col = from_vis(&lines[line], cursor.column.0, 1);
        let Some(b) = self.bufs.get_mut(&id) else { return };
        b.text = Text { lines };
        b.spans = spans;
        b.version += 1;
        let w = self.win_mut();
        (w.top, w.left, w.wrap) = (top, 0, false);
        self.set_cur(pos(line, col));
        self.fix_cursors();
    }

    pub fn draw_terminal(&self, g: &mut Grid, id: WinId) -> Option<(usize, usize)> {
        let w = &self.wins[&id];
        let page = self.page();
        let air = gutter(&self.bufs[&w.buf]);
        let r = Rect::new(w.rect.x + air, w.rect.y, w.rect.w.saturating_sub(air), w.rect.h);
        let term = self.terms.get(&w.buf)?.term.lock();
        let c = term.renderable_content();
        let up = c.display_offset as i32;
        let mut s = String::new();
        for i in c.display_iter {
            let (x, y) = (i.point.column.0, (i.point.line.0 + up) as usize);
            s.clear();
            if x < r.w && y < r.h && cell_text(i.cell, &mut s).is_some() {
                g.put(r.x + x, r.y + y, &s, cell_style(i.cell, &self.theme, page, c.colors), r.right());
            }
        }
        let (x, y) = (c.cursor.point.column.0, c.cursor.point.line.0 + up);
        let seen = c.cursor.shape != CursorShape::Hidden && x < r.w && (y as usize) < r.h;
        (seen && id == self.win_id()).then(|| (r.x + x, r.y + y as usize))
    }

    /// Keys and pasted text in terminal mode go to the program.
    pub fn terminal_input(&mut self, i: Input) {
        let id = self.buf_id();
        let Some(t) = self.terms.get_mut(&id).filter(|t| !t.done) else {
            self.mode = Mode::Normal;
            return;
        };
        self.message = None;
        t.term.lock().scroll_display(Scroll::Bottom);
        let k = match i {
            Input::Key(k) => k,
            Input::Text(s) => return t.paste(&s),
            Input::Erase(_) => return,
        };
        // Without the newer key codes `C-\` comes as `C-4`.
        let slash = k.is_ctrl('\\') || k.is_ctrl('4');
        if std::mem::take(&mut t.slash) {
            if k.is_ctrl('n') {
                self.mode = Mode::Normal;
                return;
            }
            t.write([28]);
        } else if slash {
            t.slash = true;
            return;
        }
        let mode = *t.term.lock().mode();
        if t.esc.take().is_some() {
            if k == Key::ESC {
                self.mode = Mode::Normal;
                return;
            }
            t.write(key_bytes(Key::ESC, mode));
        } else if k == Key::ESC {
            t.esc = Some(Instant::now());
            return;
        }
        t.write(key_bytes(k, mode));
    }

    /// When an Escape has to go to its program.
    pub fn escape_due(&self) -> Option<Instant> {
        self.terms.values().filter_map(|t| t.esc).min().map(|e| e + Duration::from_millis(300))
    }

    pub fn send_escapes(&mut self) {
        for t in self.terms.values_mut().filter(|t| t.esc.is_some_and(|e| e.elapsed().as_millis() >= 300)) {
            t.esc = None;
            let mode = *t.term.lock().mode();
            t.write(key_bytes(Key::ESC, mode));
        }
    }

    /// The keys of normal mode that a terminal has for itself.
    pub fn terminal_key(&mut self, k: Key) -> bool {
        let id = self.buf_id();
        let Some(t) = self.terms.get(&id) else { return false };
        match k.char() {
            Some('q') if t.done => {
                self.close_buffer(id, true);
            }
            Some('i' | 'a' | 'I' | 'A') if t.done => self.say("The program has ended. q closes this"),
            Some('i' | 'a' | 'I' | 'A') => self.mode = Mode::Terminal,
            Some('p' | 'P') => {
                if let Some(r) = self.regs.get(None) {
                    t.paste(&r.text);
                }
            }
            _ => return false,
        }
        true
    }

    /// Clicks and the wheel in a terminal. False when the editor should take them.
    pub fn terminal_mouse(&mut self, w: WinId, e: &MouseEvent) -> bool {
        if !self.terminal_live(w) {
            return false;
        }
        let (x, y) = (e.x, e.y);
        let (r, me) = (self.wins[&w].rect, w == self.win_id());
        let Some(t) = self.terms.get(&self.wins[&w].buf).filter(|t| !t.done) else { return false };
        let mode = *t.term.lock().mode();
        let wheel = matches!(e.kind, Kind::ScrollUp | Kind::ScrollDown);
        if mode.intersects(TermMode::MOUSE_MODE) && (me || wheel) {
            let button = |b| match b {
                Button::Left => 0,
                Button::Middle => 1,
                Button::Right => 2,
            };
            let code = match e.kind {
                Kind::Down(b) | Kind::Up(b) => button(b),
                Kind::Drag(b) if mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION) => 32 + button(b),
                Kind::Moved if mode.contains(TermMode::MOUSE_MOTION) => 35,
                Kind::ScrollUp => 64,
                Kind::ScrollDown => 65,
                _ => return true,
            };
            let up = matches!(e.kind, Kind::Up(_));
            let (x, y) = ((x - r.x).max(1), y - r.y + 1);
            if mode.contains(TermMode::SGR_MOUSE) {
                t.write(format!("\x1b[<{code};{x};{y}{}", if up { 'm' } else { 'M' }));
            } else if x < 224 && y < 224 {
                t.write([27, b'[', b'M', 32 + if up { 3 } else { code }, 32 + x as u8, 32 + y as u8]);
            }
            return true;
        }
        match e.kind {
            Kind::ScrollUp | Kind::ScrollDown => {
                let up = e.kind == Kind::ScrollUp;
                if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
                    let k = Key::new(if up { Code::Up } else { Code::Down });
                    t.write(key_bytes(k, mode).repeat(3));
                } else {
                    t.term.lock().scroll_display(Scroll::Delta(if up { 3 } else { -3 }));
                }
            }
            Kind::Down(Button::Left) => {
                if !matches!(self.mode, Mode::Normal | Mode::Terminal) {
                    self.key(Key::ESC);
                }
                self.focus(w);
                self.mode = Mode::Terminal;
                self.term_press = Some((x, y));
            }
            Kind::Drag(Button::Left) if me => {
                // Selecting happens in normal mode.
                let Some((x, y)) = self.term_press.take() else { return true };
                self.mode = Mode::Normal;
                self.settle_terminals();
                let p: Pos = self.at_cell(w, x, y);
                self.set_cur(p);
                self.drag = true;
                return false;
            }
            _ => {}
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_runs_and_its_text_stays() {
        let (to, rx) = channel();
        let tx = Tx { to, window: Default::default() };
        let settings = crate::settings::Settings::default();
        let mut ed = Editor::new((60, 20), settings, std::env::temp_dir(), tx);
        ed.open_terminal(Some("read x; printf 'a \\033[31mred\\033[0m %s' $x; exit 3".into()), false);
        "hi\r".chars().for_each(|c| ed.key(if c == '\r' { Key::ENTER } else { Key::ch(c) }));
        assert!(ed.busy_terminal().is_some());
        while ed.busy_terminal().is_some() {
            if let Msg::Job(f) = rx.recv_timeout(Duration::from_secs(20)).expect("the program ends") {
                f(&mut ed);
            }
        }
        ed.settle();
        let text = &ed.buf().text.lines;
        assert_eq!(text[text.len() - 2..], ["a red hi", "[exit code 3]"]);
        assert_eq!(ed.buf().spans[text.len() - 2], [(2..5, ed.page().under(Style::fg(ed.theme.love)))]);
        ed.key(Key::ch('q'));
        assert_eq!(ed.buf().role, Role::File);
    }

    #[test]
    fn keys_become_what_a_terminal_sends() {
        let f = |s: &str, m| String::from_utf8(key_bytes(crate::key::parse_keys(s)[0], m)).unwrap();
        assert_eq!(f("<C-c>", TermMode::NONE), "\x03");
        assert_eq!(f("<M-b>", TermMode::NONE), "\x1bb");
        assert_eq!(f("<Up>", TermMode::NONE), "\x1b[A");
        assert_eq!(f("<Up>", TermMode::APP_CURSOR), "\x1bOA");
        assert_eq!(f("<C-Right>", TermMode::NONE), "\x1b[1;5C");
    }
}
