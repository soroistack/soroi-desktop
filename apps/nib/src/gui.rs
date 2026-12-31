//! The window: takes keys and the mouse, runs the editor and draws it.

mod bars;
mod boxes;
mod panes;
mod text;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Event, FontData, FontFamily, FontInsert, FontPriority, InsertFontFamily, Modifiers, MouseWheelUnit,
    PointerButton, Pos2, RawInput, Rect, Ui, ViewportCommand, vec2,
};
use soroi_desktop_report::BugDialog;
use soroi_desktop_theme::{self as theme, W, font};

use crate::editor::{Editor, Mode, Msg, Tx};
use crate::key::{Input, Key, parse_keys};
use crate::mouse::{Button, Kind, MouseEvent};
use crate::settings::Settings;
use crate::window::WinId;
use panes::Glide;
use text::Look;

/// Set by SIGTERM and SIGHUP.
pub static STOP: AtomicBool = AtomicBool::new(false);

/// Places a click works on, apart from the text.
#[derive(Clone, Copy)]
enum Hit {
    Tab(usize),
    Review,
    Row(usize),
    Answer(char),
    Keys(&'static str),
}

pub struct App {
    pub ed: Editor,
    rx: Receiver<Msg>,
    look: Look,
    /// The palette that egui draws with.
    applied: Option<theme::Theme>,
    /// The part of the window that holds text.
    area: Rect,
    glide: HashMap<WinId, Glide>,
    /// The cursor on the screen.
    cursor: Option<Rect>,
    hits: Vec<(Rect, Hit)>,
    pointer: Option<Pos2>,
    held: Option<Button>,
    /// Parts of a row the wheel has turned.
    wheel: f32,
    title: String,
    pasted: bool,
    bug: BugDialog,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, start: impl FnOnce(&mut Editor)) -> App {
        let ctx = &cc.egui_ctx;
        theme::install(ctx);
        add_fonts(ctx);
        let (to, rx) = channel();
        let (settings, bad) = Settings::load();
        let cwd = std::env::current_dir().unwrap_or_else(|_| "/".into());
        let look = Look::empty(settings.font_size);
        let mut ed = Editor::new((120, 40), settings, cwd, Tx { to, window: ctx.clone() });
        if let Some(b) = bad.into_iter().next() {
            ed.error(b);
        }
        start(&mut ed);
        App {
            ed,
            rx,
            look,
            applied: None,
            area: Rect::ZERO,
            glide: HashMap::new(),
            cursor: None,
            hits: Vec::new(),
            pointer: None,
            held: None,
            wheel: 0.0,
            title: String::new(),
            pasted: false,
            bug: BugDialog::default(),
        }
    }

    /// Hands the messages of threads to the editor, for a short time.
    fn drain(&mut self) {
        let from = Instant::now();
        while from.elapsed() < Duration::from_millis(12) {
            let Ok(m) = self.rx.try_recv() else { return };
            match m {
                Msg::Job(f) => {
                    f(&mut self.ed);
                    self.ed.dirty = true;
                }
                Msg::Lsp(id, v) => self.ed.lsp_message(id, v),
                Msg::LspGone(id) => self.ed.lsp_gone(id),
            }
        }
        self.ed.tx.window.request_repaint();
    }

    /// Closes the window, or asks first when a program still runs in a terminal.
    fn closing(&mut self, ctx: &egui::Context) {
        let stop = STOP.load(Ordering::Relaxed);
        let asked = ctx.input(|i| i.viewport().close_requested());
        if !(asked || self.ed.quit || stop) {
            return;
        }
        let busy = self.ed.busy_terminal().filter(|_| !stop && !self.ed.sure);
        if let Some(name) = busy {
            self.ed.quit = false;
            if asked {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            }
            self.ed.ask(
                format!("{name} still runs in a terminal"),
                &[('s', "Stop it and close"), ('n', "Go back")],
                |ed, c| {
                    (ed.sure, ed.quit) = (c == 's', c == 's');
                },
            );
        } else if !asked {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    // ---- keys

    fn take_input(&mut self, raw: &mut RawInput) {
        if self.bug.is_open() {
            return;
        }
        let mut keep = Vec::with_capacity(raw.events.len());
        // Text of a press with Alt is not typed.
        let mut quiet = false;
        for e in raw.events.drain(..) {
            match e {
                Event::Key { key, pressed: true, modifiers: m, .. } => {
                    quiet = m.ctrl || m.command || (m.alt && !cfg!(target_os = "macos"));
                    if !self.shortcut(key, m)
                        && !m.mac_cmd
                        && let Some(k) = Key::from_egui(key, m)
                    {
                        self.ed.key(k);
                    }
                }
                Event::Key { key: egui::Key::V, pressed: false, modifiers: m, .. } => {
                    // An empty clipboard gives no paste, only the end of the press.
                    if !std::mem::take(&mut self.pasted) && m.ctrl && !m.shift && !cfg!(target_os = "macos") {
                        self.paste_key(String::new());
                    }
                }
                Event::Key { .. } => {}
                Event::Text(t) | Event::Ime(egui::ImeEvent::Commit(t)) => {
                    if !std::mem::take(&mut quiet) {
                        t.chars().for_each(|c| self.ed.key(Key::ch(c)));
                    }
                }
                Event::Copy => self.copy(),
                Event::Cut if cfg!(target_os = "macos") => self.copy(),
                Event::Cut => self.ed.key(Key::ctrl('x')),
                Event::Paste(t) => {
                    self.pasted = true;
                    self.paste_key(t);
                }
                e => keep.push(e),
            }
        }
        raw.events = keep;
    }

    /// Ctrl+C keeps its meaning in Vim, and copies a selection.
    fn copy(&mut self) {
        if matches!(self.ed.mode, Mode::Visual(_)) {
            self.ed.feed(&parse_keys("\"+y").into_iter().map(Input::Key).collect::<Vec<_>>());
            self.ed.say("Copied");
        } else if !cfg!(target_os = "macos") {
            self.ed.key(Key::ctrl('c'));
        }
    }

    /// Ctrl+V pastes where text is typed. In normal mode it selects a block.
    fn paste_key(&mut self, text: String) {
        let typing = matches!(self.ed.mode, Mode::Insert | Mode::Replace | Mode::Command) || cfg!(target_os = "macos");
        match typing {
            true if text.is_empty() => {}
            true => self.ed.input(Input::Text(text)),
            false => self.ed.key(Key::ctrl('v')),
        }
    }

    /// The keys that windows have everywhere. True when the key was one.
    fn shortcut(&mut self, key: egui::Key, m: Modifiers) -> bool {
        use egui::Key as K;
        let ed = &mut self.ed;
        if key == K::Tab && m.ctrl {
            let n = ed.tabs.len();
            ed.go_tab((ed.tab + if m.shift { n - 1 } else { 1 }) % n);
            return true;
        }
        if !m.command || m.alt {
            return false;
        }
        let free = ed.picker.is_none() && ed.cmdline.is_none() && ed.confirm.is_none();
        match key {
            K::Q => ed.quit = true,
            K::S if !m.shift && ed.mode != Mode::Terminal => {
                if free {
                    ed.command("write");
                }
            }
            K::P if m.shift => {
                if ed.mode == Mode::Terminal {
                    ed.mode = Mode::Normal;
                } else if !matches!(ed.mode, Mode::Visual(_)) {
                    ed.key(Key::ESC);
                }
                ed.key(Key::ch(':'));
            }
            K::C if m.shift => self.copy(),
            K::V if m.shift => {
                if let Some(r) = ed.regs.get(Some('+')) {
                    ed.input(Input::Text(r.text));
                }
            }
            K::W if m.shift || cfg!(target_os = "macos") => {
                if free {
                    ed.command("quit");
                }
            }
            K::Plus | K::Equals => ed.resize_text(1.0),
            K::Minus => ed.resize_text(-1.0),
            K::Num0 => ed.resize_text(0.0),
            _ => return false,
        }
        true
    }

    // ---- the mouse

    fn mouse(&mut self, ui: &Ui) {
        let events = ui.input(|i| i.events.clone());
        self.pointer = ui.input(|i| i.pointer.latest_pos());
        for e in events {
            match e {
                Event::PointerButton { pos, button, pressed, .. } => {
                    let b = match button {
                        PointerButton::Primary => Button::Left,
                        PointerButton::Middle => Button::Middle,
                        PointerButton::Secondary => Button::Right,
                        _ => continue,
                    };
                    if pressed {
                        if self.click(pos, b) {
                            continue;
                        }
                        self.held = Some(b);
                        self.send(pos, Kind::Down(b));
                    } else if self.held.take().is_some() {
                        self.send(pos, Kind::Up(b));
                    }
                }
                Event::PointerMoved(pos) => self.send(pos, self.held.map_or(Kind::Moved, Kind::Drag)),
                Event::MouseWheel { unit, delta, modifiers, .. } => {
                    if modifiers.command {
                        self.ed.resize_text(delta.y.signum());
                        continue;
                    }
                    self.wheel -= match unit {
                        MouseWheelUnit::Point => delta.y / self.look.cell.y,
                        MouseWheelUnit::Line => delta.y * 3.0,
                        MouseWheelUnit::Page => delta.y * 20.0,
                    };
                    let rows = self.wheel.trunc();
                    self.wheel -= rows;
                    if let Some(pos) = self.pointer.filter(|_| rows != 0.0) {
                        self.roll(pos, rows as isize);
                    }
                }
                Event::WindowFocused(false) => {
                    self.ed.focused = false;
                    let open: Vec<usize> = self.ed.bufs.keys().copied().collect();
                    open.into_iter().for_each(|b| self.ed.autosave(b));
                }
                Event::WindowFocused(true) => {
                    self.ed.came_back();
                    self.ed.follow_theme();
                }
                _ => {}
            }
        }
    }

    /// A press on a row, a tab or an answer. A press beside an open box closes it.
    fn click(&mut self, pos: Pos2, b: Button) -> bool {
        let hit = self.hits.iter().rev().find(|h| h.0.contains(pos)).map(|h| h.1);
        match hit {
            Some(Hit::Tab(i)) if b == Button::Middle => self.ed.close_tab(i),
            Some(Hit::Tab(i)) => self.ed.go_tab(i),
            Some(Hit::Review) => {
                match self.ed.mode {
                    Mode::Normal => {}
                    Mode::Terminal => self.ed.mode = Mode::Normal,
                    _ => self.ed.key(Key::ESC),
                }
                self.ed.toggle_diff();
            }
            Some(Hit::Answer(c)) => self.ed.key(Key::ch(c)),
            Some(Hit::Keys(k)) => parse_keys(k).into_iter().for_each(|k| self.ed.key(k)),
            Some(Hit::Row(i)) => {
                if let Some(c) = &mut self.ed.cmdline {
                    c.row = i;
                } else if let Some(p) = &mut self.ed.picker {
                    p.sel = i;
                }
                self.ed.key(Key::ENTER);
            }
            None if self.ed.confirm.is_some() || self.ed.cmdline.is_some() || self.ed.picker.is_some() => {
                self.ed.key(Key::ESC);
            }
            None => return !self.area.contains(pos),
        }
        self.ed.dirty = true;
        true
    }

    fn roll(&mut self, pos: Pos2, rows: isize) {
        if self.ed.picker.is_some() {
            return self.ed.picker_step(rows.signum());
        }
        let Some(id) = self.window_at(pos).filter(|_| self.ed.cmdline.is_none()) else { return };
        if self.ed.terminal_live(id) {
            // A terminal takes three rows at a time.
            for _ in 0..rows.unsigned_abs().div_ceil(3) {
                self.send(pos, if rows < 0 { Kind::ScrollUp } else { Kind::ScrollDown });
            }
        } else {
            self.ed.scroll_by(id, rows);
        }
    }

    fn window_at(&self, pos: Pos2) -> Option<WinId> {
        self.ed.tabs[self.ed.tab].windows().into_iter().find(|w| self.window_rect(*w).contains(pos))
    }

    /// Tells the editor about the mouse, in cells. A drag stays in the window it started in.
    fn send(&mut self, pos: Pos2, kind: Kind) {
        let id = match kind {
            Kind::Drag(_) | Kind::Up(_) => Some(self.ed.win_id()),
            _ => self.window_at(pos),
        };
        let Some(id) = id else { return };
        let (r, c) = (self.ed.wins[&id].rect, self.look.cell);
        let at = (pos - self.area.min).max(vec2(0.0, 0.0));
        let x = ((at.x / c.x) as usize).clamp(r.x, r.right().max(r.x + 1) - 1);
        let y = ((at.y / c.y) as usize).clamp(r.y, r.bottom().max(r.y + 1) - 1);
        self.ed.mouse(MouseEvent { kind, x, y });
    }

    // ---- drawing

    pub fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let t = self.ed.theme.ui;
        if self.applied != Some(t) {
            let v = t.visuals();
            ctx.set_visuals_of(egui::Theme::Dark, v.clone());
            ctx.set_visuals_of(egui::Theme::Light, v);
            self.applied = Some(t);
        }
        let title = self.ed.title();
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        theme::window::title_bar(ui, &t, &self.title);
        if !self.look.fits(ui, self.ed.settings.font_size) {
            self.look = Look::new(ui, self.ed.settings.font_size);
        }
        if !self.bug.is_open() {
            self.mouse(ui);
        }
        let all = ui.available_rect_before_wrap();
        let p = ui.painter().clone();
        p.rect_filled(all, 0.0, t.base);
        self.hits.clear();

        // The review is a place of its own, not a tab.
        let many = self.ed.tabs.len() > 1 && self.ed.diff().is_none();
        let (tabs, rest) = all.split_top_bottom_at_y(all.min.y + if many { bars::TABS } else { 0.0 });
        let (area, bar) = rest.split_top_bottom_at_y(rest.max.y - bars::STATUS);
        self.area = area;
        let c = self.look.cell;
        let size = ((area.width() / c.x).max(1.0) as usize, (area.height() / c.y).max(1.0) as usize);
        if size != self.ed.size {
            self.ed.size = size;
            self.ed.layout();
            self.ed.scroll_to_cursor();
        }
        self.ed.settle();
        self.ed.dirty = false;
        if self.ed.is_fresh() {
            self.start_page(&p);
        } else {
            self.windows(ui);
        }
        if many {
            self.tabs(&p, tabs);
        }
        self.status(&p, bar);
        self.notes(&p);
        self.completion(&p);
        self.float(&p);
        self.picker_box(&p);
        self.command_box(&p);
        self.key_help(&p);
        self.confirm_box(&p);
        if std::mem::take(&mut self.ed.feedback) {
            self.bug.open();
        }
        self.bug.show(&ctx, &t);
        if self.ed.dirty {
            ctx.request_repaint();
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut RawInput) {
        self.take_input(raw);
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain();
        self.ed.tick();
        self.closing(ctx);
        ctx.request_repaint_after(self.ed.wait());
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.ed.theme.ui.base.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.ed.leave();
        self.ed.stop_preview();
        self.ed.lsp_stop();
    }
}

impl Drop for App {
    fn drop(&mut self) {
        // After a crash the texts come back at the next start.
        if std::thread::panicking() {
            self.ed.rescue();
        }
    }
}

/// Adds the icons, and the fonts of the system for characters that the own ones lack.
fn add_fonts(ctx: &egui::Context) {
    let own = [W::Regular, W::Medium, W::SemiBold, W::Bold, W::Mono, W::MonoMedium].map(|w| font(w, 1.0).family);
    let last = |family: FontFamily| InsertFontFamily { family, priority: FontPriority::Lowest };
    let icons = FontData::from_static(include_bytes!("../assets/fonts/icons.ttf"));
    ctx.add_font(FontInsert { name: "nib-icons".into(), data: icons, families: own.into_iter().map(last).collect() });
    ctx.add_font_provider(Arc::new(move |r: &egui::FallbackRequest<'_>| {
        let c = r.cluster.chars().next()?;
        let find = format!(":charset={:x}:color=false:fontformat=TrueType", c as u32);
        let out = std::process::Command::new("fc-match").args(["-f", "%{file}\n%{index}", &find]).output().ok()?;
        let out = String::from_utf8(out.stdout).ok()?;
        let (file, index) = out.split_once('\n')?;
        let mut data = FontData::from_owned(std::fs::read(file).ok()?);
        data.index = index.parse().ok()?;
        Some(FontInsert { name: file.into(), data, families: vec![last(r.family.clone())] })
    }));
}
