use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, ColorImage, Id, Key as K, Margin, Modifiers, Order, Rect, Sense, Ui, ViewportCommand, vec2};
use soroi_desktop_brightness::{self as brightness, Control};

use crate::actions::{self, Job, Kind, Outcome};
use crate::demo;
use crate::hypr::model::Monitor;
use crate::hypr::sidecar::Remembered;
use crate::layout::{self, Setup};
use crate::poller::{self, Cmd, Snapshot};
use crate::screens::{self, Caps};
use crate::settings::Settings;
use crate::theme::parts::{self, Icon};
use crate::theme::{self, Choice, Palette, Theme, W};
use crate::views;

/// Seconds before an applied layout goes back by itself, in case a screen went dark.
pub const CONFIRM_SECS: u64 = 15;

#[derive(Default)]
pub struct Options {
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    pub select: Option<String>,
    pub modal: Option<String>,
    pub theme_menu: bool,
    pub edit: bool,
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
                "--modal" => o.modal = Some(value()?),
                "--theme-menu" => o.theme_menu = true,
                "--edit" => o.edit = true,
                "--demo" => o.demo = true,
                _ => return Err(format!("unknown argument {a}")),
            }
        }
        Ok(o)
    }
}

/// An applied layout that waits for Keep. Revert sends `before`.
pub struct Confirm {
    pub before: Vec<(String, Setup)>,
    pub until: Instant,
}

/// A screen the pointer drags in the arrangement, in logical pixels.
#[derive(Clone, Debug)]
pub struct Drag {
    pub name: String,
    pub grab: (f32, f32),
    pub at: (i32, i32),
    pub snap: (i32, i32),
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
    frames: usize,
    requested: bool,
    image: Arc<Mutex<Option<Arc<ColorImage>>>>,
    started: Instant,
}

pub struct App {
    rx: Receiver<Snapshot>,
    cmd: Sender<Cmd>,
    out_tx: Sender<Outcome>,
    out_rx: Receiver<Outcome>,
    pub demo: Option<demo::Shared>,
    pub snap: Option<Snapshot>,
    /// What the user set up, in the live monitor order. Apply sends it.
    pub draft: Vec<(String, Setup)>,
    pub selected: Option<String>,
    pub busy: Option<&'static str>,
    pub confirm: Option<Confirm>,
    pub drag: Option<Drag>,
    pub settings: Settings,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub theme_menu: bool,
    pub bug: soroi_desktop_report::BugDialog,
    pub theme_button: Rect,
    toast: Option<Toast>,
    shot: Option<Shot>,
    /// Before an apply: the layout Revert goes back to.
    pending_before: Option<Vec<(String, Setup)>>,
    /// The next snapshot replaces the draft, even when it has changes.
    sync_next: bool,
    open_modal: Option<String>,
    select_name: Option<String>,
    edit: bool,
    light_tx: Sender<(String, Control, u32)>,
    /// Brightness the user just set. It wins over the snapshot until the screen reports it back.
    light_local: Vec<(String, u32, Instant)>,
}

/// Sends brightness changes one after another. A slider drag makes many; only the newest per screen runs.
fn spawn_light(cmd: Sender<Cmd>, demo: Option<demo::Shared>) -> Sender<(String, Control, u32)> {
    let (tx, rx) = mpsc::channel::<(String, Control, u32)>();
    std::thread::spawn(move || {
        while let Ok(first) = rx.recv() {
            let mut latest = vec![first];
            std::thread::sleep(Duration::from_millis(60));
            while let Ok(next) = rx.try_recv() {
                latest.retain(|(n, _, _)| *n != next.0);
                latest.push(next);
            }
            for (name, control, percent) in latest {
                match &demo {
                    Some(d) => demo::set_brightness(&mut d.lock().unwrap_or_else(|e| e.into_inner()), &name, percent),
                    None => {
                        let _ = brightness::set(&control, percent);
                    }
                }
            }
            let _ = cmd.send(Cmd::Light);
        }
    });
    tx
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        let mut settings = if opts.screenshot.is_some() { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let demo = opts.demo.then(demo::shared);
        let (rx, cmd) = poller::spawn(cc.egui_ctx.clone(), demo.clone());
        let (out_tx, out_rx) = mpsc::channel();
        let light_tx = spawn_light(cmd.clone(), demo.clone());
        let shot = opts.screenshot.map(|path| Shot {
            path,
            samples: 0,
            frames: 0,
            requested: false,
            image: Arc::new(Mutex::new(None)),
            started: Instant::now(),
        });
        App {
            rx,
            cmd,
            out_tx,
            out_rx,
            demo,
            snap: None,
            draft: Vec::new(),
            selected: None,
            busy: None,
            confirm: None,
            drag: None,
            settings,
            system_palette: theme::detect_system(),
            applied: None,
            theme_menu: opts.theme_menu,
            bug: Default::default(),
            theme_button: Rect::NOTHING,
            toast: None,
            shot,
            pending_before: None,
            sync_next: false,
            open_modal: opts.modal,
            select_name: opts.select,
            edit: opts.edit,
            light_tx,
            light_local: Vec::new(),
        }
    }

    pub fn caps(&self) -> Caps {
        if self.demo.is_some() { Caps { scale: true, rotate: true, mirror: true } } else { screens::current().caps() }
    }

    pub fn brightness(&self, name: &str) -> Option<brightness::State> {
        let snap = self.snap.as_ref()?.brightness.iter().find(|(n, _)| n == name).map(|(_, s)| s.clone())?;
        let local = self.light_local.iter().find(|(n, _, at)| n == name && at.elapsed() < Duration::from_secs(4));
        Some(match (snap, local) {
            (brightness::State::Ready { control, .. }, Some((_, p, _))) => brightness::State::Ready { control, percent: *p },
            (s, _) => s,
        })
    }

    pub fn set_brightness(&mut self, name: &str, control: Control, percent: u32) {
        self.light_local.retain(|(n, _, _)| n != name);
        self.light_local.push((name.to_string(), percent, Instant::now()));
        let _ = self.light_tx.send((name.to_string(), control, percent));
    }

    pub fn palette(&self, ctx: &egui::Context) -> Palette {
        match self.settings.theme {
            Choice::Fixed(p) => p,
            Choice::System => self.system_palette(ctx),
        }
    }

    pub fn system_palette(&self, ctx: &egui::Context) -> Palette {
        self.system_palette.unwrap_or_else(|| match ctx.system_theme() {
            Some(egui::Theme::Light) => Palette::RosePineDawn,
            _ => Palette::RosePine,
        })
    }

    pub fn system_detected(&self) -> bool {
        self.system_palette.is_some()
    }

    pub fn set_theme(&mut self, c: Choice) {
        self.settings.theme = c;
        self.settings.save();
    }

    pub fn set_crash_reports(&mut self, on: bool) {
        self.settings.crash_reports = on;
        self.settings.save();
    }

    pub fn monitors(&self) -> &[Monitor] {
        self.snap.as_ref().map_or(&[], |s| &s.monitors)
    }

    pub fn monitor(&self, name: &str) -> Option<&Monitor> {
        self.monitors().iter().find(|m| m.name == name)
    }

    pub fn setup(&self, name: &str) -> Option<&Setup> {
        self.draft.iter().find(|(n, _)| n == name).map(|(_, s)| s)
    }

    fn live_setups(&self) -> Vec<(String, Setup)> {
        self.monitors().iter().map(|m| (m.name.clone(), Setup::of(m))).collect()
    }

    /// True when the draft differs from what Hyprland shows now.
    pub fn dirty(&self) -> bool {
        self.draft.iter().any(|(n, s)| self.monitor(n).is_some_and(|m| !s.same(&Setup::of(m))))
    }

    pub fn changed(&self, name: &str) -> bool {
        self.setup(name).zip(self.monitor(name)).is_some_and(|(s, m)| !s.same(&Setup::of(m)))
    }

    pub fn placed_count(&self) -> usize {
        self.draft.iter().filter(|(_, s)| s.placed()).count()
    }

    /// Changes one screen's setup and keeps the layout whole.
    pub fn change(&mut self, name: &str, f: impl FnOnce(&mut Setup)) {
        let Some(i) = self.draft.iter().position(|(n, _)| n == name) else { return };
        let was = self.draft[i].1.placed();
        f(&mut self.draft[i].1);
        let now = self.draft[i].1.placed();
        // A screen others mirror cannot mirror or turn off, or they would show nothing.
        if !now {
            for (_, s) in self.draft.iter_mut() {
                if s.mirror.as_deref() == Some(name) {
                    s.mirror = None;
                }
            }
        }
        if !was && now {
            layout::place_at_end(&mut self.draft, name);
        } else {
            layout::settle(&mut self.draft);
        }
    }

    pub fn toggle_on(&mut self, name: &str) {
        let Some(s) = self.setup(name).cloned() else { return };
        if s.placed() && self.placed_count() <= 1 {
            self.fail("One screen must stay on", "Turn another screen on first.");
            return;
        }
        let best = self.monitor(name).map(Monitor::best_mode);
        self.change(name, |s| {
            s.on = !s.on;
            if s.on && s.mode.w == 0 {
                s.mode = best.unwrap_or(s.mode);
            }
        });
    }

    pub fn reorder(&mut self, name: &str, dir: i32) {
        layout::reorder(&mut self.draft, name, dir);
    }

    /// Screen names in the order the arrows walk: left to right, then the rest.
    pub fn order(&self) -> Vec<String> {
        let mut out = layout::row_order(&self.draft);
        for (n, _) in &self.draft {
            if !out.contains(n) {
                out.push(n.clone());
            }
        }
        out
    }

    pub fn reset(&mut self) {
        self.draft = self.live_setups();
        self.drag = None;
    }

    pub fn refresh(&self) {
        let _ = self.cmd.send(Cmd::Refresh);
    }

    fn run(&mut self, ctx: &egui::Context, job: Job, label: &'static str) {
        self.busy = Some(label);
        actions::spawn(ctx.clone(), self.out_tx.clone(), job, self.demo.clone());
    }

    pub fn apply(&mut self, ctx: &egui::Context) {
        if self.busy.is_some() || !self.dirty() {
            return;
        }
        if self.placed_count() == 0 {
            self.fail("Nothing to show on", "Turn at least one screen on.");
            return;
        }
        self.pending_before = Some(self.live_setups());
        let setups = self.draft.clone();
        self.run(ctx, Job::Apply { setups, revert: false }, "Applying");
    }

    pub fn keep(&mut self, ctx: &egui::Context) {
        if self.busy.is_some() || self.confirm.take().is_none() {
            return;
        }
        self.run(ctx, Job::Save, "Saving");
    }

    pub fn revert(&mut self, ctx: &egui::Context) {
        if self.busy.is_some() {
            return;
        }
        if let Some(c) = self.confirm.take() {
            self.run(ctx, Job::Apply { setups: c.before, revert: true }, "Reverting");
        }
    }

    pub fn forget(&mut self, ctx: &egui::Context, r: &Remembered) {
        if self.busy.is_none() {
            self.run(ctx, Job::Forget { file: r.file, output: r.output.clone() }, "Saving");
        }
    }

    pub fn fail(&mut self, title: &str, detail: &str) {
        self.toast = Some(Toast { ok: false, title: title.into(), detail: detail.into(), at: Instant::now() });
    }

    fn take_snapshots(&mut self) {
        while let Ok(s) = self.rx.try_recv() {
            if let Some(p) = s.system_theme {
                self.system_palette = p;
            }
            if let Some(shot) = &mut self.shot {
                shot.samples += 1;
            }
            let keep_draft = self.dirty() && !self.sync_next;
            self.snap = Some(s);
            if keep_draft {
                self.merge();
            } else {
                self.reset();
            }
            self.sync_next = false;
        }
        let names: Vec<String> = self.draft.iter().map(|(n, _)| n.clone()).collect();
        if let Some(want) = self.select_name.take() {
            self.selected = self.monitors().iter().find(|m| m.name == want || m.label().contains(&want)).map(|m| m.name.clone());
        }
        if self.selected.as_ref().is_none_or(|s| !names.contains(s)) {
            let focused = self.monitors().iter().find(|m| m.focused && !m.disabled).map(|m| m.name.clone());
            self.selected = focused.or_else(|| self.order().first().cloned());
        }
        if self.snap.is_some() {
            if self.edit {
                self.edit = false;
                if let Some(m) = self.monitors().iter().find(|m| m.disabled).map(|m| m.name.clone()) {
                    self.toggle_on(&m);
                    self.selected = Some(m);
                }
            }
            if let Some(m) = self.open_modal.take()
                && m == "confirm"
            {
                self.confirm = Some(Confirm { before: self.live_setups(), until: Instant::now() + Duration::from_secs(CONFIRM_SECS) });
            }
        }
    }

    /// Keeps the user's changes when a screen comes or goes.
    fn merge(&mut self) {
        let live = self.live_setups();
        let before = self.draft.len();
        self.draft.retain(|(n, _)| live.iter().any(|(m, _)| m == n));
        let mut changed = self.draft.len() != before;
        let mut next = Vec::with_capacity(live.len());
        for (n, s) in live {
            match self.draft.iter().find(|(m, _)| *m == n) {
                Some(d) => next.push(d.clone()),
                None => {
                    changed = true;
                    next.push((n, s));
                }
            }
        }
        self.draft = next;
        if changed {
            layout::settle(&mut self.draft);
        }
    }

    fn take_outcomes(&mut self, ctx: &egui::Context) {
        while let Ok(o) = self.out_rx.try_recv() {
            self.busy = None;
            self.refresh();
            match o.kind {
                Kind::Applied => {
                    self.sync_next = true;
                    if let Some(before) = self.pending_before.take() {
                        self.confirm = Some(Confirm { before, until: Instant::now() + Duration::from_secs(CONFIRM_SECS) });
                    }
                }
                Kind::Reverted => {
                    self.sync_next = true;
                    if o.ok {
                        self.toast = Some(Toast { ok: true, title: "Reverted".into(), detail: "The old layout is back".into(), at: Instant::now() });
                        continue;
                    }
                }
                Kind::Saved | Kind::Forgot => {}
            }
            if o.title.is_empty() {
                continue;
            }
            self.toast = Some(Toast { ok: o.ok, title: o.title, detail: o.detail, at: Instant::now() });
            ctx.request_repaint();
        }
    }

    fn tick_confirm(&mut self, ctx: &egui::Context) {
        let Some(c) = &self.confirm else { return };
        if Instant::now() >= c.until && self.shot.is_none() {
            self.revert(ctx);
        } else {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.bug.is_open() {
            return;
        }
        let press = |k: K, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        if self.confirm.is_some() {
            if press(K::Enter, Modifiers::NONE) {
                self.keep(ctx);
            }
            if press(K::Escape, Modifiers::NONE) {
                self.revert(ctx);
            }
            return;
        }
        if press(K::Escape, Modifiers::NONE) {
            if self.theme_menu {
                self.theme_menu = false;
            } else {
                self.reset();
            }
        }
        if press(K::R, Modifiers::NONE) || press(K::F5, Modifiers::NONE) {
            self.refresh();
        }
        if press(K::Enter, Modifiers::NONE) || press(K::Enter, Modifiers::COMMAND) {
            self.apply(ctx);
        }
        let Some(sel) = self.selected.clone() else { return };
        if press(K::D, Modifiers::COMMAND) {
            self.toggle_on(&sel);
        }
        for (k, dir) in [(K::ArrowLeft, -1), (K::ArrowRight, 1)] {
            if press(k, Modifiers::COMMAND) {
                self.reorder(&sel, dir);
            }
        }
        for (k, step) in [(K::ArrowLeft, -1), (K::ArrowRight, 1), (K::ArrowUp, -1), (K::ArrowDown, 1)] {
            if press(k, Modifiers::NONE) {
                let order = self.order();
                if let Some(i) = order.iter().position(|n| *n == sel) {
                    let j = (i as i32 + step).clamp(0, order.len() as i32 - 1) as usize;
                    self.selected = Some(order[j].clone());
                }
            }
        }
    }

    fn show_toast(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(toast) = &self.toast else { return };
        let age = toast.at.elapsed().as_secs_f32();
        let life = if toast.ok { 3.0 } else { 7.0 };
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
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_TOP, vec2(0.0, 72.0 - lift))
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
                        if !toast.detail.is_empty() {
                            let detail = egui::RichText::new(&toast.detail).font(theme::font(W::Medium, 12.0)).color(t.subtle);
                            ui.add(egui::Label::new(detail).truncate());
                        }
                    });
                });
            });
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        shot.frames += 1;
        if !shot.requested && shot.samples >= 1 && shot.frames >= 24 {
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
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let t = self.palette(&ctx).theme();
        if self.applied != Some(t) {
            let v = t.visuals();
            ctx.set_visuals_of(egui::Theme::Dark, v.clone());
            ctx.set_visuals_of(egui::Theme::Light, v);
            self.applied = Some(t);
        }
        theme::window::title_bar(ui, &t, "Lineup");
        self.take_snapshots();
        self.take_outcomes(&ctx);
        self.keys(&ctx);
        self.tick_confirm(&ctx);
        if self.busy.is_some() {
            ctx.request_repaint_after(Duration::from_millis(16));
        }

        egui::Frame::NONE.fill(t.base).inner_margin(theme::layout::page_margin(ui)).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            views::show(ui, &t, self);
        });
        views::bar::show(&ctx, &t, self);
        if self.theme_menu {
            views::theme_menu::show(&ctx, &t, self);
        }
        self.bug.show(&ctx, &t);
        self.show_toast(&ctx, &t);
        self.screenshot(&ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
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
