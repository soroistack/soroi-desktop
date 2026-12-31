use std::collections::{HashMap, HashSet};
use std::ops::{Range, RangeInclusive};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use alacritty_terminal::event::Event as TermEvent;
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Direction, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::search::{RegexIter, RegexSearch};
use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle, Handler, Rgb};
use cosmic_text::fontdb::Database;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Event, Frame, Id, Key, Modifiers, PointerButton, Pos2,
    Rect, Sense, ViewportCommand, pos2, vec2,
};
use eframe::egui_wgpu;

use soroi_desktop_report::BugDialog;

use crate::actions::{Action, SplitDir};
use crate::atlas::Atlas;
use crate::colors::{Palette, mix};
use crate::config::{self, Config, CursorShape as CfgCursor};
use crate::font::{self, Fonts};
use crate::keys::Encoder;
use crate::layout::{Divider, Tab};
use crate::pane::{self, INPUT_MARK, PROMPT_MARK, Pane, Size, Spawn, is_hidden_mark, term_config};
use crate::render::Callback;
use crate::theme::{self, Choice, Theme, W};
use crate::view::{self, Builder, Look};

/// Points between panes. The gap shows a darker tone; there are no lines.
const GAP: f32 = 2.0;
const TAB_BAR: f32 = 30.0;

#[derive(Default, Clone)]
pub struct Options {
    pub command: Option<Vec<String>>,
    pub cwd: Option<PathBuf>,
    pub screenshot: Option<PathBuf>,
    /// Seconds to wait before the screenshot.
    pub shot_delay: f32,
    pub theme: Option<Choice>,
    pub hold: bool,
}

enum Overlay {
    None,
    Palette {
        query: String,
        sel: usize,
    },
    Search {
        query: String,
        regex: Option<Box<RegexSearch>>,
        matches: Vec<RangeInclusive<Point>>,
        current: Option<usize>,
        pane: u64,
    },
    Settings {
        families: Vec<String>,
    },
}

enum Drag {
    Select {
        pane: u64,
        moved: bool,
    },
    Divider(Divider),
    /// A mouse button held while the program gets mouse reports.
    Report {
        pane: u64,
        button: u8,
    },
}

struct Shot {
    path: PathBuf,
    at: Instant,
    image: Arc<Mutex<Option<Arc<egui::ColorImage>>>>,
    requested: bool,
}

pub struct App {
    opts: Options,
    cfg: Config,
    cfg_changed: Arc<AtomicBool>,
    theme: Theme,
    pal: Palette,
    db: Option<JoinHandle<Database>>,
    /// The first shell, started before the window opened.
    early: Option<alacritty_terminal::tty::Pty>,
    fonts: Option<Fonts>,
    atlas: Atlas,
    font_pt: f32,
    ppp: f32,
    panes: HashMap<u64, Pane>,
    tabs: Vec<Tab>,
    active: usize,
    next_id: u64,
    tx: Sender<(u64, TermEvent)>,
    rx: Receiver<(u64, TermEvent)>,
    enc: Encoder,
    input: Vec<Event>,
    overlay: Overlay,
    bug: BugDialog,
    paste_requested: bool,
    drag: Option<Drag>,
    /// The index of the tab being dragged in the tab bar.
    tab_drag: Option<usize>,
    clicks: (Instant, (u64, usize, usize), u8),
    wheel: f32,
    last_input: Instant,
    window_focused: bool,
    hover: Option<(u64, usize, usize)>,
    link: Option<(u64, usize, Range<usize>, String)>,
    /// Where each visible pane's grid starts, in window pixels, and its rect in points.
    placed: Vec<(u64, [f32; 2], Rect)>,
    dividers: Vec<Divider>,
    title: String,
    /// Characters in titles that were checked against the UI fonts.
    ui_chars: HashSet<char>,
    shot: Option<Shot>,
    traced: bool,
}

/// Kitty's font sizes are points at 96 dpi.
fn px(pt: f32, ppp: f32) -> f32 {
    (pt * 96.0 / 72.0 * ppp).round()
}

fn resolve_theme(c: Choice) -> Theme {
    match c {
        Choice::Fixed(p) => p.theme(),
        Choice::System => theme::detect_system()
            .map(|p| p.theme())
            .unwrap_or(Theme::MAIN),
    }
}

fn watch_config(flag: Arc<AtomicBool>, ctx: egui::Context) {
    let _ = std::thread::Builder::new()
        .name("tether-config".into())
        .spawn(move || {
            let mut last = config::modified();
            loop {
                std::thread::sleep(Duration::from_millis(500));
                let now = config::modified();
                if now != last {
                    last = now;
                    flag.store(true, Ordering::Relaxed);
                    ctx.request_repaint();
                }
            }
        });
}

fn spawn_args(
    cfg: &Config,
    cwd: Option<PathBuf>,
    command: Option<Vec<String>>,
    cell: (u32, u32),
) -> Spawn {
    Spawn {
        shell: cfg.shell.clone(),
        command,
        cwd,
        size: Size { cols: 80, rows: 24 },
        cell,
        scrollback: cfg.scrollback,
        integration: cfg.shell_integration,
    }
}

/// Starts the first shell while the window and the GPU start, so its prompt is ready sooner.
/// The pane takes it on the first frame and sets the real size.
pub fn start_early(opts: &Options, cfg: &Config) -> Option<alacritty_terminal::tty::Pty> {
    let s = spawn_args(cfg, opts.cwd.clone(), opts.command.clone(), (1, 1));
    pane::start(1, &s).ok()
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext,
        opts: Options,
        cfg: Config,
        db: JoinHandle<Database>,
        early: Option<alacritty_terminal::tty::Pty>,
    ) -> App {
        if std::env::var_os("TETHER_TRACE").is_some()
            && let Some(t) = crate::STARTED.get()
        {
            eprintln!("tether: window and GPU ready after {:?}", t.elapsed());
        }
        theme::install(&cc.egui_ctx);
        if let Some(rs) = &cc.wgpu_render_state {
            crate::render::Gpu::install(rs);
        }
        let choice = opts.theme.unwrap_or(cfg.theme);
        let th = resolve_theme(choice);
        cc.egui_ctx.set_visuals(th.visuals());
        let pal = Palette::new(&th, &cfg);
        let (tx, rx) = channel();
        let cfg_changed = Arc::new(AtomicBool::new(false));
        if opts.screenshot.is_none() {
            watch_config(cfg_changed.clone(), cc.egui_ctx.clone());
        }
        let shot = opts.screenshot.clone().map(|path| Shot {
            path,
            at: Instant::now(),
            image: Default::default(),
            requested: false,
        });
        App {
            font_pt: cfg.font_size,
            opts,
            cfg,
            cfg_changed,
            theme: th,
            pal,
            db: Some(db),
            early,
            fonts: None,
            atlas: Atlas::default(),
            ppp: cc.egui_ctx.pixels_per_point(),
            panes: HashMap::new(),
            tabs: Vec::new(),
            active: 0,
            next_id: 1,
            tx,
            rx,
            enc: Encoder::default(),
            input: Vec::new(),
            overlay: Overlay::None,
            bug: BugDialog::default(),
            paste_requested: false,
            drag: None,
            clicks: (Instant::now() - Duration::from_secs(10), (0, 0, 0), 0),
            wheel: 0.0,
            last_input: Instant::now(),
            window_focused: true,
            hover: None,
            link: None,
            placed: Vec::new(),
            dividers: Vec::new(),
            title: "Tether".into(),
            ui_chars: HashSet::new(),
            tab_drag: None,
            shot,
            traced: std::env::var_os("TETHER_TRACE").is_none(),
        }
    }

    fn fonts(&mut self) -> &mut Fonts {
        if self.fonts.is_none() {
            let db = self
                .db
                .take()
                .map(|h| h.join().unwrap_or_default())
                .unwrap_or_default();
            self.fonts = Some(Fonts::new(
                db,
                &self.cfg.font_family,
                px(self.font_pt, self.ppp),
                self.cfg.ligatures,
            ));
        }
        self.fonts.as_mut().expect("fonts are loaded above")
    }

    fn cell(&mut self) -> (u32, u32) {
        let c = self.fonts().cell;
        (c.w, c.h)
    }

    fn reconfigure_fonts(&mut self) {
        let (fam, size, lig) = (
            self.cfg.font_family.clone(),
            px(self.font_pt, self.ppp),
            self.cfg.ligatures,
        );
        if self.fonts().configure(&fam, size, lig) {
            self.atlas.clear();
        }
    }

    fn reload_config(&mut self, ctx: &egui::Context) {
        let old = std::mem::take(&mut self.cfg);
        self.cfg = Config::load();
        soroi_desktop_report::set_enabled(self.cfg.crash_reports);
        if self.cfg.font_size != old.font_size {
            self.font_pt = self.cfg.font_size;
        }
        let choice = self.opts.theme.unwrap_or(self.cfg.theme);
        self.theme = resolve_theme(choice);
        ctx.set_visuals(self.theme.visuals());
        self.pal = Palette::new(&self.theme, &self.cfg);
        self.reconfigure_fonts();
        let tc = self.term_config();
        for p in self.panes.values() {
            p.term.lock().set_options(tc.clone());
        }
    }

    fn term_config(&self) -> alacritty_terminal::term::Config {
        let mut tc = term_config(self.cfg.scrollback);
        let shape = match self.cfg.cursor {
            CfgCursor::Block => CursorShape::Block,
            CfgCursor::Beam => CursorShape::Beam,
            CfgCursor::Underline => CursorShape::Underline,
        };
        tc.default_cursor_style = CursorStyle {
            shape,
            blinking: self.cfg.blink > 0.0,
        };
        tc
    }

    fn focused(&self) -> Option<u64> {
        self.tabs.get(self.active).map(|t| t.focus)
    }

    fn focused_pane(&self) -> Option<&Pane> {
        self.focused().and_then(|id| self.panes.get(&id))
    }

    fn spawn(
        &mut self,
        ctx: &egui::Context,
        cwd: Option<PathBuf>,
        command: Option<Vec<String>>,
    ) -> Option<u64> {
        let cell = self.cell();
        let id = self.next_id;
        self.next_id += 1;
        let s = spawn_args(&self.cfg, cwd, command, cell);
        let started = match self.early.take() {
            Some(pty) => Pane::attach(id, s, pty, self.tx.clone(), ctx.clone()),
            None => Pane::spawn(id, s, self.tx.clone(), ctx.clone()),
        };
        match started {
            Ok(p) => {
                p.term.lock().set_options(self.term_config());
                self.panes.insert(id, p);
                Some(id)
            }
            Err(e) => {
                eprintln!("tether: could not start the shell: {e}");
                None
            }
        }
    }

    fn new_tab(&mut self, ctx: &egui::Context, cwd: Option<PathBuf>, command: Option<Vec<String>>) {
        if let Some(id) = self.spawn(ctx, cwd, command) {
            let at = if self.tabs.is_empty() {
                0
            } else {
                self.active + 1
            };
            self.tabs.insert(at, Tab::new(id));
            self.active = at;
        }
    }

    fn close_pane(&mut self, id: u64) {
        self.panes.remove(&id);
        if let Some(ti) = self.tabs.iter().position(|t| t.panes().contains(&id)) {
            let tab = &mut self.tabs[ti];
            if !tab.root.remove(id) {
                self.tabs.remove(ti);
                if self.active >= self.tabs.len() && self.active > 0 {
                    self.active = self.tabs.len() - 1;
                } else if ti < self.active {
                    self.active -= 1;
                }
            } else {
                tab.zoom = false;
                if tab.focus == id {
                    tab.focus = tab.panes()[0];
                }
            }
        }
    }

    fn copy_selection(&self, ctx: &egui::Context) {
        let Some(p) = self.focused_pane() else { return };
        let text = p.term.lock().selection_to_string();
        if let Some(t) = text {
            let t: String = t.chars().filter(|c| !is_hidden_mark(*c)).collect();
            if !t.is_empty() {
                ctx.copy_text(t);
            }
        }
    }

    fn paste(&mut self, text: &str) {
        let Some(p) = self.focused_pane() else { return };
        let bracketed = p.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        let bytes = if bracketed {
            // A paste must not end the bracket early.
            let clean = text.replace("\x1b[201~", "");
            format!("\x1b[200~{clean}\x1b[201~")
        } else {
            text.replace("\r\n", "\r").replace('\n', "\r")
        };
        p.write(bytes.into_bytes());
        p.term.lock().scroll_display(Scroll::Bottom);
    }

    fn run(&mut self, a: Action, ctx: &egui::Context) {
        let cwd = self.focused_pane().and_then(|p| p.cwd());
        match a {
            Action::Copy => self.copy_selection(ctx),
            Action::Paste => {
                self.paste_requested = true;
                ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
            }
            Action::NewTab => self.new_tab(ctx, cwd, None),
            Action::CloseTab => {
                if let Some(t) = self.tabs.get(self.active) {
                    for id in t.panes() {
                        self.close_pane(id);
                    }
                }
            }
            Action::NextTab | Action::PrevTab => {
                let n = self.tabs.len().max(1) as i32;
                let step = if a == Action::NextTab { 1 } else { -1 };
                self.active = ((self.active as i32 + step).rem_euclid(n)) as usize;
            }
            Action::MoveTabForward | Action::MoveTabBackward => {
                let to = if a == Action::MoveTabForward {
                    self.active + 1
                } else {
                    self.active.wrapping_sub(1)
                };
                if to < self.tabs.len() {
                    self.tabs.swap(self.active, to);
                    self.active = to;
                }
            }
            Action::GotoTab(i) => {
                if i < self.tabs.len() {
                    self.active = i;
                }
            }
            Action::Split(dir) => {
                let Some(focus) = self.focused() else { return };
                let dir = dir.unwrap_or_else(|| {
                    let r = self
                        .placed
                        .iter()
                        .find(|(id, _, _)| *id == focus)
                        .map(|(_, _, r)| *r);
                    match r {
                        Some(r) if r.height() > r.width() * 0.6 => SplitDir::Down,
                        _ => SplitDir::Right,
                    }
                });
                if let Some(id) = self.spawn(ctx, cwd, None) {
                    let tab = &mut self.tabs[self.active];
                    tab.root.split(focus, id, dir);
                    tab.focus = id;
                    tab.zoom = false;
                }
            }
            Action::ClosePane => {
                if let Some(id) = self.focused() {
                    self.close_pane(id);
                }
            }
            Action::NextPane => self
                .tabs
                .get_mut(self.active)
                .into_iter()
                .for_each(|t| t.cycle(1)),
            Action::PrevPane => self
                .tabs
                .get_mut(self.active)
                .into_iter()
                .for_each(|t| t.cycle(-1)),
            Action::GotoPane(i) => {
                if let Some(t) = self.tabs.get_mut(self.active)
                    && let Some(id) = t.panes().get(i)
                {
                    t.focus = *id;
                }
            }
            Action::ZoomPane => {
                if let Some(t) = self.tabs.get_mut(self.active) {
                    t.zoom = !t.zoom && t.panes().len() > 1;
                }
            }
            Action::FontBigger | Action::FontSmaller | Action::FontReset => {
                self.font_pt = match a {
                    Action::FontBigger => (self.font_pt + 1.0).min(72.0),
                    Action::FontSmaller => (self.font_pt - 1.0).max(5.0),
                    _ => self.cfg.font_size,
                };
                self.reconfigure_fonts();
            }
            Action::ScrollLineUp => self.scroll(Scroll::Delta(1)),
            Action::ScrollLineDown => self.scroll(Scroll::Delta(-1)),
            Action::ScrollPageUp => self.scroll(Scroll::PageUp),
            Action::ScrollPageDown => self.scroll(Scroll::PageDown),
            Action::ScrollHome => self.scroll(Scroll::Top),
            Action::ScrollEnd => self.scroll(Scroll::Bottom),
            Action::PrevPrompt => self.jump_prompt(-1),
            Action::NextPrompt => self.jump_prompt(1),
            Action::LastOutput => {
                if let Some(text) = self.last_output() {
                    self.pager(ctx, &text, false);
                }
            }
            Action::Scrollback => {
                if let Some(p) = self.focused_pane() {
                    let text = {
                        let t = p.term.lock();
                        let end =
                            Point::new(t.bottommost_line(), Column(t.columns().saturating_sub(1)));
                        t.bounds_to_string(Point::new(t.topmost_line(), Column(0)), end)
                    };
                    self.pager(ctx, &text, true);
                }
            }
            Action::Search => {
                if let Some(pane) = self.focused() {
                    self.overlay = Overlay::Search {
                        query: String::new(),
                        regex: None,
                        matches: Vec::new(),
                        current: None,
                        pane,
                    };
                }
            }
            Action::Palette => {
                self.overlay = Overlay::Palette {
                    query: String::new(),
                    sel: 0,
                }
            }
            Action::Settings => {
                let families = font::monospace_families(self.fonts().db());
                self.overlay = Overlay::Settings { families };
            }
            Action::Feedback => self.bug.open(),
            Action::EditConfig => {
                config::first_run();
                if let Some(path) = config::path() {
                    let editor = std::env::var("VISUAL")
                        .or_else(|_| std::env::var("EDITOR"))
                        .unwrap_or_else(|_| "vi".into());
                    let mut cmd: Vec<String> =
                        editor.split_whitespace().map(String::from).collect();
                    cmd.push(path.to_string_lossy().into_owned());
                    self.new_tab(ctx, cwd, Some(cmd));
                }
            }
            Action::ReloadConfig => self.reload_config(ctx),
            Action::Fullscreen => {
                let fs = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!fs));
            }
            Action::NewWindow => {
                if let Ok(exe) = std::env::current_exe() {
                    let mut c = std::process::Command::new(exe);
                    if let Some(d) = cwd {
                        c.current_dir(d);
                    }
                    let _ = c.spawn();
                }
            }
            Action::ClearScrollback => {
                if let Some(p) = self.focused_pane() {
                    p.term.lock().grid_mut().clear_history();
                }
            }
            Action::Reset => {
                if let Some(p) = self.focused_pane() {
                    p.term.lock().reset_state();
                    // Ctrl+L makes the shell draw its prompt again.
                    p.write(vec![0x0c]);
                }
            }
            Action::SendText(s) => {
                if let Some(p) = self.focused_pane() {
                    p.write(s.into_bytes());
                }
            }
            Action::Nothing => {}
        }
    }

    fn scroll(&self, s: Scroll) {
        if let Some(p) = self.focused_pane() {
            p.term.lock().scroll_display(s);
        }
    }

    /// Lines that carry a prompt mark, from the oldest.
    fn marked_lines(t: &crate::pane::Term, mark: char) -> Vec<i32> {
        let mut v = Vec::new();
        for l in t.topmost_line().0..=t.bottommost_line().0 {
            if t.grid()[Line(l)][Column(0)]
                .zerowidth()
                .is_some_and(|z| z.contains(&mark))
            {
                v.push(l);
            }
        }
        v
    }

    fn jump_prompt(&self, dir: i32) {
        let Some(p) = self.focused_pane() else { return };
        let mut t = p.term.lock();
        let top = -(t.grid().display_offset() as i32);
        let lines = Self::marked_lines(&t, PROMPT_MARK);
        let target = if dir < 0 {
            lines.iter().rev().find(|l| **l < top).copied()
        } else {
            lines.iter().find(|l| **l > top).copied()
        };
        match target {
            Some(l) => {
                let off = (-l).max(0) as usize;
                let cur = t.grid().display_offset();
                t.scroll_display(Scroll::Delta(off as i32 - cur as i32));
            }
            None if dir > 0 => t.scroll_display(Scroll::Bottom),
            None => {}
        }
    }

    /// The output of the last finished command: between its command line and the next prompt.
    fn last_output(&self) -> Option<String> {
        let p = self.focused_pane()?;
        let t = p.term.lock();
        let inputs = Self::marked_lines(&t, INPUT_MARK);
        let prompts = Self::marked_lines(&t, PROMPT_MARK);
        let last_prompt = *prompts.last()?;
        let input = *inputs.iter().rev().find(|l| **l < last_prompt)?;
        if last_prompt - 1 < input + 1 {
            return Some(String::new());
        }
        let end = Point::new(Line(last_prompt - 1), Column(t.columns().saturating_sub(1)));
        Some(
            t.bounds_to_string(Point::new(Line(input + 1), Column(0)), end)
                .chars()
                .filter(|c| !is_hidden_mark(*c))
                .collect(),
        )
    }

    fn pager(&mut self, ctx: &egui::Context, text: &str, to_end: bool) {
        let dir = dirs::runtime_dir()
            .or_else(dirs::cache_dir)
            .unwrap_or_else(std::env::temp_dir)
            .join("tether");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join(format!("output-{}.txt", std::process::id()));
        let clean: String = text.chars().filter(|c| !is_hidden_mark(*c)).collect();
        if std::fs::write(&path, clean).is_err() {
            return;
        }
        let mut cmd = vec!["less".to_string(), "-R".to_string()];
        if to_end {
            cmd.push("+G".into());
        }
        cmd.push(path.to_string_lossy().into_owned());
        let cwd = self.focused_pane().and_then(|p| p.cwd());
        self.new_tab(ctx, cwd, Some(cmd));
    }

    fn handle_term_events(&mut self, ctx: &egui::Context) {
        while let Ok((id, e)) = self.rx.try_recv() {
            let Some(p) = self.panes.get_mut(&id) else {
                continue;
            };
            match e {
                TermEvent::PtyWrite(s) => p.write(s.into_bytes()),
                TermEvent::Title(t) => p.title = t,
                TermEvent::ResetTitle => p.title.clear(),
                TermEvent::ClipboardStore(_, text) => ctx.copy_text(text),
                TermEvent::ColorRequest(i, f) => {
                    let over = p.term.lock().colors()[i];
                    let c = over
                        .map(|c| [c.r, c.g, c.b])
                        .unwrap_or(self.pal.c[i.min(self.pal.c.len() - 1)]);
                    p.write(
                        f(Rgb {
                            r: c[0],
                            g: c[1],
                            b: c[2],
                        })
                        .into_bytes(),
                    );
                }
                TermEvent::TextAreaSizeRequest(f) => {
                    p.write(f(crate::pane::window_size(p.size, p.cell)).into_bytes())
                }
                TermEvent::Bell => {
                    if !self.window_focused {
                        ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(
                            egui::UserAttentionType::Informational,
                        ));
                    }
                }
                TermEvent::Exit | TermEvent::ChildExit(_) => {}
                _ => {}
            }
        }
        let dead: Vec<u64> = self
            .panes
            .iter()
            .filter(|(_, p)| p.exited())
            .map(|(id, _)| *id)
            .collect();
        if !self.opts.hold {
            for id in dead {
                self.close_pane(id);
            }
        }
    }

    /// Keys and text go to the terminal unless an overlay has them.
    fn handle_keys(&mut self, ctx: &egui::Context) {
        let events = std::mem::take(&mut self.input);
        let mut i = 0;
        while i < events.len() {
            let ev = events[i].clone();
            i += 1;
            let (key, physical, pressed, repeat, mods) = match ev {
                Event::Key {
                    key,
                    physical_key,
                    pressed,
                    repeat,
                    modifiers,
                } => (key, physical_key, pressed, repeat, modifiers),
                // egui turns Ctrl+C, Ctrl+X and Ctrl+V into clipboard events. In a terminal they are keys.
                Event::Copy => (Key::C, Some(Key::C), true, false, Modifiers::CTRL),
                Event::Cut => (Key::X, Some(Key::X), true, false, Modifiers::CTRL),
                Event::Paste(text) => {
                    if std::mem::take(&mut self.paste_requested) {
                        self.paste(&text);
                        continue;
                    }
                    (Key::V, Some(Key::V), true, false, Modifiers::CTRL)
                }
                Event::Text(t) | Event::Ime(egui::ImeEvent::Commit(t)) => {
                    if let Some(p) = self.focused_pane() {
                        p.write(self.enc.text(&t));
                        p.term.lock().scroll_display(Scroll::Bottom);
                    }
                    self.last_input = Instant::now();
                    continue;
                }
                _ => continue,
            };
            // The text the system composed for this press comes right after it.
            let text = match events.get(i) {
                Some(Event::Text(t)) if pressed => {
                    i += 1;
                    Some(t.clone())
                }
                _ => None,
            };
            if pressed {
                let action = self
                    .cfg
                    .keys
                    .iter()
                    .find(|(c, _)| {
                        c.matches(key, mods) || physical.is_some_and(|ph| c.matches(ph, mods))
                    })
                    .map(|(_, a)| a.clone());
                if let Some(a) = action {
                    self.run(a, ctx);
                    continue;
                }
            }
            let Some(id) = self.focused() else { continue };
            let Some(mode) = self.panes.get(&id).map(|p| *p.term.lock().mode()) else {
                continue;
            };
            if let Some(bytes) = self
                .enc
                .key(key, pressed, repeat, mods, text.as_deref(), mode)
                && let Some(p) = self.panes.get(&id)
            {
                p.write(bytes);
                if pressed {
                    let mut t = p.term.lock();
                    t.scroll_display(Scroll::Bottom);
                    t.selection = None;
                }
                self.last_input = Instant::now();
            }
        }
    }

    fn pane_at(&self, pos: Pos2) -> Option<(u64, [f32; 2])> {
        self.placed
            .iter()
            .find(|(_, _, r)| r.contains(pos))
            .map(|(id, o, _)| (*id, *o))
    }

    /// Grid point and side under a window position, for a pane whose grid starts at `origin` pixels.
    fn grid_point(
        &self,
        id: u64,
        origin: [f32; 2],
        pos: Pos2,
    ) -> Option<(Point, Side, usize, usize)> {
        let p = self.panes.get(&id)?;
        let cell = self.fonts.as_ref()?.cell;
        let x = (pos.x * self.ppp - origin[0]) / cell.w as f32;
        let y = (pos.y * self.ppp - origin[1]) / cell.h as f32;
        let col = (x.max(0.0) as usize).min(p.size.cols.saturating_sub(1));
        let row = (y.max(0.0) as usize).min(p.size.rows.saturating_sub(1));
        let side = if x - x.floor() < 0.5 {
            Side::Left
        } else {
            Side::Right
        };
        let off = p.term.lock().grid().display_offset() as i32;
        Some((
            Point::new(Line(row as i32 - off), Column(col)),
            side,
            row,
            col,
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn mouse_report(
        &self,
        id: u64,
        button: u8,
        pressed: bool,
        motion: bool,
        row: usize,
        col: usize,
        m: Modifiers,
    ) {
        let Some(p) = self.panes.get(&id) else { return };
        let mode = *p.term.lock().mode();
        let mut b = button as u32
            + 4 * m.shift as u32
            + 8 * m.alt as u32
            + 16 * m.ctrl as u32
            + if motion { 32 } else { 0 };
        let bytes = if mode.contains(TermMode::SGR_MOUSE) {
            format!(
                "\x1b[<{b};{};{}{}",
                col + 1,
                row + 1,
                if pressed { 'M' } else { 'm' }
            )
            .into_bytes()
        } else {
            if !pressed {
                b = 3 + (b & !3);
            }
            let enc = |v: usize| (32 + 1 + v).min(255) as u8;
            vec![
                0x1b,
                b'[',
                b'M',
                (32 + b).min(255) as u8,
                enc(col),
                enc(row),
            ]
        };
        p.write(bytes);
    }

    fn handle_mouse(&mut self, ctx: &egui::Context) {
        if !matches!(self.overlay, Overlay::None) || self.bug.is_open() {
            return;
        }
        let (events, pointer, over_egui) = ctx.input(|i| {
            (
                i.events.clone(),
                i.pointer.hover_pos(),
                i.pointer.primary_down(),
            )
        });
        let _ = over_egui;
        for ev in events {
            match ev {
                Event::PointerButton {
                    pos,
                    button,
                    pressed,
                    modifiers,
                } => self.button(ctx, pos, button, pressed, modifiers),
                Event::PointerMoved(pos) => self.moved(pos),
                Event::MouseWheel {
                    unit,
                    delta,
                    modifiers,
                    ..
                } => {
                    if let Some(pos) = pointer {
                        self.wheel(pos, unit, delta, modifiers);
                    }
                }
                _ => {}
            }
        }
        if let Some(pos) = pointer {
            self.update_hover(pos);
        } else {
            self.hover = None;
            self.link = None;
        }
        let pointer_link = self.link.is_some() && self.drag.is_none();
        if pointer_link {
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
        } else if self
            .dividers
            .iter()
            .any(|d| pointer.is_some_and(|p| d.rect.expand(2.0).contains(p)))
        {
            ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        } else if pointer.is_some_and(|p| self.pane_at(p).is_some()) {
            ctx.set_cursor_icon(egui::CursorIcon::Text);
        }
    }

    fn button(
        &mut self,
        ctx: &egui::Context,
        pos: Pos2,
        button: PointerButton,
        pressed: bool,
        m: Modifiers,
    ) {
        if !pressed {
            match self.drag.take() {
                Some(Drag::Report { pane, button: b }) => {
                    if let Some((_, o)) = self
                        .placed
                        .iter()
                        .find(|(id, _, _)| *id == pane)
                        .map(|(i, o, _)| (*i, *o))
                        && let Some((_, _, row, col)) = self.grid_point(pane, o, pos)
                    {
                        self.mouse_report(pane, b, false, false, row, col, m);
                    }
                }
                Some(Drag::Select { pane, moved }) => {
                    let empty = self.panes.get(&pane).is_none_or(|p| {
                        p.term
                            .lock()
                            .selection
                            .as_ref()
                            .is_none_or(|s| s.is_empty())
                    });
                    if !moved && empty {
                        if let Some(p) = self.panes.get(&pane) {
                            p.term.lock().selection = None;
                        }
                        if let Some((_, _, _, url)) = self.link.clone() {
                            open(&url);
                        }
                    } else if self.cfg.copy_on_select && !empty {
                        self.copy_selection(ctx);
                    }
                }
                _ => {}
            }
            return;
        }
        if let Some(d) = self
            .dividers
            .iter()
            .find(|d| d.rect.expand(2.0).contains(pos))
        {
            self.drag = Some(Drag::Divider(d.clone()));
            return;
        }
        let Some((id, origin)) = self.pane_at(pos) else {
            return;
        };
        if let Some(t) = self.tabs.get_mut(self.active) {
            t.focus = id;
        }
        let Some((point, side, row, col)) = self.grid_point(id, origin, pos) else {
            return;
        };
        let mode = self
            .panes
            .get(&id)
            .map(|p| *p.term.lock().mode())
            .unwrap_or(TermMode::empty());
        if mode.intersects(TermMode::MOUSE_MODE) && !m.shift {
            let b = match button {
                PointerButton::Primary => 0,
                PointerButton::Middle => 1,
                PointerButton::Secondary => 2,
                _ => return,
            };
            self.mouse_report(id, b, true, false, row, col, m);
            self.drag = Some(Drag::Report {
                pane: id,
                button: b,
            });
            return;
        }
        match button {
            PointerButton::Primary => {
                let now = Instant::now();
                let same = self.clicks.1 == (id, row, col)
                    && now.duration_since(self.clicks.0) < Duration::from_millis(400);
                let count = if same { self.clicks.2 % 3 + 1 } else { 1 };
                self.clicks = (now, (id, row, col), count);
                let ty = match count {
                    2 => SelectionType::Semantic,
                    3 => SelectionType::Lines,
                    _ if m.alt => SelectionType::Block,
                    _ => SelectionType::Simple,
                };
                if let Some(p) = self.panes.get(&id) {
                    p.term.lock().selection = Some(Selection::new(ty, point, side));
                }
                self.drag = Some(Drag::Select {
                    pane: id,
                    moved: count > 1,
                });
            }
            PointerButton::Middle => {
                self.paste_requested = true;
                ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
            }
            PointerButton::Secondary => {
                if let Some(p) = self.panes.get(&id) {
                    let mut t = p.term.lock();
                    if let Some(s) = t.selection.as_mut() {
                        s.update(point, side);
                    }
                }
                if self.cfg.copy_on_select {
                    self.copy_selection(ctx);
                }
            }
            _ => {}
        }
    }

    fn moved(&mut self, pos: Pos2) {
        match &mut self.drag {
            Some(Drag::Divider(d)) => {
                let ratio = match d.dir {
                    SplitDir::Right => (pos.x - d.span.min.x) / d.span.width(),
                    SplitDir::Down => (pos.y - d.span.min.y) / d.span.height(),
                };
                let path = d.path.clone();
                if let Some(t) = self.tabs.get_mut(self.active) {
                    t.root.set_ratio(&path, ratio);
                }
            }
            Some(Drag::Select { pane, moved }) => {
                *moved = true;
                let pane = *pane;
                let Some(origin) = self
                    .placed
                    .iter()
                    .find(|(id, _, _)| *id == pane)
                    .map(|(_, o, _)| *o)
                else {
                    return;
                };
                let Some((point, side, row, _)) = self.grid_point(pane, origin, pos) else {
                    return;
                };
                if let Some(p) = self.panes.get(&pane) {
                    let mut t = p.term.lock();
                    // Dragging past the top or bottom scrolls the history.
                    let rect = self
                        .placed
                        .iter()
                        .find(|(id, _, _)| *id == pane)
                        .map(|(_, _, r)| *r);
                    if let Some(r) = rect {
                        if pos.y < r.min.y {
                            t.scroll_display(Scroll::Delta(1));
                        } else if pos.y > r.max.y && row + 1 >= p.size.rows {
                            t.scroll_display(Scroll::Delta(-1));
                        }
                    }
                    if let Some(s) = t.selection.as_mut() {
                        s.update(point, side);
                    }
                }
            }
            Some(Drag::Report { pane, button }) => {
                let (pane, button) = (*pane, *button);
                let Some(origin) = self
                    .placed
                    .iter()
                    .find(|(id, _, _)| *id == pane)
                    .map(|(_, o, _)| *o)
                else {
                    return;
                };
                let mode = self
                    .panes
                    .get(&pane)
                    .map(|p| *p.term.lock().mode())
                    .unwrap_or(TermMode::empty());
                if mode.intersects(TermMode::MOUSE_DRAG | TermMode::MOUSE_MOTION)
                    && let Some((_, _, row, col)) = self.grid_point(pane, origin, pos)
                    && self.hover.is_none_or(|h| (h.1, h.2) != (row, col))
                {
                    self.mouse_report(pane, button, true, true, row, col, Modifiers::NONE);
                }
            }
            None => {
                if let Some((id, origin)) = self.pane_at(pos) {
                    let mode = self
                        .panes
                        .get(&id)
                        .map(|p| *p.term.lock().mode())
                        .unwrap_or(TermMode::empty());
                    if mode.contains(TermMode::MOUSE_MOTION)
                        && let Some((_, _, row, col)) = self.grid_point(id, origin, pos)
                        && self.hover.is_none_or(|h| h != (id, row, col))
                    {
                        // Motion without a button is button 3 in the X10 encoding.
                        self.mouse_report(id, 3, true, true, row, col, Modifiers::NONE);
                    }
                }
            }
        }
    }

    fn wheel(&mut self, pos: Pos2, unit: egui::MouseWheelUnit, delta: egui::Vec2, m: Modifiers) {
        let Some((id, origin)) = self.pane_at(pos) else {
            return;
        };
        let ch = self
            .fonts
            .as_ref()
            .map(|f| f.cell.h as f32 / self.ppp)
            .unwrap_or(16.0);
        let lines = match unit {
            egui::MouseWheelUnit::Line => delta.y * 3.0,
            egui::MouseWheelUnit::Page => delta.y * 20.0,
            egui::MouseWheelUnit::Point => delta.y / ch,
        };
        self.wheel += lines;
        let n = self.wheel.trunc() as i32;
        if n == 0 {
            return;
        }
        self.wheel -= n as f32;
        let Some((_, _, row, col)) = self.grid_point(id, origin, pos) else {
            return;
        };
        let Some(p) = self.panes.get(&id) else { return };
        let mode = *p.term.lock().mode();
        if mode.intersects(TermMode::MOUSE_MODE) && !m.shift {
            for _ in 0..n.unsigned_abs() {
                self.mouse_report(id, if n > 0 { 64 } else { 65 }, true, false, row, col, m);
            }
        } else if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) && !m.shift {
            let app = mode.contains(TermMode::APP_CURSOR);
            let seq: &[u8] = match (n > 0, app) {
                (true, true) => b"\x1bOA",
                (true, false) => b"\x1b[A",
                (false, true) => b"\x1bOB",
                (false, false) => b"\x1b[B",
            };
            p.write(seq.repeat(n.unsigned_abs() as usize));
        } else {
            p.term.lock().scroll_display(Scroll::Delta(n));
        }
    }

    fn update_hover(&mut self, pos: Pos2) {
        let Some((id, origin)) = self.pane_at(pos) else {
            self.hover = None;
            self.link = None;
            return;
        };
        let Some((point, _, row, col)) = self.grid_point(id, origin, pos) else {
            return;
        };
        if self.hover == Some((id, row, col)) {
            return;
        }
        self.hover = Some((id, row, col));
        self.link = None;
        let Some(p) = self.panes.get(&id) else { return };
        let (link, line) = {
            let t = p.term.lock();
            let cell = &t.grid()[point.line][point.column];
            let link = cell.hyperlink().map(|h| h.uri().to_string());
            let line: Vec<char> = (0..t.columns())
                .map(|c| t.grid()[point.line][Column(c)].c)
                .collect();
            (link, line)
        };
        if let Some(uri) = link {
            self.link = Some((id, row, col..col + 1, uri));
            return;
        }
        if let Some((range, target)) = find_link(&line, col, p.cwd().as_deref()) {
            self.link = Some((id, row, range, target));
        }
    }

    fn tab_title(&self, tab: &Tab) -> String {
        let Some(p) = self.panes.get(&tab.focus) else {
            return "Tether".into();
        };
        if !p.title.is_empty() {
            return p.title.clone();
        }
        if let Some(fg) = p.foreground() {
            let shell = self
                .cfg
                .shell
                .clone()
                .or_else(|| std::env::var("SHELL").ok())
                .unwrap_or_default();
            if !shell.ends_with(&fg) {
                return fg;
            }
        }
        p.cwd()
            .map(|d| home_short(&d))
            .unwrap_or_else(|| "Tether".into())
    }

    /// Programs put symbols in titles (Claude Code puts ✳ and braille spinners) that Geist lacks.
    /// Adds the font the terminal uses for such a symbol to the UI fonts, so titles show it too.
    fn cover_title_glyphs(&mut self, ctx: &egui::Context, title: &str) {
        let probe = theme::font(W::Regular, 13.0);
        for c in title.chars() {
            if c.is_whitespace() || !self.ui_chars.insert(c) {
                continue;
            }
            if ctx.fonts_mut(|f| f.has_glyph(&probe, c)) {
                continue;
            }
            let Some((name, bytes, index)) = self.fonts().fallback_file(c) else {
                continue;
            };
            let mut families = vec![
                egui::InsertFontFamily {
                    family: egui::FontFamily::Proportional,
                    priority: egui::FontPriority::Lowest,
                },
                egui::InsertFontFamily {
                    family: egui::FontFamily::Monospace,
                    priority: egui::FontPriority::Lowest,
                },
            ];
            for w in [W::Regular, W::Medium, W::SemiBold, W::Bold, W::Mono, W::MonoMedium] {
                families.push(egui::InsertFontFamily {
                    family: theme::font(w, 13.0).family,
                    priority: egui::FontPriority::Lowest,
                });
            }
            let mut data = egui::FontData::from_owned(bytes);
            data.index = index;
            ctx.add_font(egui::FontInsert {
                name,
                data,
                families,
            });
            ctx.request_repaint();
        }
    }

    fn tab_bar(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let p = ui.painter_at(rect);
        let n = self.tabs.len();
        let pad = 6.0;
        let gap = 4.0;
        let h = rect.height() - 8.0;
        let w = ((rect.width() - pad * 2.0 - h - n as f32 * gap) / n as f32).min(220.0);
        let tab_rect = |i: usize| {
            Rect::from_min_size(
                pos2(rect.min.x + pad + i as f32 * (w + gap), rect.min.y + 4.0),
                vec2(w, h),
            )
        };
        let t = self.theme;
        let cross = |c: Pos2, r: f32, color: Color32| {
            let s = egui::Stroke::new(1.5, color);
            p.line_segment([c + vec2(-r, -r), c + vec2(r, r)], s);
            p.line_segment([c + vec2(-r, r), c + vec2(r, -r)], s);
        };
        let mut close = None;
        for i in 0..n {
            let r = tab_rect(i);
            let resp = ui.interact(r, Id::unique(("tether-tab", i)), Sense::click_and_drag());
            let x_rect = Rect::from_center_size(pos2(r.max.x - 13.0, r.center().y), vec2(18.0, 18.0));
            let x_resp = ui.interact(x_rect, Id::unique(("tether-tab-close", i)), Sense::click());
            let hovered = resp.hovered() || x_resp.hovered();
            let active = i == self.active;
            let fill = if active {
                t.overlay
            } else if hovered {
                t.surface.lerp_to_gamma(t.overlay, 0.5)
            } else {
                t.surface
            };
            p.rect_filled(r, CornerRadius::same(7), fill);
            let title = self.tab_title(&self.tabs[i]);
            let color = if active { t.text } else { t.subtle };
            let mut job = egui::text::LayoutJob::simple_singleline(
                title,
                theme::font(if active { W::Medium } else { W::Regular }, 12.5),
                color,
            );
            // Room for the close button on both sides keeps the title centred.
            job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 52.0);
            let galley = ui.painter().layout_job(job);
            let tp = pos2(
                r.center().x - galley.size().x / 2.0,
                r.center().y - galley.size().y / 2.0,
            );
            p.with_clip_rect(r.shrink2(vec2(6.0, 0.0))).galley(tp, galley, color);
            if hovered && self.tab_drag.is_none() {
                if x_resp.hovered() {
                    p.rect_filled(x_rect, CornerRadius::same(5), t.surface);
                }
                cross(x_rect.center(), 3.5, if x_resp.hovered() { t.text } else { t.subtle });
            }
            if x_resp.clicked() || resp.middle_clicked() {
                close = Some(i);
            } else if resp.clicked() {
                self.active = i;
            }
            if resp.drag_started() {
                self.tab_drag = Some(i);
                self.active = i;
            }
        }

        let plus = Rect::from_min_size(pos2(tab_rect(n).min.x, rect.min.y + 4.0), vec2(h, h));
        let plus_resp = ui.interact(plus, Id::unique("tether-new-tab"), Sense::click());
        if plus_resp.hovered() {
            p.rect_filled(plus, CornerRadius::same(7), t.surface);
        }
        let s = egui::Stroke::new(1.5, if plus_resp.hovered() { t.text } else { t.subtle });
        let c = plus.center();
        p.line_segment([c + vec2(-5.0, 0.0), c + vec2(5.0, 0.0)], s);
        p.line_segment([c + vec2(0.0, -5.0), c + vec2(0.0, 5.0)], s);

        // A dragged tab moves to the slot under the pointer.
        if let Some(from) = self.tab_drag {
            let (down, x) = ui.input(|i| (i.pointer.primary_down(), i.pointer.interact_pos().map(|p| p.x)));
            if !down || from >= n {
                self.tab_drag = None;
            } else if let Some(x) = x {
                let to = (((x - rect.min.x - pad) / (w + gap)).floor().max(0.0) as usize).min(n - 1);
                if to != from {
                    let tab = self.tabs.remove(from);
                    self.tabs.insert(to, tab);
                    self.active = to;
                    self.tab_drag = Some(to);
                }
            }
        }

        if let Some(i) = close {
            for id in self.tabs[i].panes() {
                self.close_pane(id);
            }
        }
        if plus_resp.clicked() {
            self.run(Action::NewTab, &ui.ctx().clone());
        }
    }

    fn overlays(&mut self, ctx: &egui::Context) {
        let mut close = false;
        let mut run: Option<Action> = None;
        let t = self.theme;
        let frame = Frame::new()
            .fill(t.surface)
            .corner_radius(CornerRadius::same(12))
            .inner_margin(12.0)
            .shadow(t.shadow());
        let keys = self.cfg.keys.clone();
        self.bug.show(ctx, &t);
        match &mut self.overlay {
            Overlay::None => {}
            Overlay::Palette { query, sel } => {
                egui::Area::new(Id::unique("tether-palette"))
                    .order(egui::Order::Foreground)
                    .anchor(Align2::CENTER_TOP, vec2(0.0, 48.0))
                    .show(ctx, |ui| {
                        frame.show(ui, |ui| {
                            ui.set_width(520.0);
                            let te = egui::TextEdit::singleline(query)
                                .hint_text("Type a command")
                                .frame(Frame::NONE)
                                .font(theme::font(W::Regular, 15.0))
                                .desired_width(f32::INFINITY);
                            let r = ui.add(te);
                            r.request_focus();
                            let q = query.to_lowercase();
                            let items: Vec<(&str, &str)> = Action::PALETTE
                                .iter()
                                .copied()
                                .filter(|(label, _)| {
                                    q.split_whitespace()
                                        .all(|w| label.to_lowercase().contains(w))
                                })
                                .collect();
                            let (down, up, enter, esc) = ui.input(|i| {
                                (
                                    i.key_pressed(Key::ArrowDown),
                                    i.key_pressed(Key::ArrowUp),
                                    i.key_pressed(Key::Enter),
                                    i.key_pressed(Key::Escape),
                                )
                            });
                            if r.changed() {
                                *sel = 0;
                            }
                            if down {
                                *sel = (*sel + 1).min(items.len().saturating_sub(1));
                            }
                            if up {
                                *sel = sel.saturating_sub(1);
                            }
                            ui.add_space(8.0);
                            for (i, (label, action)) in items.iter().enumerate().take(12) {
                                let a = Action::parse(action);
                                let short = a
                                    .as_ref()
                                    .and_then(|a| keys.iter().find(|(_, k)| k == a))
                                    .map(|(c, _)| combo_label(c))
                                    .unwrap_or_default();
                                let (row, resp) = ui.allocate_exact_size(
                                    vec2(ui.available_width(), 30.0),
                                    Sense::click(),
                                );
                                if i == *sel || resp.hovered() {
                                    ui.painter()
                                        .rect_filled(row, CornerRadius::same(7), t.overlay);
                                }
                                ui.painter().text(
                                    row.left_center() + vec2(10.0, 0.0),
                                    Align2::LEFT_CENTER,
                                    *label,
                                    theme::font(W::Regular, 13.5),
                                    t.text,
                                );
                                ui.painter().text(
                                    row.right_center() - vec2(10.0, 0.0),
                                    Align2::RIGHT_CENTER,
                                    short,
                                    theme::font(W::Regular, 12.0),
                                    t.muted,
                                );
                                if resp.clicked() || (enter && i == *sel) {
                                    run = a;
                                }
                            }
                            if items.is_empty() {
                                ui.label(egui::RichText::new("No command matches").color(t.muted));
                            }
                            if esc {
                                close = true;
                            }
                        });
                    });
            }
            Overlay::Search {
                query,
                regex,
                matches,
                current,
                pane,
            } => {
                let pane = *pane;
                let rect = self
                    .placed
                    .iter()
                    .find(|(id, _, _)| *id == pane)
                    .map(|(_, _, r)| *r)
                    .unwrap_or(ctx.content_rect());
                let mut nav: Option<Direction> = None;
                let mut changed = false;
                egui::Area::new(Id::unique("tether-search"))
                    .order(egui::Order::Foreground)
                    .fixed_pos(pos2(rect.max.x - 340.0, rect.min.y + 8.0))
                    .show(ctx, |ui| {
                        frame.inner_margin(8.0).show(ui, |ui| {
                            ui.set_width(316.0);
                            ui.horizontal(|ui| {
                                let te = egui::TextEdit::singleline(query)
                                    .hint_text("Search")
                                    .frame(Frame::NONE)
                                    .desired_width(220.0)
                                    .font(theme::font(W::Regular, 14.0));
                                let r = ui.add(te);
                                r.request_focus();
                                changed = r.changed();
                                let count = match (matches.len(), *current) {
                                    (0, _) if !query.is_empty() => "none".to_string(),
                                    (0, _) => String::new(),
                                    (n, Some(c)) => format!("{}/{}", c + 1, n),
                                    (n, None) => n.to_string(),
                                };
                                ui.label(
                                    egui::RichText::new(count)
                                        .color(t.muted)
                                        .font(theme::font(W::Regular, 12.5)),
                                );
                            });
                        });
                        let (enter, shift, esc) = ui.input(|i| {
                            (
                                i.key_pressed(Key::Enter),
                                i.modifiers.shift,
                                i.key_pressed(Key::Escape),
                            )
                        });
                        if enter {
                            nav = Some(if shift {
                                Direction::Right
                            } else {
                                Direction::Left
                            });
                        }
                        if esc {
                            close = true;
                        }
                    });
                if let Some(p) = self.panes.get(&pane) {
                    if changed {
                        *regex = build_regex(query).map(Box::new);
                        *matches = regex
                            .as_mut()
                            .map(|r| all_matches(&p.term.lock(), r))
                            .unwrap_or_default();
                        // Start at the newest match, like searching up from the prompt.
                        *current = if matches.is_empty() {
                            None
                        } else {
                            Some(matches.len() - 1)
                        };
                        if let Some(c) = *current {
                            p.term.lock().scroll_to_point(*matches[c].start());
                        }
                    }
                    if let (Some(dir), false) = (nav, matches.is_empty()) {
                        let n = matches.len();
                        let c = current.unwrap_or(n - 1);
                        *current = Some(if dir == Direction::Left {
                            (c + n - 1) % n
                        } else {
                            (c + 1) % n
                        });
                        p.term
                            .lock()
                            .scroll_to_point(*matches[current.unwrap_or(0)].start());
                    }
                }
            }
            Overlay::Settings { families } => {
                let mut cfg_changes: Vec<(&str, String)> = Vec::new();
                let cfg = &self.cfg;
                egui::Area::new(Id::unique("tether-settings"))
                    .order(egui::Order::Foreground)
                    .anchor(Align2::CENTER_TOP, vec2(0.0, 48.0))
                    .show(ctx, |ui| {
                        frame.inner_margin(18.0).show(ui, |ui| {
                            ui.set_width(440.0);
                            ui.label(
                                egui::RichText::new("Settings")
                                    .font(theme::font(W::SemiBold, 16.0))
                                    .color(t.text),
                            );
                            ui.add_space(10.0);
                            egui::Grid::new("tether-settings-grid")
                                .num_columns(2)
                                .spacing(vec2(16.0, 10.0))
                                .show(ui, |ui| {
                                    ui.label("Font");
                                    let current = if cfg.font_family.is_empty() {
                                        "Geist Mono".to_string()
                                    } else {
                                        cfg.font_family.clone()
                                    };
                                    egui::ComboBox::from_id_salt("font")
                                        .selected_text(&current)
                                        .width(260.0)
                                        .show_ui(ui, |ui| {
                                            for f in families.iter() {
                                                if ui.selectable_label(*f == current, f).clicked() {
                                                    cfg_changes.push(("font_family", f.clone()));
                                                }
                                            }
                                        });
                                    ui.end_row();
                                    ui.label("Size");
                                    let mut size = cfg.font_size;
                                    if ui
                                        .add(
                                            egui::DragValue::new(&mut size)
                                                .range(6.0..=36.0)
                                                .speed(0.1)
                                                .suffix(" pt"),
                                        )
                                        .changed()
                                    {
                                        cfg_changes.push(("font_size", format!("{size:.1}")));
                                    }
                                    ui.end_row();
                                    ui.label("Theme");
                                    let label = |c: Choice| match c {
                                        Choice::System => "Follow the system".to_string(),
                                        Choice::Fixed(p) => p.label().to_string(),
                                    };
                                    egui::ComboBox::from_id_salt("theme")
                                        .selected_text(label(cfg.theme))
                                        .width(260.0)
                                        .show_ui(ui, |ui| {
                                            for c in config::all_themes() {
                                                if ui
                                                    .selectable_label(c == cfg.theme, label(c))
                                                    .clicked()
                                                {
                                                    cfg_changes.push((
                                                        "theme",
                                                        config::theme_key(c).to_string(),
                                                    ));
                                                }
                                            }
                                        });
                                    ui.end_row();
                                    ui.label("Opacity");
                                    let mut op = cfg.opacity;
                                    if ui
                                        .add(
                                            egui::Slider::new(&mut op, 0.5..=1.0).fixed_decimals(2),
                                        )
                                        .changed()
                                    {
                                        cfg_changes
                                            .push(("background_opacity", format!("{op:.2}")));
                                    }
                                    ui.end_row();
                                    ui.label("Crash reports");
                                    let mut on = cfg.crash_reports;
                                    if ui.checkbox(&mut on, "").changed() {
                                        let value = if on { "yes" } else { "no" };
                                        cfg_changes.push(("crash_reports", value.to_string()));
                                    }
                                    ui.end_row();
                                });
                            if cfg.opacity < 1.0 {
                                ui.label(
                                    egui::RichText::new("Opacity changes show after a restart.")
                                        .color(t.muted)
                                        .size(12.0),
                                );
                            }
                            for e in &cfg.errors {
                                ui.label(egui::RichText::new(e).color(t.love).size(12.0));
                            }
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                if ui.button("Open config file").clicked() {
                                    run = Some(Action::EditConfig);
                                }
                                if ui.button("Send feedback").clicked() {
                                    run = Some(Action::Feedback);
                                }
                                if ui.button("Close").clicked() {
                                    close = true;
                                }
                            });
                        });
                    });
                if ctx.input(|i| i.key_pressed(Key::Escape)) {
                    close = true;
                }
                if !cfg_changes.is_empty() {
                    if let Err(e) = config::set_options(&cfg_changes) {
                        eprintln!("tether: could not save the config: {e}");
                    }
                    self.reload_config(ctx);
                }
            }
        }
        if close || run.is_some() {
            self.overlay = Overlay::None;
        }
        if let Some(a) = run {
            self.run(a, ctx);
        }
    }

    fn search_view(
        &self,
        pane: u64,
        top: i32,
        rows: usize,
    ) -> (Vec<RangeInclusive<Point>>, Option<RangeInclusive<Point>>) {
        match &self.overlay {
            Overlay::Search {
                matches,
                current,
                pane: p,
                ..
            } if *p == pane => {
                let bottom = top + rows as i32;
                let vis: Vec<_> = matches
                    .iter()
                    .filter(|m| m.end().line.0 >= top && m.start().line.0 < bottom)
                    .cloned()
                    .collect();
                (vis, current.and_then(|c| matches.get(c).cloned()))
            }
            _ => (Vec::new(), None),
        }
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        if !shot.requested && shot.at.elapsed().as_secs_f32() >= self.opts.shot_delay {
            let slot = shot.image.clone();
            ctx.request_screenshot(move |img| {
                if let Ok(mut s) = slot.lock() {
                    *s = Some(img);
                }
            });
            shot.requested = true;
        }
        let image = shot.image.lock().ok().and_then(|mut s| s.take());
        if let Some(img) = image {
            match save_png(&shot.path, &img) {
                Ok(()) => eprintln!("saved {}", shot.path.display()),
                Err(e) => eprintln!("screenshot failed: {e}"),
            }
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else if shot.at.elapsed() > Duration::from_secs(60) {
            eprintln!("screenshot timed out");
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

fn combo_label(c: &crate::actions::Combo) -> String {
    let mut s = Vec::new();
    if c.ctrl {
        s.push("Ctrl".to_string());
    }
    if c.alt {
        s.push("Alt".into());
    }
    if c.shift {
        s.push("Shift".into());
    }
    if c.sup {
        s.push("Super".into());
    }
    s.push(c.key.symbol_or_name().to_string());
    s.join("+")
}

fn home_short(p: &std::path::Path) -> String {
    if let Some(h) = dirs::home_dir()
        && let Ok(rest) = p.strip_prefix(&h)
    {
        return if rest.as_os_str().is_empty() {
            "~".into()
        } else {
            format!("~/{}", rest.display())
        };
    }
    p.display().to_string()
}

/// Smart case: lower case text matches any case.
fn build_regex(q: &str) -> Option<RegexSearch> {
    if q.is_empty() {
        return None;
    }
    let mut pat = String::new();
    if !q.chars().any(char::is_uppercase) {
        pat.push_str("(?i)");
    }
    for c in q.chars() {
        if "\\.+*?()|[]{}^$#&-~".contains(c) {
            pat.push('\\');
        }
        pat.push(c);
    }
    RegexSearch::new(&pat).ok()
}

fn all_matches(t: &crate::pane::Term, r: &mut RegexSearch) -> Vec<RangeInclusive<Point>> {
    let start = Point::new(t.topmost_line(), Column(0));
    let end = Point::new(t.bottommost_line(), Column(t.columns().saturating_sub(1)));
    RegexIter::new(start, end, Direction::Right, t, r)
        .take(5000)
        .collect()
}

/// A URL or an existing file path around column `col`.
fn find_link(
    line: &[char],
    col: usize,
    cwd: Option<&std::path::Path>,
) -> Option<(Range<usize>, String)> {
    let stop =
        |c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '`' | '|' | '\0');
    if col >= line.len() || stop(line[col]) {
        return None;
    }
    let mut a = col;
    while a > 0 && !stop(line[a - 1]) {
        a -= 1;
    }
    let mut b = col + 1;
    while b < line.len() && !stop(line[b]) {
        b += 1;
    }
    let word: String = line[a..b].iter().collect();
    for scheme in ["https://", "http://", "file://", "ftp://", "mailto:"] {
        if let Some(i) = word.find(scheme) {
            let mut url = word[i..].to_string();
            let mut end = b;
            // Trailing punctuation and closing brackets usually belong to the sentence.
            while let Some(last) = url.chars().last() {
                let unbalanced = last == ')' && url.matches('(').count() < url.matches(')').count();
                if matches!(last, '.' | ',' | ';' | ':' | '!' | '?' | ']' | '}') || unbalanced {
                    url.pop();
                    end -= 1;
                } else {
                    break;
                }
            }
            let start = a + word[..i].chars().count();
            if col >= end {
                return None;
            }
            return Some((start..end, url));
        }
    }
    let trimmed = word.trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | ',' | ';'));
    let path_part = trimmed.split(':').next().unwrap_or(trimmed);
    if !path_part.contains('/') && !path_part.contains('.') {
        return None;
    }
    let p = if let Some(rest) = path_part.strip_prefix("~/") {
        dirs::home_dir()?.join(rest)
    } else {
        let pb = PathBuf::from(path_part);
        if pb.is_absolute() { pb } else { cwd?.join(pb) }
    };
    if !p.exists() {
        return None;
    }
    let lead = word
        .find(trimmed)
        .map(|i| word[..i].chars().count())
        .unwrap_or(0);
    let start = a + lead;
    let end = start + path_part.chars().count();
    (col < end).then(|| (start..end, p.to_string_lossy().into_owned()))
}

fn open(target: &str) {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(opener)
        .arg(target)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

fn save_png(path: &std::path::Path, img: &egui::ColorImage) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let [w, h] = img.size;
    let bytes: Vec<u8> = img
        .pixels
        .iter()
        .flat_map(|c| c.to_srgba_unmultiplied())
        .collect();
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&bytes).map_err(|e| e.to_string())
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        if let Some(f) = raw.viewport().focused
            && f != self.window_focused
        {
            self.window_focused = f;
            if let Some(p) = self.focused_pane()
                && p.term.lock().mode().contains(TermMode::FOCUS_IN_OUT)
            {
                p.write(if f {
                    b"\x1b[I".to_vec()
                } else {
                    b"\x1b[O".to_vec()
                });
            }
        }
        if !matches!(self.overlay, Overlay::None) || self.bug.is_open() {
            return;
        }
        // The terminal takes keyboard input before egui, so Tab, arrows and Escape never move egui focus.
        let mut keep = Vec::with_capacity(raw.events.len());
        for e in raw.events.drain(..) {
            match e {
                Event::Key { .. }
                | Event::Text(_)
                | Event::Copy
                | Event::Cut
                | Event::Paste(_)
                | Event::Ime(egui::ImeEvent::Commit(_)) => self.input.push(e),
                other => keep.push(other),
            }
        }
        raw.events = keep;
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();
        if ppp != self.ppp {
            self.ppp = ppp;
            if self.fonts.is_some() {
                self.reconfigure_fonts();
            }
        }
        if self.cfg_changed.swap(false, Ordering::Relaxed) {
            self.reload_config(&ctx);
        }
        if self.tabs.is_empty() && self.panes.is_empty() {
            let (cwd, cmd) = (self.opts.cwd.clone(), self.opts.command.clone());
            self.new_tab(&ctx, cwd, cmd);
            if self.tabs.is_empty() {
                ctx.send_viewport_cmd(ViewportCommand::Close);
                return;
            }
            // Screenshot tests run actions from TETHER_SHOT_ACTIONS (split by ";"), for example splits and tabs.
            if self.shot.is_some()
                && let Ok(list) = std::env::var("TETHER_SHOT_ACTIONS")
            {
                for a in list.split(';').filter_map(Action::parse) {
                    self.run(a, &ctx);
                }
            }
        }
        self.handle_term_events(&ctx);
        self.handle_keys(&ctx);
        if self.tabs.is_empty() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        self.active = self.active.min(self.tabs.len() - 1);

        let title = self.tab_title(&self.tabs[self.active]);
        for i in 0..self.tabs.len() {
            let t = self.tab_title(&self.tabs[i]);
            self.cover_title_glyphs(&ctx, &t);
        }
        if title != self.title {
            self.title = title.clone();
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
        }
        let th = self.theme;
        theme::window::title_bar(ui, &th, &title);

        let mut area = ui.available_rect_before_wrap();
        if self.tabs.len() >= self.cfg.tab_bar_min_tabs.max(1) && self.tabs.len() > 1 {
            let bar = Rect::from_min_size(area.min, vec2(area.width(), TAB_BAR));
            ui.painter().rect_filled(
                bar,
                CornerRadius::ZERO,
                Color32::from_rgb(self.pal.bg()[0], self.pal.bg()[1], self.pal.bg()[2]),
            );
            self.tab_bar(ui, bar);
            area.min.y += TAB_BAR;
        }
        ui.allocate_rect(area, Sense::hover());

        // Pane rects snap to whole pixels, so cells land on pixel edges.
        let snap = |v: f32| (v * ppp).round() / ppp;
        let area = Rect::from_min_max(
            pos2(snap(area.min.x), snap(area.min.y)),
            pos2(snap(area.max.x), snap(area.max.y)),
        );
        let (rects, divs) = self.tabs[self.active].layout(area, GAP);
        self.dividers = divs;
        let cell = self.cell();
        let pad = (self.cfg.padding * ppp).round();
        let multi = rects.len() > 1;
        let focus = self.tabs[self.active].focus;
        let mut placed = Vec::new();
        for (id, r) in &rects {
            let inner_w = (r.width() * ppp - pad * 2.0).max(cell.0 as f32);
            let inner_h = (r.height() * ppp - pad * 2.0).max(cell.1 as f32);
            let size = Size {
                cols: (inner_w / cell.0 as f32) as usize,
                rows: (inner_h / cell.1 as f32) as usize,
            };
            if let Some(p) = self.panes.get_mut(id) {
                p.resize(size, cell);
            }
            // The grid sits in the middle of the pane, like Kitty's placement_strategy center.
            let free_x = ((inner_w - (size.cols * cell.0 as usize) as f32) / 2.0).floor();
            let free_y = ((inner_h - (size.rows * cell.1 as usize) as f32) / 2.0).floor();
            placed.push((
                *id,
                [
                    (r.min.x * ppp + pad + free_x).round(),
                    (r.min.y * ppp + pad + free_y).round(),
                ],
                *r,
            ));
        }
        self.placed = placed;
        self.handle_mouse(&ctx);

        // Cursor blinking stops some seconds after the last key, like Kitty.
        let since = self.last_input.elapsed().as_secs_f32();
        let blink =
            self.cfg.blink > 0.0 && self.window_focused && since < self.cfg.stop_blink_after;
        let cursor_on = !blink || ((since / self.cfg.blink) as u32).is_multiple_of(2);
        if blink {
            let next = self.cfg.blink - since % self.cfg.blink;
            ctx.request_repaint_after(Duration::from_secs_f32(next.max(0.01)));
        }

        let gap_tone = mix(self.pal.bg(), [0, 0, 0], 0.35);
        let focus_tone = mix(self.pal.bg(), self.pal.fg(), 0.035);
        let mut b = Builder::default();
        if multi {
            let full = [
                area.min.x * ppp,
                area.min.y * ppp,
                area.max.x * ppp,
                area.max.y * ppp,
            ];
            b.rect(
                full[0],
                full[1],
                full[2] - full[0],
                full[3] - full[1],
                gap_tone,
                self.cfg.opacity,
            );
        }
        let opacity = self.cfg.opacity;
        let th = self.theme;
        let searches: Vec<_> = self
            .placed
            .iter()
            .map(|(id, _, _)| {
                let (off, rows) = self
                    .panes
                    .get(id)
                    .map(|p| (p.term.lock().grid().display_offset() as i32, p.size.rows))
                    .unwrap_or((0, 0));
                self.search_view(*id, -off, rows)
            })
            .collect();
        let fonts = self
            .fonts
            .as_mut()
            .expect("fonts load before the first pane");
        for ((id, origin, r), (matches, current)) in self.placed.iter().zip(searches) {
            let Some(p) = self.panes.get(id) else {
                continue;
            };
            let focused = *id == focus && self.window_focused;
            let hover = self.hover.filter(|h| h.0 == *id).map(|h| (h.1, h.2));
            let link = self
                .link
                .as_ref()
                .filter(|l| l.0 == *id)
                .map(|l| (l.1, l.2.clone()));
            let look = Look {
                pal: &self.pal,
                bg: if multi && *id == focus {
                    focus_tone
                } else {
                    self.pal.bg()
                },
                opacity,
                focused,
                cursor_on: cursor_on || !focused,
                cursor_default: CursorShape::Block,
                hover,
                link,
                matches: &matches,
                current: current.as_ref(),
                search_bg: [th.gold.r(), th.gold.g(), th.gold.b()],
                current_bg: [th.rose.r(), th.rose.g(), th.rose.b()],
                match_fg: [th.base.r(), th.base.g(), th.base.b()],
                ppp,
            };
            let area_px = [r.min.x * ppp, r.min.y * ppp, r.max.x * ppp, r.max.y * ppp];
            view::draw(&mut b, fonts, &mut self.atlas, p, *origin, area_px, &look);
        }
        if self.atlas.take_full() {
            // The atlas ran out of room: start over and draw again next frame.
            self.atlas.clear();
            ctx.request_repaint();
        }
        let frame = b.finish(&mut self.atlas);
        ui.painter().add(egui_wgpu::Callback::new_paint_callback(
            ctx.content_rect(),
            Callback(frame),
        ));

        self.overlays(&ctx);
        self.screenshot(&ctx);
        if !self.traced {
            self.traced = true;
            if let Some(t) = crate::STARTED.get() {
                eprintln!("tether: first frame after {:?}", t.elapsed());
            }
        }
    }
}
