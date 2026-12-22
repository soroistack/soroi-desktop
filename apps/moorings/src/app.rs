use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, ColorImage, Id, Key as K, Margin, Modifiers, Order, Rect, Sense, TextureHandle, TextureOptions, Ui,
    ViewportCommand, vec2,
};

use crate::actions::{self, Action, Outcome};
use crate::model::{Health, Image, Kind, Server, Snapshot};
use crate::poller::{self, Cmd};
use crate::settings::Settings;
use crate::theme::parts::{self, Icon};
use crate::theme::{self, Choice, Palette, Theme, W};
use crate::views;

/// "Stop" asks for a second click within this time.
const ARM_FOR: Duration = Duration::from_secs(4);

#[derive(Default)]
pub struct Options {
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    pub filter: Option<String>,
    pub all: bool,
    pub select: Option<String>,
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
                "--all" => o.all = true,
                "--select" => o.select = Some(value()?),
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

/// The decoded image, to notice a new one, and its texture.
type Favicon = (Arc<Image>, TextureHandle);

pub struct App {
    rx: Receiver<Snapshot>,
    cmd: Sender<Cmd>,
    out_tx: Sender<Outcome>,
    out_rx: Receiver<Outcome>,
    focused: Arc<AtomicBool>,
    pub snap: Option<Snapshot>,
    pub settings: Settings,
    pub filter: String,
    pub selected: Option<String>,
    /// `--select`: the port or name to select once the first list is here.
    want: Option<String>,
    pub scroll_to_selected: bool,
    pub focus_search: bool,
    /// Actions that run now.
    pub busy: usize,
    /// The server whose Stop button waits for a second click.
    armed: Option<(String, Instant)>,
    /// The server that ignored SIGTERM. Its button stops it by force.
    pub survivor: Option<String>,
    icons: HashMap<(String, u16), Option<Favicon>>,
    pub demo: bool,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub theme_menu: bool,
    pub bug: soroi_desktop_report::BugDialog,
    pub theme_button: Rect,
    toast: Option<Toast>,
    shot: Option<Shot>,
}

pub const SEARCH_ID: &str = "moorings-search";

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        let mut settings = if opts.screenshot.is_some() { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        settings.all |= opts.all;
        let focused = Arc::new(AtomicBool::new(true));
        let (rx, cmd) = poller::spawn(cc.egui_ctx.clone(), opts.demo, focused.clone());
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
            focused,
            snap: None,
            settings,
            filter: opts.filter.unwrap_or_default(),
            selected: None,
            want: opts.select,
            scroll_to_selected: false,
            focus_search: false,
            busy: 0,
            armed: None,
            survivor: None,
            icons: HashMap::new(),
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

    /// Servers that match every word of the filter. Without "All ports", system services stay hidden.
    pub fn visible(&self) -> Vec<&Server> {
        let Some(s) = &self.snap else {
            return Vec::new();
        };
        let f = self.filter.trim().to_lowercase();
        let words: Vec<&str> = f.split_whitespace().collect();
        let mut rows: Vec<&Server> = s
            .servers
            .iter()
            .filter(|s| self.settings.all || s.kind != Kind::Other)
            .filter(|s| {
                if words.is_empty() {
                    return true;
                }
                let text = s.search_text();
                words.iter().all(|w| text.contains(w))
            })
            .collect();
        // Repositories with several servers come first. The sort keeps the order inside.
        let single: Vec<String> = {
            let many = |r: &str| rows.iter().filter(|s| s.kind != Kind::Other && s.repo == r).count() > 1;
            rows.iter().filter(|s| !many(&s.repo)).map(|s| s.key.clone()).collect()
        };
        rows.sort_by_key(|s| (s.kind == Kind::Other, single.contains(&s.key)));
        rows
    }

    pub fn selected_server(&self) -> Option<&Server> {
        let key = self.selected.as_ref()?;
        self.visible().into_iter().find(|s| &s.key == key)
    }

    pub fn set_all(&mut self, on: bool) {
        self.settings.all = on;
        self.settings.save();
    }

    pub fn act(&mut self, ctx: &egui::Context, action: Action) {
        self.busy += 1;
        actions::spawn(ctx.clone(), self.out_tx.clone(), action, self.demo);
    }

    pub fn open_selected(&mut self, ctx: &egui::Context) {
        if let Some(url) =
            self.selected_server().filter(|s| s.kind != Kind::Other).and_then(|s| Some(s.main_port()?.url()))
        {
            self.act(ctx, Action::Open(url));
        }
    }

    pub fn is_armed(&self, key: &str) -> bool {
        self.armed.as_ref().is_some_and(|(k, at)| k == key && at.elapsed() < ARM_FOR)
    }

    /// The first press arms the button. A second press soon after stops the server.
    pub fn stop_selected(&mut self, ctx: &egui::Context) {
        let Some(s) = self.selected_server().filter(|s| s.can_stop()).cloned() else { return };
        if self.busy > 0 {
            return;
        }
        if self.is_armed(&s.key) {
            self.armed = None;
            let force = self.survivor.as_ref() == Some(&s.key);
            self.act(ctx, Action::stop(&s, force));
        } else {
            self.armed = Some((s.key, Instant::now()));
        }
    }

    /// The favicon as a texture, once per image.
    pub fn icon(&mut self, ctx: &egui::Context, s: &Server) -> Option<TextureHandle> {
        let port = s.main_port()?;
        let image = port.probe.as_ref()?.icon.clone()?;
        let slot = self.icons.entry((s.key.clone(), port.port)).or_default();
        if slot.as_ref().is_none_or(|(i, _)| **i != *image) {
            let size = [image.width as usize, image.height as usize];
            let img = ColorImage::from_rgba_premultiplied(size, &image.rgba);
            let tex = ctx.load_texture(format!("icon-{}", s.key), img, TextureOptions::LINEAR);
            *slot = Some((image, tex));
        }
        slot.as_ref().map(|(_, t)| t.clone())
    }

    pub fn refresh(&self) {
        let _ = self.cmd.send(Cmd::Refresh);
    }

    pub fn copy_selected(&mut self, ctx: &egui::Context) {
        if let Some(url) = self.selected_server().and_then(|s| {
            let p = s.main_port()?;
            Some(if s.kind == Kind::Other { p.label() } else { p.url() })
        }) {
            self.copied(ctx, &url);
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
        if let Some(s) = &self.snap {
            self.icons.retain(|(k, _), _| s.servers.iter().any(|x| &x.key == k));
            if self.survivor.as_ref().is_some_and(|k| !s.servers.iter().any(|x| &x.key == k)) {
                self.survivor = None;
            }
        }
        let rows = self.visible();
        if let Some(w) = &self.want {
            let hit = rows.iter().find(|s| s.name() == w || s.ports.iter().any(|p| &p.port.to_string() == w));
            if let Some(key) = hit.map(|s| s.key.clone()) {
                self.selected = Some(key);
                self.want = None;
                return;
            }
        }
        if self.selected.as_ref().is_none_or(|k| !rows.iter().any(|s| &s.key == k)) {
            self.selected = rows.first().map(|s| s.key.clone());
        }
    }

    fn take_outcomes(&mut self, ctx: &egui::Context) {
        while let Ok(o) = self.out_rx.try_recv() {
            self.busy = self.busy.saturating_sub(1);
            self.refresh();
            if o.survived.is_some() {
                self.survivor = o.survived;
            }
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
                if let Some(s) = self.visible().first() {
                    self.selected = Some(s.key.clone());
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
            } else {
                self.filter.clear();
                self.armed = None;
            }
        }
        if press(K::Slash, Modifiers::NONE) || press(K::F, Modifiers::COMMAND) {
            self.focus_search = true;
        }
        if press(K::R, Modifiers::NONE) || press(K::F5, Modifiers::NONE) {
            self.refresh();
        }
        if press(K::A, Modifiers::NONE) {
            self.set_all(!self.settings.all);
            self.scroll_to_selected = true;
        }
        let copy = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
        if copy || press(K::C, Modifiers::COMMAND) {
            self.copy_selected(ctx);
        }
        if press(K::Enter, Modifiers::NONE) {
            self.open_selected(ctx);
        }
        if press(K::Delete, Modifiers::NONE) {
            self.stop_selected(ctx);
        }
        let dir = self.selected_server().map(|s| s.cwd.clone()).filter(|d| d.is_dir());
        if let Some(d) = dir {
            if press(K::F, Modifiers::NONE) {
                self.act(ctx, Action::Folder(d.clone()));
            }
            if press(K::T, Modifiers::NONE) {
                self.act(ctx, Action::Terminal(d));
            }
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
        let cur = self.selected.as_ref().and_then(|k| rows.iter().position(|s| &s.key == k));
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
        let ready = self.snap.as_ref().is_some_and(all_probed);
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        shot.frames += 1;
        if !shot.requested && shot.samples >= 2 && shot.frames >= 10 && ready {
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

/// Screenshots wait until every page answered.
fn all_probed(s: &Snapshot) -> bool {
    s.servers.iter().filter(|s| s.kind != Kind::Other).flat_map(|s| &s.ports).all(|p| p.probe.is_some())
}

/// Servers that answer, servers with an error, and all of them.
pub fn tally(s: &Snapshot) -> (usize, usize, usize) {
    let dev: Vec<&Server> = s.servers.iter().filter(|s| s.kind != Kind::Other).collect();
    let is = |h: &[Health]| dev.iter().filter(|s| s.probe().is_some_and(|p| h.contains(&p.health))).count();
    (is(&[Health::Up, Health::Tls, Health::NotHttp]), is(&[Health::Error, Health::Silent]), dev.len())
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
        crate::theme::window::title_bar(ui, &t, "Moorings");
        self.take_samples();
        self.take_outcomes(&ctx);
        self.keys(&ctx);
        self.focused.store(ctx.input(|i| i.focused), Ordering::Relaxed);
        // The armed button falls back on its own.
        if self.armed.as_ref().is_some_and(|(_, at)| at.elapsed() < ARM_FOR) {
            ctx.request_repaint_after(Duration::from_millis(250));
        }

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
