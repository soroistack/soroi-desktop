use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, ColorImage, CornerRadius, CursorIcon, Event, Frame, Id, Key, Margin, Modifiers, Order, Rect, Sense,
    Stroke, StrokeKind, Ui, ViewportCommand, pos2, vec2,
};

use crate::check::{self, Level, Msg, Pkg, Report};
use crate::list::{self, SortKey, Tab};
use crate::settings::Settings;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{self, Choice, Palette, Theme, W};
use crate::upgrade;
use crate::views;

/// A check older than this runs again while the window is open.
const STALE: Duration = Duration::from_secs(60 * 60);

#[derive(Default)]
pub struct Options {
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    pub select: Option<String>,
    pub filter: Option<String>,
    pub tab: Option<Tab>,
    pub confirm: bool,
    pub theme_menu: bool,
    pub demo: bool,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Options, String> {
        let mut o = Options::default();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            let mut value = || it.next().cloned().ok_or(format!("{a} needs a value"));
            match a.as_str() {
                "--screenshot" => o.screenshot = Some(PathBuf::from(value()?)),
                "--theme" => o.theme = Some(Choice::from_key(&value()?).ok_or("unknown theme")?),
                "--select" => o.select = Some(value()?),
                "--filter" => o.filter = Some(value()?),
                "--tab" => o.tab = Some(Tab::from_key(&value()?).ok_or("unknown tab")?),
                "--confirm" => o.confirm = true,
                "--theme-menu" => o.theme_menu = true,
                "--demo" => o.demo = true,
                _ => return Err(format!("unknown argument {a}")),
            }
        }
        Ok(o)
    }
}

struct Toast {
    ok: bool,
    title: String,
    detail: String,
    at: Instant,
}

struct Shot {
    path: PathBuf,
    frames: usize,
    requested: bool,
    image: Arc<Mutex<Option<Arc<ColorImage>>>>,
    started: Instant,
}

/// Package table state that the views read and change.
pub struct Table {
    pub rows: Vec<usize>,
    pub dirty: bool,
    pub selected: Option<String>,
    pub scroll_to_selected: bool,
    pub offset: f32,
    pub view_h: f32,
    pub focus_search: bool,
}

pub enum Run {
    Idle,
    Checking { rx: Receiver<Msg>, step: String, since: Instant },
    Upgrading { rx: Receiver<Option<i32>>, terminal: String },
}

pub struct App {
    pub run: Run,
    pub report: Option<Report>,
    pub error: Option<String>,
    checked_at: Option<Instant>,
    pub settings: Settings,
    pub filter: String,
    pub tab: Tab,
    pub table: Table,
    pub host: String,
    demo: bool,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub theme_menu: bool,
    pub theme_button: Rect,
    /// Tab arrives through `raw_input_hook`, before egui can use it to move the keyboard focus.
    tab_pressed: bool,
    pub confirm: bool,
    pub terminal: Option<upgrade::Terminal>,
    toast: Option<Toast>,
    shot: Option<Shot>,
    select_name: Option<String>,
}

pub const SEARCH_ID: &str = "upkeep-search";

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        // Screenshots start from the defaults, so they never show this machine's saved choices.
        let mut settings = if opts.screenshot.is_some() { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let shot = opts.screenshot.map(|path| Shot {
            path,
            frames: 0,
            requested: false,
            image: Arc::new(Mutex::new(None)),
            started: Instant::now(),
        });
        let host = if opts.demo { crate::demo::HOST.to_string() } else { hostname() };
        let mut app = App {
            run: Run::Idle,
            report: None,
            error: None,
            checked_at: None,
            settings,
            filter: opts.filter.unwrap_or_default(),
            tab: opts.tab.unwrap_or(Tab::All),
            table: Table {
                rows: Vec::new(),
                dirty: true,
                selected: None,
                scroll_to_selected: false,
                offset: 0.0,
                view_h: 0.0,
                focus_search: false,
            },
            host,
            demo: opts.demo,
            system_palette: theme::detect_system(),
            applied: None,
            theme_menu: opts.theme_menu,
            theme_button: Rect::NOTHING,
            tab_pressed: false,
            confirm: false,
            terminal: upgrade::find(),
            toast: None,
            shot,
            select_name: opts.select,
        };
        app.confirm = opts.confirm;
        app.check(&cc.egui_ctx);
        app
    }

    pub fn palette(&self, ctx: &egui::Context) -> Palette {
        match self.settings.theme {
            Choice::Fixed(p) => p,
            Choice::System => self.system_palette.unwrap_or_else(|| fallback(ctx)),
        }
    }

    pub fn system_palette(&self, ctx: &egui::Context) -> Palette {
        self.system_palette.unwrap_or_else(|| fallback(ctx))
    }

    pub fn checking(&self) -> bool {
        matches!(self.run, Run::Checking { .. })
    }

    pub fn busy(&self) -> bool {
        !matches!(self.run, Run::Idle)
    }

    pub fn check(&mut self, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        let rx = check::spawn(ctx.clone(), self.demo);
        self.run = Run::Checking { rx, step: "Starting".into(), since: Instant::now() };
    }

    pub fn selected_pkg(&self) -> Option<&Pkg> {
        let name = self.table.selected.as_deref()?;
        self.report.as_ref()?.pkgs.iter().find(|p| p.name == name)
    }

    pub fn change(&mut self, f: impl FnOnce(&mut Settings)) {
        f(&mut self.settings);
        self.settings.save();
        self.table.dirty = true;
    }

    pub fn sort_by(&mut self, key: SortKey) {
        self.change(|s| {
            if s.sort == key {
                s.desc = !s.desc;
            } else {
                s.sort = key;
                s.desc = key.default_desc();
            }
        });
    }

    pub fn set_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.table.dirty = true;
        self.table.offset = 0.0;
    }

    pub fn ask_upgrade(&mut self) {
        if self.report.as_ref().is_some_and(|r| !r.pkgs.is_empty()) && !self.busy() {
            self.confirm = true;
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let mut done = None;
        match &mut self.run {
            Run::Checking { rx, step, .. } => {
                while let Ok(m) = rx.try_recv() {
                    match m {
                        Msg::Step(s) => *step = s,
                        Msg::Done(r) => done = Some(*r),
                    }
                }
                if let Some(r) = done {
                    self.run = Run::Idle;
                    self.checked_at = Some(Instant::now());
                    match r {
                        Ok(rep) => {
                            self.report = Some(rep);
                            self.error = None;
                        }
                        Err(e) => self.error = Some(e),
                    }
                    self.table.dirty = true;
                }
            }
            Run::Upgrading { rx, terminal } => {
                if let Ok(code) = rx.try_recv() {
                    let (ok, title) = match code {
                        Some(0) => (true, "Upgrade finished".to_string()),
                        Some(c) => (false, format!("Upgrade stopped with exit code {c}")),
                        None => (false, format!("{terminal} closed")),
                    };
                    self.toast(ok, &title, "Checking again");
                    self.run = Run::Idle;
                    self.check(ctx);
                }
            }
            Run::Idle => {
                if self.shot.is_none() && self.checked_at.is_some_and(|t| t.elapsed() > STALE) {
                    self.check(ctx);
                }
            }
        }
        if self.table.dirty {
            self.table.rows = match &self.report {
                Some(r) => list::rows(r, self.tab, &self.filter, self.settings.sort, self.settings.desc),
                None => Vec::new(),
            };
            self.table.dirty = false;
            self.select_by_name();
        }
        if !self.busy() {
            ctx.request_repaint_after(Duration::from_secs(30));
        }
    }

    /// `--select`: picks the first visible package whose name has the text.
    fn select_by_name(&mut self) {
        let Some(name) = &self.select_name else { return };
        let Some(r) = &self.report else { return };
        if let Some(&i) = self.table.rows.iter().find(|&&i| r.pkgs[i].name.contains(name.as_str())) {
            self.table.selected = Some(r.pkgs[i].name.clone());
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.tab_pressed) && !self.confirm {
            let i = Tab::ALL.iter().position(|t| *t == self.tab).unwrap_or(0);
            self.set_tab(Tab::ALL[(i + 1) % Tab::ALL.len()]);
        }
        if self.confirm {
            return;
        }
        let typing = ctx.memory(|m| m.has_focus(Id::unique(SEARCH_ID)));
        let press = |k: Key, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        if press(Key::F5, Modifiers::NONE) || press(Key::R, Modifiers::COMMAND) {
            self.check(ctx);
        }
        if press(Key::U, Modifiers::COMMAND) {
            self.ask_upgrade();
        }
        if typing {
            if press(Key::Escape, Modifiers::NONE) {
                self.filter.clear();
                self.table.dirty = true;
                ctx.memory_mut(|m| m.surrender_focus(Id::unique(SEARCH_ID)));
            }
            if press(Key::Enter, Modifiers::NONE) || press(Key::ArrowDown, Modifiers::NONE) {
                ctx.memory_mut(|m| m.surrender_focus(Id::unique(SEARCH_ID)));
                if self.table.selected.is_none() {
                    self.move_selection(1);
                }
            }
            return;
        }
        if press(Key::Escape, Modifiers::NONE) {
            if self.theme_menu {
                self.theme_menu = false;
            } else if !self.filter.is_empty() {
                self.filter.clear();
                self.table.dirty = true;
            } else {
                self.table.selected = None;
            }
        }
        if press(Key::Slash, Modifiers::NONE) || press(Key::F, Modifiers::COMMAND) {
            self.table.focus_search = true;
        }
        if press(Key::Enter, Modifiers::NONE)
            && let Some(url) = self.selected_pkg().map(Pkg::page)
        {
            self.open(&url);
        }
        let page = ((self.table.view_h / views::packages::ROW_H) as isize - 1).max(1);
        for (k, step) in [
            (Key::ArrowDown, 1),
            (Key::ArrowUp, -1),
            (Key::PageDown, page),
            (Key::PageUp, -page),
            (Key::Home, isize::MIN / 2),
            (Key::End, isize::MAX / 2),
        ] {
            if press(k, Modifiers::NONE) {
                self.move_selection(step);
            }
        }
    }

    fn move_selection(&mut self, step: isize) {
        let Some(r) = &self.report else { return };
        let rows = &self.table.rows;
        if rows.is_empty() {
            return;
        }
        let cur = self.table.selected.as_ref().and_then(|n| rows.iter().position(|&i| &r.pkgs[i].name == n));
        let next = match cur {
            None => 0,
            Some(i) => (i as isize).saturating_add(step).clamp(0, rows.len() as isize - 1) as usize,
        };
        self.table.selected = Some(r.pkgs[rows[next]].name.clone());
        self.table.scroll_to_selected = true;
    }

    pub fn open(&mut self, url: &str) {
        if self.shot.is_some() {
            return;
        }
        if let Err(e) = upgrade::open_url(url) {
            self.toast(false, "Cannot open the page", &e);
        }
    }

    pub fn toast(&mut self, ok: bool, title: &str, detail: &str) {
        self.toast = Some(Toast { ok, title: title.into(), detail: detail.into(), at: Instant::now() });
    }

    pub fn copied(&mut self, ctx: &egui::Context, what: &str) {
        ctx.copy_text(what.to_string());
        self.toast(true, "Copied", what);
    }

    pub fn command(&self) -> &'static str {
        self.report.as_ref().map_or(check::Helper::detect(), |r| r.helper).command()
    }

    fn start_upgrade(&mut self, ctx: &egui::Context) {
        self.confirm = false;
        let cmd = self.command();
        let Some(term) = &self.terminal else {
            self.copied(ctx, cmd);
            return;
        };
        match upgrade::run(term, cmd, ctx.clone()) {
            Ok(rx) => {
                let name = term.name.clone();
                self.toast(true, &format!("Upgrade runs in {name}"), "Upkeep checks again when the window closes");
                self.run = Run::Upgrading { rx, terminal: name };
            }
            Err(e) => self.toast(false, "Cannot open a terminal", &e),
        }
    }

    fn theme_popup(&mut self, ctx: &egui::Context, t: &Theme) {
        let anchor = self.theme_button;
        if anchor == Rect::NOTHING {
            return;
        }
        let system = self.system_palette(ctx);
        let detected = self.system_palette.is_some();
        let current = self.settings.theme;
        let mut pick = None;
        let area = egui::Area::new(Id::unique("theme-menu"))
            .order(Order::Foreground)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(pos2(anchor.right(), anchor.bottom() + 8.0))
            .show(ctx, |ui| {
                parts::float_frame(t).inner_margin(Margin::same(6)).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let p = ui.painter().clone();
                    let (head, _) = ui.allocate_exact_size(vec2(300.0, 30.0), Sense::hover());
                    parts::text(&p, head.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, "Theme", W::SemiBold, 13.0, t.text);
                    let note = if detected {
                        format!("{}, from GTK", system.label())
                    } else {
                        format!("{} for {} mode", system.label(), if system.theme().dark { "dark" } else { "light" })
                    };
                    if theme_row(ui, t, &system.theme(), "System", &note, current == Choice::System).clicked() {
                        pick = Some(Choice::System);
                    }
                    let (sep, _) = ui.allocate_exact_size(vec2(300.0, 9.0), Sense::hover());
                    p.hline(sep.x_range().shrink(8.0), sep.center().y, Stroke::new(1.0, t.hl_med));
                    for palette in Palette::ALL {
                        let note = if palette.theme().dark { "Dark" } else { "Light" };
                        let on = current == Choice::Fixed(palette);
                        if theme_row(ui, t, &palette.theme(), palette.label(), note, on).clicked() {
                            pick = Some(Choice::Fixed(palette));
                        }
                    }
                });
            });
        if let Some(c) = pick {
            self.change(|s| s.theme = c);
        }
        let clicked_outside = ctx.input(|i| i.pointer.any_click())
            && ctx
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|pos| !area.response.rect.contains(pos) && !anchor.contains(pos));
        if clicked_outside {
            self.theme_menu = false;
        }
    }

    fn show_confirm(&mut self, ctx: &egui::Context, t: &Theme) {
        if !self.confirm {
            return;
        }
        let Some(r) = &self.report else {
            self.confirm = false;
            return;
        };
        let cmd = self.command();
        let n = r.pkgs.len();
        let title = format!("Upgrade {}?", crate::format::count(n, "package", "packages"));
        let attention: Vec<_> = r.notes.iter().filter(|x| x.level == Level::Attention).cloned().collect();
        let after: Vec<_> = r.notes.iter().filter(|x| x.level == Level::Caution && matches!(x.tag.as_str(), "reboot" | "log out" | "pacnew")).cloned().collect();
        let body = match &self.terminal {
            Some(term) => format!("Opens {} and runs the command below. Pacman lists every change and asks before it starts.", term.name),
            None => "No terminal found. Copy the command and run it in a terminal.".into(),
        };
        let (action, kind) = match (&self.terminal, attention.is_empty()) {
            (None, _) => ("Copy command", Btn::Primary),
            (Some(_), true) => ("Open terminal", Btn::Primary),
            (Some(_), false) => ("Upgrade anyway", Btn::Danger),
        };
        let mut run = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        let mut cancel = false;
        let modal = egui::Modal::new(Id::unique("confirm"))
            .backdrop_color(t.shade(110))
            .frame(parts::float_frame(t).fill(t.surface).corner_radius(12).inner_margin(Margin::same(20)).shadow(t.shadow()))
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.label(egui::RichText::new(title).font(theme::font(W::SemiBold, 16.0)).color(t.text));
                ui.label(egui::RichText::new(body).font(theme::font(W::Regular, 13.0)).color(t.subtle));
                ui.add_space(4.0);
                views::code_line(ui, t, cmd);
                if !attention.is_empty() {
                    ui.add_space(8.0);
                    views::note_box(ui, t, Level::Attention, "Read these first", &attention, 4);
                }
                if !after.is_empty() {
                    ui.add_space(4.0);
                    views::note_box(ui, t, Level::Caution, "After the upgrade", &after, 3);
                }
                ui.add_space(12.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if parts::button(ui, t, action, kind, Some(Icon::Terminal), Some("Enter")).clicked() {
                        run = true;
                    }
                    if parts::button(ui, t, "Cancel", Btn::Ghost, None, Some("Esc")).clicked() {
                        cancel = true;
                    }
                });
            });
        if modal.should_close() {
            cancel = true;
        }
        if run {
            self.start_upgrade(ctx);
        } else if cancel {
            self.confirm = false;
        }
    }

    fn show_toast(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(toast) = &self.toast else { return };
        let age = toast.at.elapsed().as_secs_f32();
        let life = if toast.ok { 3.0 } else { 6.0 };
        if age > life {
            self.toast = None;
            return;
        }
        if age < 0.12 || age > life - 0.3 {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let enter = 1.0 - (1.0 - (age / 0.12).clamp(0.0, 1.0)).powi(3);
        let alpha = ((life - age) / 0.3).clamp(0.0, 1.0) * enter;
        let lift = 8.0 * (1.0 - enter);
        egui::Area::new(Id::unique("toast"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0 + lift))
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_opacity(alpha);
                parts::float_frame(t).inner_margin(Margin { left: 14, right: 16, top: 10, bottom: 10 }).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let p = ui.painter().clone();
                        let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                        let (ic, c) = if toast.ok { (Icon::Check, t.foam) } else { (Icon::X, t.love) };
                        parts::icon(&p, r.center(), ic, 15.0, c);
                        ui.label(egui::RichText::new(&toast.title).font(theme::font(W::SemiBold, 13.0)).color(t.text));
                        ui.label(egui::RichText::new(&toast.detail).font(theme::font(W::Medium, 12.0)).color(t.subtle));
                    });
                });
            });
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        let ready = !self.checking();
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        if ready {
            shot.frames += 1;
        }
        if !shot.requested && shot.frames >= 8 {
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
        } else if shot.started.elapsed() > Duration::from_secs(300) {
            eprintln!("screenshot timed out");
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        raw_input.events.retain(|e| match e {
            Event::Key { key: Key::Tab, pressed, modifiers, .. } if modifiers.is_none() => {
                if *pressed {
                    self.tab_pressed = true;
                }
                false
            }
            _ => true,
        });
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let t = self.palette(&ctx).theme();
        if self.applied != Some(t) {
            let v = t.visuals();
            ctx.set_visuals_of(egui::Theme::Dark, v.clone());
            ctx.set_visuals_of(egui::Theme::Light, v);
            self.applied = Some(t);
        }
        self.poll(&ctx);
        self.keys(&ctx);

        Frame::NONE.fill(t.base).inner_margin(Margin { left: 24, right: 24, top: 18, bottom: 18 }).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            views::packages::show(ui, &t, self);
        });
        if self.theme_menu {
            self.theme_popup(&ctx, &t);
        }
        self.show_confirm(&ctx, &t);
        self.show_toast(&ctx, &t);
        self.screenshot(&ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
}

/// The palette when the desktop names no known theme: Rosé Pine in dark mode, Dawn in light mode.
fn fallback(ctx: &egui::Context) -> Palette {
    match ctx.system_theme() {
        Some(egui::Theme::Light) => Palette::RosePineDawn,
        _ => Palette::RosePine,
    }
}

fn theme_row(ui: &mut Ui, t: &Theme, swatch: &Theme, label: &str, note: &str, on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(300.0, 40.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    if on {
        p.rect_filled(rect, CornerRadius::same(6), Theme::tint(t.iris, 0.12));
    } else if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(6), t.hl_med.gamma_multiply(0.7));
    }
    let chip = Rect::from_min_size(pos2(rect.min.x + 10.0, rect.center().y - 11.0), vec2(40.0, 22.0));
    p.rect(chip, CornerRadius::same(6), swatch.base, Stroke::new(1.0, t.hl_med), StrokeKind::Inside);
    for (i, c) in [swatch.iris, swatch.foam, swatch.love].into_iter().enumerate() {
        p.circle_filled(pos2(chip.min.x + 10.0 + i as f32 * 10.0, chip.center().y), 3.5, c);
    }
    let x = chip.max.x + 12.0;
    let name_c = if on { t.iris } else { t.text };
    let r = parts::text(p, pos2(x, rect.center().y), Align2::LEFT_CENTER, label, W::SemiBold, 13.0, name_c);
    parts::text(p, pos2(r.max.x + 8.0, rect.center().y + 0.5), Align2::LEFT_CENTER, note, W::Medium, 11.0, t.muted);
    if on {
        parts::icon(p, pos2(rect.max.x - 16.0, rect.center().y), Icon::Check, 14.0, t.iris);
    }
    resp
}

fn hostname() -> String {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .unwrap_or_else(|| "localhost".into())
}

fn save_png(path: &std::path::Path, img: &ColorImage) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let [w, h] = img.size;
    let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&bytes).map_err(|e| e.to_string())
}
