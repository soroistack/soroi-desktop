use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, ColorImage, CornerRadius, CursorIcon, Event, Frame, Id, Key, Margin, Modifiers, Order, Rect,
    Sense, Stroke, StrokeKind, Ui, ViewportCommand, pos2, vec2,
};

use crate::procs::{self, Row, SortKey, View};
use crate::sampler::{self, Proc, Snapshot};
use crate::settings::Settings;
use crate::signal::{self, Sig};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{self, Choice, Palette, Theme, W};
use crate::views;

/// Samples kept for the history lines. At 1.5 s per sample this is 3 minutes.
pub const HISTORY: usize = 120;

#[derive(Default)]
pub struct Options {
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    pub select: Option<String>,
    pub filter: Option<String>,
    pub confirm: bool,
    pub theme_menu: bool,
    pub tree: bool,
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
                "--confirm" => o.confirm = true,
                "--theme-menu" => o.theme_menu = true,
                "--tree" => o.tree = true,
                "--demo" => o.demo = true,
                _ => return Err(format!("unknown argument {a}")),
            }
        }
        Ok(o)
    }
}

#[derive(Default)]
pub struct History {
    pub cpu: VecDeque<f32>,
}

fn push(q: &mut VecDeque<f32>, v: f32) {
    if q.len() == HISTORY {
        q.pop_front();
    }
    q.push_back(v);
}

impl History {
    fn add(&mut self, s: &Snapshot) {
        push(&mut self.cpu, s.cpu_total);
    }
}

pub fn frac(a: u64, b: u64) -> f32 {
    if b == 0 { 0.0 } else { a as f32 / b as f32 }
}

pub struct Confirm {
    pub pid: u32,
    pub name: String,
    pub sig: Sig,
}

struct Toast {
    ok: bool,
    title: String,
    detail: String,
    at: Instant,
}

struct Shot {
    path: PathBuf,
    samples: usize,
    need: usize,
    frames: usize,
    requested: bool,
    image: Arc<Mutex<Option<Arc<ColorImage>>>>,
    started: Instant,
}

/// Process table state that the views read and change.
pub struct Table {
    pub rows: Vec<Row>,
    pub dirty: bool,
    pub selected: Option<u32>,
    pub scroll_to_selected: bool,
    pub offset: f32,
    pub view_h: f32,
    pub focus_search: bool,
}

pub struct App {
    rx: Receiver<Snapshot>,
    pub snap: Option<Snapshot>,
    pub hist: History,
    pub settings: Settings,
    pub filter: String,
    pub table: Table,
    pub paused: bool,
    /// Screenshot mode stops taking samples once it has enough, without showing "Paused".
    frozen: bool,
    /// Our uid. The table shows our own user name brighter than others.
    pub me: u32,
    pub home: Option<String>,
    pub host: String,
    pub os: String,
    pub cpu_brand: String,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub theme_menu: bool,
    pub bug: soroi_desktop_report::BugDialog,
    /// Where the top bar drew the theme button this frame. The menu opens under it.
    pub theme_button: Rect,
    /// Tab arrives through `raw_input_hook`, before egui can use it to move the keyboard focus.
    tab_pressed: bool,
    pub confirm: Option<Confirm>,
    toast: Option<Toast>,
    shot: Option<Shot>,
    select_name: Option<String>,
}

pub const SEARCH_ID: &str = "lookout-search";

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        // Screenshots start from the defaults, so they never show this machine's saved choices.
        let mut settings = if opts.screenshot.is_some() { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        settings.tree |= opts.tree;
        // Demo data costs nothing to make, so demo screenshots fill the whole history first.
        let (interval, need) = match (opts.screenshot.is_some(), opts.demo) {
            (true, true) => (Duration::from_millis(15), HISTORY + 2),
            (true, false) => (Duration::from_millis(150), 16),
            _ => (sampler::INTERVAL, 0),
        };
        let me = signal::my_uid();
        let rx = sampler::spawn(cc.egui_ctx.clone(), interval, opts.demo.then_some(me));
        let shot = opts.screenshot.map(|path| Shot {
            path,
            samples: 0,
            need,
            frames: 0,
            requested: false,
            image: Arc::new(Mutex::new(None)),
            started: Instant::now(),
        });
        let (host, os, cpu_brand) = if opts.demo {
            (crate::demo::HOST.to_string(), crate::demo::OS.to_string(), crate::demo::CPU_BRAND.to_string())
        } else {
            (hostname(), os_name(), sysinfo_brand())
        };
        let confirm = opts.confirm.then(|| Confirm { pid: 0, name: String::new(), sig: Sig::Term });
        App {
            rx,
            snap: None,
            hist: History::default(),
            settings,
            filter: opts.filter.unwrap_or_default(),
            table: Table {
                rows: Vec::new(),
                dirty: true,
                selected: None,
                scroll_to_selected: false,
                offset: 0.0,
                view_h: 0.0,
                focus_search: false,
            },
            paused: false,
            frozen: false,
            me,
            home: dirs::home_dir().map(|h| h.to_string_lossy().into_owned()),
            host,
            os,
            cpu_brand,
            system_palette: theme::detect_system(),
            applied: None,
            theme_menu: opts.theme_menu,
            bug: Default::default(),
            theme_button: Rect::NOTHING,
            tab_pressed: false,
            confirm,
            toast: None,
            shot,
            select_name: opts.select.or(opts.confirm.then(String::new)),
        }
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

    pub fn view(&self) -> View {
        View {
            sort: self.settings.sort,
            desc: self.settings.desc,
            tree: self.settings.tree,
            filter: self.filter.clone(),
            me: self.me,
        }
    }

    pub fn proc(&self, pid: u32) -> Option<&Proc> {
        self.snap.as_ref()?.procs.iter().find(|p| p.pid == pid)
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

    pub fn ask(&mut self, sig: Sig) {
        let Some(pid) = self.table.selected else { return };
        let Some(p) = self.proc(pid) else { return };
        self.confirm = Some(Confirm { pid, name: p.name.clone(), sig });
    }

    fn take_samples(&mut self) {
        while let Ok(s) = self.rx.try_recv() {
            if let Some(p) = s.system_theme {
                self.system_palette = p;
            }
            if let Some(shot) = &mut self.shot {
                shot.samples += 1;
            }
            if self.paused || self.frozen {
                continue;
            }
            self.hist.add(&s);
            self.snap = Some(s);
            self.table.dirty = true;
        }
        if self.table.dirty {
            if let Some(s) = &self.snap {
                self.table.rows = procs::rows(&s.procs, &self.view());
            }
            self.table.dirty = false;
            self.select_by_name();
        }
    }

    /// `--select`: picks the busiest visible process whose name has the text.
    fn select_by_name(&mut self) {
        let Some(name) = &self.select_name else { return };
        let Some(s) = &self.snap else { return };
        if let Some(r) = self.table.rows.iter().find(|r| s.procs[r.idx].name.contains(name.as_str())) {
            let p = &s.procs[r.idx];
            self.table.selected = Some(p.pid);
            if let Some(c) = &mut self.confirm {
                c.pid = p.pid;
                c.name = p.name.clone();
            }
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.bug.is_open() {
            return;
        }
        if std::mem::take(&mut self.tab_pressed) && self.confirm.is_none() {
            self.change(|s| s.tree = !s.tree);
        }
        if self.confirm.is_some() {
            return;
        }
        let typing = ctx.memory(|m| m.has_focus(Id::unique(SEARCH_ID)));
        let press = |k: Key, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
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
        if press(Key::Space, Modifiers::NONE) {
            self.paused = !self.paused;
        }
        if press(Key::Slash, Modifiers::NONE) || press(Key::F, Modifiers::COMMAND) {
            self.table.focus_search = true;
        }
        if press(Key::F5, Modifiers::NONE) {
            self.change(|s| s.tree = !s.tree);
        }
        // Mac keyboards have no Delete key, so Backspace works too.
        if press(Key::Delete, Modifiers::SHIFT) || press(Key::Backspace, Modifiers::SHIFT) {
            self.ask(Sig::Kill);
        } else if press(Key::Delete, Modifiers::NONE) || press(Key::Backspace, Modifiers::NONE) || press(Key::F9, Modifiers::NONE) {
            self.ask(Sig::Term);
        }
        let page = ((self.table.view_h / views::processes::ROW_H) as isize - 1).max(1);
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
        let rows = &self.table.rows;
        if rows.is_empty() {
            return;
        }
        let Some(s) = &self.snap else { return };
        let cur = self.table.selected.and_then(|pid| rows.iter().position(|r| s.procs[r.idx].pid == pid));
        let next = match cur {
            None => 0,
            Some(i) => (i as isize).saturating_add(step).clamp(0, rows.len() as isize - 1) as usize,
        };
        self.table.selected = Some(s.procs[rows[next].idx].pid);
        self.table.scroll_to_selected = true;
    }

    fn run_confirmed(&mut self) {
        let Some(c) = self.confirm.take() else { return };
        let (ok, title, detail) = match signal::send(c.pid, c.sig) {
            Ok(()) => (true, format!("Sent {}", c.sig.name()), format!("{} {}", c.name, c.pid)),
            Err(e) => (false, format!("{} failed", c.sig.name()), format!("{} {}: {e}", c.name, c.pid)),
        };
        self.toast = Some(Toast { ok, title, detail, at: Instant::now() });
    }

    pub fn copied(&mut self, ctx: &egui::Context, what: &str) {
        ctx.copy_text(what.to_string());
        self.toast = Some(Toast { ok: true, title: "Copied".into(), detail: what.to_string(), at: Instant::now() });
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
        let mut crash = self.settings.crash_reports;
        let mut reports = soroi_desktop_report::Rows::default();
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
                    let (sep, _) = ui.allocate_exact_size(vec2(300.0, 9.0), Sense::hover());
                    p.hline(sep.x_range().shrink(8.0), sep.center().y, Stroke::new(1.0, t.hl_med));
                    reports = soroi_desktop_report::rows(ui, t, &mut crash, 300.0);
                });
            });
        if let Some(c) = pick {
            self.change(|s| s.theme = c);
        }
        if reports.toggled {
            self.change(|s| s.crash_reports = crash);
        }
        if reports.report {
            self.bug.open();
            self.theme_menu = false;
        }
        // A click outside the menu and its button closes it.
        let clicked_outside = ctx.input(|i| i.pointer.any_click())
            && ctx
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|pos| !area.response.rect.contains(pos) && !anchor.contains(pos));
        if clicked_outside {
            self.theme_menu = false;
        }
    }

    fn show_confirm(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(c) = &self.confirm else { return };
        let (title, body, kind, action) = match c.sig {
            Sig::Term => (
                format!("Terminate {}?", c.name),
                "Sends SIGTERM. The process can save its work and exit.",
                Btn::Primary,
                "Terminate",
            ),
            Sig::Kill => (
                format!("Kill {}?", c.name),
                "Sends SIGKILL. The process stops at once and loses unsaved work.",
                Btn::Danger,
                "Kill",
            ),
        };
        let pid = c.pid;
        let mut run = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        let mut cancel = false;
        let modal = egui::Modal::new(Id::unique("confirm"))
            .backdrop_color(t.shade(110))
            .frame(parts::float_frame(t).fill(t.surface).corner_radius(12).inner_margin(Margin::same(20)).shadow(t.shadow()))
            .show(ctx, |ui| {
                ui.set_width(theme::layout::dialog_width(ctx, 380.0));
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.label(egui::RichText::new(title).font(theme::font(W::SemiBold, 16.0)).color(t.text));
                ui.horizontal(|ui| {
                    let p = ui.painter().clone();
                    let (r, _) = ui.allocate_exact_size(vec2(0.0, 22.0), Sense::hover());
                    parts::tag(&p, t, r.left_center(), &format!("PID {pid}"), t.subtle, true);
                });
                ui.label(egui::RichText::new(body).font(theme::font(W::Regular, 13.0)).color(t.subtle));
                ui.add_space(12.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if parts::button(ui, t, action, kind, None, Some("Enter")).clicked() {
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
            self.run_confirmed();
        } else if cancel {
            self.confirm = None;
        }
    }

    fn show_toast(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(toast) = &self.toast else { return };
        let age = toast.at.elapsed().as_secs_f32();
        let life = if toast.ok { 2.5 } else { 5.0 };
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
        // The action bar sits at the bottom while a process is selected, so the toast goes above it.
        let bar = self.table.selected.is_some_and(|pid| self.proc(pid).is_some());
        let y = if bar { -84.0 } else { -24.0 };
        egui::Area::new(Id::unique("toast"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, y + lift))
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_opacity(alpha);
                ui.set_max_width(ctx.content_rect().width() - 24.0);
                parts::float_frame(t).inner_margin(Margin { left: 14, right: 16, top: 10, bottom: 10 }).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let p = ui.painter().clone();
                        let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                        let (ic, c) = if toast.ok { (Icon::Check, t.foam) } else { (Icon::X, t.love) };
                        parts::icon(&p, r.center(), ic, 15.0, c);
                        ui.label(egui::RichText::new(&toast.title).font(theme::font(W::SemiBold, 13.0)).color(t.text));
                        ui.add(egui::Label::new(egui::RichText::new(&toast.detail).font(theme::font(W::MonoMedium, 12.0)).color(t.subtle)).truncate());
                    });
                });
            });
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        shot.frames += 1;
        // Waits for enough samples to fill the charts.
        if !shot.requested && shot.samples >= shot.need && shot.frames >= 8 {
            self.frozen = true;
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
        } else if shot.started.elapsed() > Duration::from_secs(30) {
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
        crate::theme::window::title_bar(ui, &t, "Lookout");
        self.take_samples();
        self.keys(&ctx);

        Frame::NONE.fill(t.base).inner_margin(theme::layout::page_margin(ui)).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            views::processes::show(ui, &t, self);
        });
        views::processes::action_bar(&ctx, &t, self);
        if self.theme_menu {
            self.theme_popup(&ctx, &t);
        }
        self.bug.show(&ctx, &t);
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
    sysinfo::System::host_name().unwrap_or_else(|_| "localhost".into())
}

fn os_name() -> String {
    sysinfo::System::name().unwrap_or_default()
}

fn sysinfo_brand() -> String {
    let Ok(mut sys) = sysinfo::System::new() else { return String::new() };
    sys.refresh_cpu_list(sysinfo::CpuRefreshKind::nothing());
    sys.cpus().first().map(|c| c.brand().trim().to_string()).unwrap_or_default()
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
