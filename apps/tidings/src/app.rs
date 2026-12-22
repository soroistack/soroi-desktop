use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, ColorImage, Id, Key as K, Margin, Modifiers, Order, Rect, Sense, Ui, ViewportCommand, vec2,
};

use crate::actions::{self, Action, Outcome};
use crate::model::{Note, Rule, Snapshot};
use crate::poller::{self, Cmd};
use crate::settings::Settings;
use crate::theme::parts::{self, Icon};
use crate::theme::{self, Choice, Palette, Theme, W};
use crate::views;

/// "Clear all" asks for a second click within this time.
const ARM_FOR: Duration = Duration::from_secs(4);

#[derive(Default)]
pub struct Options {
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    pub filter: Option<String>,
    pub app: Option<String>,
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
                "--filter" => o.filter = Some(value()?),
                "--app" => o.app = Some(value()?),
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
    pub snap: Option<Snapshot>,
    pub settings: Settings,
    pub filter: String,
    /// Shows only this app's notes.
    pub app_filter: Option<String>,
    pub selected: Option<String>,
    pub scroll_to_selected: bool,
    pub focus_search: bool,
    /// Actions that run now.
    pub busy: usize,
    /// Deleted notes stay hidden until the next read no longer has them.
    hidden: HashSet<String>,
    /// The switch shows the new state at once. The next read confirms it.
    pub paused_wish: Option<bool>,
    pub clear_armed: Option<Instant>,
    pub demo: bool,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub theme_menu: bool,
    pub bug: soroi_desktop_report::BugDialog,
    pub theme_button: Rect,
    toast: Option<Toast>,
    shot: Option<Shot>,
}

pub const SEARCH_ID: &str = "tidings-search";

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        let mut settings = if opts.screenshot.is_some() { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let tick = if opts.screenshot.is_some() && opts.demo { Duration::from_millis(50) } else { poller::TICK };
        let (rx, cmd) = poller::spawn(cc.egui_ctx.clone(), tick, opts.demo);
        let (out_tx, out_rx) = mpsc::channel();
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
            snap: None,
            settings,
            filter: opts.filter.unwrap_or_default(),
            app_filter: opts.app,
            selected: None,
            scroll_to_selected: false,
            focus_search: false,
            busy: 0,
            hidden: HashSet::new(),
            paused_wish: None,
            clear_armed: None,
            demo: opts.demo,
            system_palette: theme::detect_system(),
            applied: None,
            theme_menu: opts.theme_menu,
            bug: Default::default(),
            theme_button: Rect::NOTHING,
            toast: None,
            shot,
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

    /// Popups and do not disturb need the daemon.
    pub fn daemon_runs(&self) -> bool {
        self.snap.as_ref().is_some_and(|s| s.daemon.running)
    }

    pub fn paused(&self) -> bool {
        self.paused_wish.unwrap_or_else(|| self.snap.as_ref().is_some_and(|s| s.daemon.paused))
    }

    /// Notes that match the app filter and every word of the text filter, newest first.
    pub fn visible(&self) -> Vec<&Note> {
        let Some(s) = &self.snap else {
            return Vec::new();
        };
        let f = self.filter.trim().to_lowercase();
        let words: Vec<&str> = f.split_whitespace().collect();
        s.notes
            .iter()
            .filter(|n| !self.hidden.contains(&n.key))
            .filter(|n| self.app_filter.as_ref().is_none_or(|a| &n.app == a))
            .filter(|n| {
                if words.is_empty() {
                    return true;
                }
                let text = n.search_text();
                words.iter().all(|w| text.contains(w))
            })
            .collect()
    }

    pub fn selected_note(&self) -> Option<&Note> {
        let key = self.selected.as_ref()?;
        self.visible().into_iter().find(|n| &n.key == key)
    }

    pub fn rule(&self, app: &str) -> Rule {
        self.snap.as_ref().map_or(Rule::Show, |s| s.rule(app))
    }

    pub fn act(&mut self, ctx: &egui::Context, action: Action) {
        match &action {
            Action::SetPaused(on) => self.paused_wish = Some(*on),
            Action::Delete { notes, .. } => {
                let next = self.next_after(notes);
                self.hidden.extend(notes.iter().map(|n| n.key.clone()));
                self.selected = next;
            }
            _ => {}
        }
        self.busy += 1;
        actions::spawn(ctx.clone(), self.out_tx.clone(), action, self.demo);
    }

    /// The row that takes the selection when these notes go: the one below, else the one above.
    fn next_after(&self, gone: &[Note]) -> Option<String> {
        let keys: HashSet<&str> = gone.iter().map(|n| n.key.as_str()).collect();
        let rows = self.visible();
        let cur = self.selected.as_ref().and_then(|k| rows.iter().position(|n| &n.key == k))?;
        if !keys.contains(rows[cur].key.as_str()) {
            return self.selected.clone();
        }
        let below = rows[cur..].iter().find(|n| !keys.contains(n.key.as_str()));
        let above = rows[..cur].iter().rev().find(|n| !keys.contains(n.key.as_str()));
        below.or(above).map(|n| n.key.clone())
    }

    pub fn delete_selected(&mut self, ctx: &egui::Context) {
        if let Some(n) = self.selected_note().cloned() {
            self.act(ctx, Action::Delete { what: n.summary.clone(), notes: vec![n] });
        }
    }

    pub fn delete_app(&mut self, ctx: &egui::Context, app: &str) {
        let notes: Vec<Note> =
            self.snap.as_ref().map(|s| s.notes.iter().filter(|n| n.app == app).cloned().collect()).unwrap_or_default();
        if notes.is_empty() {
            return;
        }
        let what = format!("{} from {app}", count(notes.len(), "notification"));
        if self.app_filter.as_deref() == Some(app) {
            self.app_filter = None;
        }
        self.act(ctx, Action::Delete { notes, what });
    }

    pub fn show_again(&mut self, ctx: &egui::Context) {
        if let Some(n) = self.selected_note().filter(|_| self.daemon_runs()).cloned() {
            self.act(ctx, Action::ShowAgain { key: n.key, summary: n.summary });
        }
    }

    /// The first click arms the button. A second click soon after clears everything.
    pub fn clear_all(&mut self, ctx: &egui::Context) {
        if self.clear_armed.is_some_and(|at| at.elapsed() < ARM_FOR) {
            self.clear_armed = None;
            if let Some(s) = &self.snap {
                self.hidden.extend(s.notes.iter().map(|n| n.key.clone()));
            }
            self.selected = None;
            self.act(ctx, Action::ClearAll);
        } else {
            self.clear_armed = Some(Instant::now());
        }
    }

    pub fn clear_is_armed(&self) -> bool {
        self.clear_armed.is_some_and(|at| at.elapsed() < ARM_FOR)
    }

    pub fn refresh(&self) {
        let _ = self.cmd.send(Cmd::Refresh);
    }

    pub fn copy_selected(&mut self, ctx: &egui::Context) {
        if let Some(n) = self.selected_note().cloned() {
            ctx.copy_text(n.text());
            self.toast_ok("Copied", &n.summary);
        }
    }

    pub fn copied(&mut self, ctx: &egui::Context, what: &str) {
        ctx.copy_text(what.to_string());
        self.toast_ok("Copied", what);
    }

    pub fn toast_ok(&mut self, title: &str, detail: &str) {
        self.toast = Some(Toast { ok: true, title: title.into(), detail: detail.into(), at: Instant::now() });
    }

    fn take_samples(&mut self) {
        let mut changed = false;
        while let Ok(mut s) = self.rx.try_recv() {
            if let Some(p) = s.system_theme.take() {
                self.system_palette = p;
            }
            if let Some(shot) = &mut self.shot {
                shot.samples += 1;
                if shot.requested {
                    continue;
                }
            }
            self.snap = Some(s);
            changed = true;
        }
        if !changed {
            return;
        }
        let Some(s) = &self.snap else { return };
        if self.busy == 0 {
            self.paused_wish = None;
            let keys: HashSet<&str> = s.notes.iter().map(|n| n.key.as_str()).collect();
            self.hidden.retain(|k| keys.contains(k.as_str()));
        }
        if self.app_filter.as_ref().is_some_and(|a| !s.apps().iter().any(|r| &r.name == a)) {
            self.app_filter = None;
        }
        let rows = self.visible();
        if self.selected.as_ref().is_none_or(|k| !rows.iter().any(|n| &n.key == k)) {
            self.selected = rows.first().map(|n| n.key.clone());
        }
    }

    fn take_outcomes(&mut self, ctx: &egui::Context) {
        while let Ok(o) = self.out_rx.try_recv() {
            self.busy = self.busy.saturating_sub(1);
            self.refresh();
            if !o.ok {
                // A failed delete brings its notes back.
                self.hidden.clear();
                self.paused_wish = None;
            }
            self.hidden.extend(o.removed);
            self.toast = Some(Toast { ok: o.ok, title: o.title, detail: o.detail, at: Instant::now() });
            ctx.request_repaint();
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.bug.is_open() {
            return;
        }
        let press = |k: K, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        let search = Id::unique(SEARCH_ID);
        if ctx.memory(|m| m.has_focus(search)) {
            if press(K::Escape, Modifiers::NONE) {
                self.filter.clear();
                ctx.memory_mut(|m| m.surrender_focus(search));
            }
            if press(K::Enter, Modifiers::NONE) || press(K::ArrowDown, Modifiers::NONE) {
                ctx.memory_mut(|m| m.surrender_focus(search));
                if let Some(n) = self.visible().first() {
                    self.selected = Some(n.key.clone());
                }
            }
            return;
        }
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        if press(K::Escape, Modifiers::NONE) {
            if self.theme_menu {
                self.theme_menu = false;
            } else if !self.filter.is_empty() {
                self.filter.clear();
            } else {
                self.app_filter = None;
            }
        }
        if press(K::Slash, Modifiers::NONE) || press(K::F, Modifiers::COMMAND) {
            self.focus_search = true;
        }
        if press(K::R, Modifiers::NONE) || press(K::F5, Modifiers::NONE) {
            self.refresh();
        }
        if press(K::D, Modifiers::NONE) && self.daemon_runs() {
            let on = !self.paused();
            self.act(ctx, Action::SetPaused(on));
        }
        let copy = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
        if copy || press(K::C, Modifiers::COMMAND) {
            self.copy_selected(ctx);
        }
        if press(K::Enter, Modifiers::NONE) {
            self.show_again(ctx);
        }
        if press(K::Delete, Modifiers::NONE) || press(K::Backspace, Modifiers::NONE) {
            self.delete_selected(ctx);
        }
        for (k, step) in [
            (K::ArrowDown, 1),
            (K::ArrowUp, -1),
            (K::PageDown, 8),
            (K::PageUp, -8),
            (K::Home, -100_000),
            (K::End, 100_000),
        ] {
            if press(k, Modifiers::NONE) {
                self.move_selection(step);
            }
        }
    }

    fn move_selection(&mut self, step: isize) {
        let rows = self.visible();
        if rows.is_empty() {
            return;
        }
        let cur = self.selected.as_ref().and_then(|k| rows.iter().position(|n| &n.key == k));
        let next = match cur {
            None => 0,
            Some(i) => (i as isize + step).clamp(0, rows.len() as isize - 1) as usize,
        };
        self.selected = Some(rows[next].key.clone());
        self.scroll_to_selected = true;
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
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -28.0 + lift))
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_opacity(alpha);
                ui.set_max_width(ctx.content_rect().width() - 24.0);
                parts::float_frame(t).inner_margin(Margin { left: 14, right: 16, top: 10, bottom: 10 }).show(
                    ui,
                    |ui| {
                        ui.horizontal(|ui| {
                            let p = ui.painter().clone();
                            let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                            let (ic, c) = if toast.ok { (Icon::Check, t.foam) } else { (Icon::X, t.love) };
                            parts::icon(&p, r.center(), ic, 15.0, c);
                            ui.label(
                                egui::RichText::new(&toast.title).font(theme::font(W::SemiBold, 13.0)).color(t.text),
                            );
                            if !toast.detail.is_empty() {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&toast.detail)
                                            .font(theme::font(W::Medium, 12.0))
                                            .color(t.subtle),
                                    )
                                    .truncate(),
                                );
                            }
                        });
                    },
                );
            });
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        shot.frames += 1;
        if !shot.requested && shot.samples >= 2 && shot.frames >= 10 {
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
        } else if shot.started.elapsed() > Duration::from_secs(40) {
            eprintln!("screenshot timed out");
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

pub fn count(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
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
        crate::theme::window::title_bar(ui, &t, "Tidings");
        self.take_samples();
        self.take_outcomes(&ctx);
        self.keys(&ctx);
        // Ages like "4 min" move on their own.
        ctx.request_repaint_after(Duration::from_secs(if self.clear_is_armed() { 1 } else { 30 }));

        egui::Frame::NONE.fill(t.base).inner_margin(theme::layout::page_margin(ui)).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            views::show(ui, &t, self);
        });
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
