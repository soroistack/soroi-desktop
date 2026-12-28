use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, ColorImage, Id, Key as K, Margin, Modifiers, Order, Rect, Sense, Ui, ViewportCommand, vec2};

use crate::actions::{self, Job, Outcome};
use crate::demo;
use crate::model::{Config, Profile};
use crate::poller::{self, Cmd, Snapshot};
use crate::settings::Settings;
use crate::theme::parts::{self, Icon};
use crate::theme::{self, Choice, Palette, Theme, W};
use crate::views;

const KEEP_AWAKE: &str = "Switching keep awake";

#[derive(Default)]
pub struct Options {
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    pub theme_menu: bool,
    /// Screenshots: make a few draft changes so the apply bar shows.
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
                "--theme-menu" => o.theme_menu = true,
                "--edit" => o.edit = true,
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
    demo: Option<demo::Shared>,
    pub snap: Option<Snapshot>,
    /// What the user set up. Apply sends the parts that differ from `snap.config`.
    pub draft: Config,
    pub busy: Option<&'static str>,
    pub settings: Settings,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub theme_menu: bool,
    pub bug: soroi_desktop_report::BugDialog,
    pub theme_button: Rect,
    toast: Option<Toast>,
    shot: Option<Shot>,
    /// The next snapshot replaces the draft, even when it has changes.
    sync_next: bool,
    edit: bool,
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
        let shot = opts.screenshot.map(|path| Shot { path, samples: 0, frames: 0, requested: false, image: Arc::new(Mutex::new(None)), started: Instant::now() });
        App {
            rx,
            cmd,
            out_tx,
            out_rx,
            demo,
            snap: None,
            draft: Config::default(),
            busy: None,
            settings,
            system_palette: theme::detect_system(),
            applied: None,
            theme_menu: opts.theme_menu,
            bug: Default::default(),
            theme_button: Rect::NOTHING,
            toast: None,
            shot,
            sync_next: false,
            edit: opts.edit,
        }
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

    pub fn live(&self) -> Option<&Config> {
        self.snap.as_ref().map(|s| &s.config)
    }

    pub fn dirty(&self) -> bool {
        self.live().is_some_and(|l| *l != self.draft)
    }

    pub fn changes(&self) -> usize {
        self.live().map_or(0, |l| self.draft.changes(l))
    }

    /// True when Apply needs the password prompt.
    pub fn needs_root(&self) -> bool {
        self.live().is_some_and(|l| self.draft.system_differs(l))
    }

    pub fn reset(&mut self) {
        if let Some(l) = self.live() {
            self.draft = l.clone();
        }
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
        let Some(s) = &self.snap else { return };
        let job = Job::Apply {
            draft: Box::new(self.draft.clone()),
            live: Box::new(s.config.clone()),
            battery: s.battery.as_ref().filter(|b| b.range.is_some()).map(|b| b.name.clone()),
            tlp: s.tlp.installed,
        };
        self.run(ctx, job, "Applying");
    }

    pub fn switch_now(&mut self, ctx: &egui::Context, p: Profile) {
        if self.busy.is_none() {
            self.run(ctx, Job::Now(p), "Switching");
        }
    }

    pub fn full_charge(&mut self, ctx: &egui::Context) {
        let Some(b) = self.snap.as_ref().and_then(|s| s.battery.as_ref()).map(|b| b.name.clone()) else { return };
        if self.busy.is_none() {
            self.run(ctx, Job::FullCharge(b), "Switching");
        }
    }

    /// Works at once, without Apply. A draft with changes stays.
    pub fn keep_awake(&mut self, ctx: &egui::Context, on: bool) {
        if self.busy.is_none() {
            self.run(ctx, Job::KeepAwake(on), KEEP_AWAKE);
        }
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
            if !keep_draft {
                self.reset();
            }
            self.sync_next = false;
        }
        if self.edit && self.snap.is_some() {
            self.edit = false;
            use crate::model::{Source, Step, step_preset};
            let secs = self.draft.idle.get(Step::Suspend, Source::Plugged);
            self.draft.idle.set(Step::Suspend, Source::Plugged, step_preset(secs, -1));
            self.draft.lid.plugged = "lock".into();
        }
    }

    fn take_outcomes(&mut self, ctx: &egui::Context) {
        while let Ok(o) = self.out_rx.try_recv() {
            let keeps_draft = self.busy.take() == Some(KEEP_AWAKE);
            if o.ok && !keeps_draft {
                self.sync_next = true;
            }
            self.refresh();
            self.toast = Some(Toast { ok: o.ok, title: o.title, detail: o.detail, at: Instant::now() });
            ctx.request_repaint();
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.bug.is_open() {
            return;
        }
        let press = |k: K, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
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
    }

    fn show_toast(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(toast) = &self.toast else { return };
        let age = toast.at.elapsed().as_secs_f32();
        let life = if toast.ok { 3.5 } else { 8.0 };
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
        egui::Area::new(Id::unique("toast")).order(Order::Tooltip).anchor(Align2::CENTER_TOP, vec2(0.0, 72.0 - lift)).interactable(false).show(ctx, |ui| {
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
        crate::theme::window::title_bar(ui, &t, "Standby");
        self.take_snapshots();
        self.take_outcomes(&ctx);
        self.keys(&ctx);
        if self.busy.is_some() {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        egui::Frame::NONE.fill(t.base).inner_margin(Margin { bottom: 0, ..theme::layout::page_margin(ui) }).show(ui, |ui| {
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
