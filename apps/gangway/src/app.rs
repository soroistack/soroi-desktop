use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, ColorImage, Id, Key as K, Margin, Modifiers, Order, Rect, Sense, Ui, ViewportCommand, vec2,
};

use crate::actions::{self, Action, Outcome};
use crate::addhost::Draft;
use crate::model::{Host, Snapshot};
use crate::poller::{self, Cmd};
use crate::settings::{Client, Settings};
use crate::theme::parts::{self, Icon};
use crate::theme::{self, Choice, Palette, Theme, W};
use crate::{history, sources, views};

#[derive(Default)]
pub struct Options {
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    pub filter: Option<String>,
    pub select: Option<String>,
    pub theme_menu: bool,
    pub add: bool,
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
                "--select" => o.select = Some(value()?),
                "--theme-menu" => o.theme_menu = true,
                "--add" => o.add = true,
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

/// The "Add host" form while it is open.
pub struct AddForm {
    pub draft: Draft,
    pub error: Option<String>,
    pub focus_first: bool,
}

pub struct App {
    rx: Receiver<Snapshot>,
    cmd: Sender<Cmd>,
    out_tx: Sender<Outcome>,
    out_rx: Receiver<Outcome>,
    pub snap: Option<Snapshot>,
    pub settings: Settings,
    pub history: HashMap<String, i64>,
    pub filter: String,
    pub selected: Option<String>,
    /// `--select` or a new host: the alias to select once the list has it.
    want: Option<String>,
    pub scroll_to_selected: bool,
    pub focus_search: bool,
    pub demo: bool,
    /// OpenSSH's `ssh` is on PATH.
    pub has_ssh: bool,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub theme_menu: bool,
    pub bug: soroi_desktop_report::BugDialog,
    pub theme_button: Rect,
    pub add: Option<AddForm>,
    toast: Option<Toast>,
    shot: Option<Shot>,
}

pub const SEARCH_ID: &str = "gangway-search";

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        let shooting = opts.screenshot.is_some();
        let mut settings = if shooting { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let popts = poller::Opts {
            demo: opts.demo,
            check: settings.check,
            tailscale: settings.tailscale,
            lan: settings.lan && !cfg!(target_os = "macos"),
        };
        let (rx, cmd) = poller::spawn(cc.egui_ctx.clone(), popts);
        let (out_tx, out_rx) = mpsc::channel();
        let shot = opts.screenshot.map(|path| Shot {
            path,
            frames: 0,
            requested: false,
            image: Arc::new(Mutex::new(None)),
            started: Instant::now(),
        });
        let mut history = if opts.demo { HashMap::new() } else { history::load() };
        if opts.demo {
            let now = crate::format::now();
            history.insert("cfg:web-prod".into(), now - 3 * 3600);
            history.insert("cfg:staging".into(), now - 2 * 86_400);
            history.insert("ts:pi".into(), now - 600);
            settings.pins = vec!["cfg:web-prod".into(), "ts:pi".into()];
        }
        App {
            rx,
            cmd,
            out_tx,
            out_rx,
            snap: None,
            settings,
            history,
            filter: opts.filter.unwrap_or_default(),
            selected: None,
            want: opts.select,
            scroll_to_selected: false,
            focus_search: false,
            demo: opts.demo,
            has_ssh: if opts.demo { true } else { sources::on_path("ssh") },
            system_palette: theme::detect_system(),
            applied: None,
            theme_menu: opts.theme_menu,
            bug: Default::default(),
            theme_button: Rect::NOTHING,
            add: opts.add.then(|| AddForm {
                draft: if opts.demo { demo_draft() } else { Draft::default() },
                error: None,
                focus_first: true,
            }),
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
        self.save_settings();
    }

    pub fn set_crash_reports(&mut self, on: bool) {
        self.settings.crash_reports = on;
        self.save_settings();
    }

    fn save_settings(&self) {
        if !self.demo {
            self.settings.save();
        }
    }

    /// The program that makes connections: OpenSSH when asked or found, else the built-in client.
    pub fn client(&self) -> Client {
        match self.settings.client {
            Client::Auto if self.has_ssh => Client::OpenSsh,
            Client::Auto => Client::BuiltIn,
            c => c,
        }
    }

    pub fn pinned(&self, key: &str) -> bool {
        self.settings.pins.iter().any(|p| p == key)
    }

    /// Hosts that match every word of the filter. Pinned hosts come first, in pin order.
    pub fn visible(&self) -> Vec<&Host> {
        let Some(s) = &self.snap else { return Vec::new() };
        let f = self.filter.trim().to_lowercase();
        let words: Vec<&str> = f.split_whitespace().collect();
        let mut rows: Vec<&Host> =
            s.hosts.iter().filter(|h| words.iter().all(|w| h.search_text().contains(w))).collect();
        let pins = &self.settings.pins;
        rows.sort_by_key(|h| pins.iter().position(|p| p == &h.key).unwrap_or(usize::MAX));
        rows
    }

    pub fn selected_host(&self) -> Option<&Host> {
        let key = self.selected.as_ref()?;
        self.visible().into_iter().find(|h| &h.key == key)
    }

    pub fn act(&mut self, ctx: &egui::Context, action: Action) {
        actions::spawn(ctx.clone(), self.out_tx.clone(), action, self.demo, self.settings.terminal.clone());
    }

    pub fn connect_selected(&mut self, ctx: &egui::Context) {
        let Some(h) = self.selected_host().cloned() else { return };
        let argv = match self.client() {
            Client::BuiltIn => {
                let exe = std::env::current_exe().map_or("gangway".into(), |p| p.display().to_string());
                let mut v = vec![exe, "connect".into(), "--hold".into()];
                v.extend(h.ssh_args());
                v
            }
            _ => actions::ssh_argv(&h.ssh_args()),
        };
        self.act(ctx, Action::Connect { argv, name: h.alias.clone() });
        if !self.demo {
            self.history.insert(h.key.clone(), crate::format::now());
            history::save(&self.history);
        }
    }

    pub fn edit_selected(&mut self, ctx: &egui::Context) {
        let target = self.selected_host().and_then(|h| Some((h.file.clone()?, h.line)));
        let target = target.or_else(|| self.snap.as_ref().map(|s| (s.config_path.clone(), 1)));
        if let Some((file, line)) = target {
            self.act(ctx, Action::Edit { file, line });
        }
    }

    pub fn toggle_pin(&mut self) {
        let Some(key) = self.selected.clone() else { return };
        if self.pinned(&key) {
            self.settings.pins.retain(|p| p != &key);
        } else {
            self.settings.pins.push(key);
        }
        self.save_settings();
        self.scroll_to_selected = true;
    }

    pub fn refresh(&self) {
        let _ = self.cmd.send(Cmd::Refresh);
    }

    pub fn copy_selected(&mut self, ctx: &egui::Context) {
        if let Some(cmd) = self.selected_host().map(Host::command) {
            self.copied(ctx, &cmd);
        }
    }

    pub fn copied(&mut self, ctx: &egui::Context, what: &str) {
        ctx.copy_text(what.to_string());
        self.toast_ok("Copied", what);
    }

    pub fn toast_ok(&mut self, title: &str, detail: &str) {
        self.toast = Some(Toast { ok: true, title: title.into(), detail: detail.into(), at: Instant::now() });
    }

    pub fn open_add(&mut self) {
        self.add = Some(AddForm { draft: Draft::default(), error: None, focus_first: true });
    }

    /// Writes the new host to the config. The poller sees the change and lists it.
    pub fn submit_add(&mut self) {
        let Some(form) = &mut self.add else { return };
        let taken: Vec<String> =
            self.snap.iter().flat_map(|s| &s.hosts).filter(|h| h.file.is_some()).map(|h| h.alias.clone()).collect();
        if let Err(e) = form.draft.check(&taken) {
            form.error = Some(e);
            return;
        }
        let name = form.draft.name.trim().to_string();
        let path = self.snap.as_ref().map_or_else(crate::config::default_path, |s| s.config_path.clone());
        let r = if self.demo { Ok(()) } else { crate::addhost::append(&path, &form.draft) };
        match r {
            Ok(()) => {
                self.add = None;
                self.want = Some(name.clone());
                self.toast_ok("Added", &format!("{name} to {}", crate::format::tilde(&path)));
                self.refresh();
            }
            Err(e) => form.error = Some(e),
        }
    }

    fn take_snapshots(&mut self) {
        let mut changed = false;
        while let Ok(s) = self.rx.try_recv() {
            self.snap = Some(s);
            changed = true;
        }
        if !changed {
            return;
        }
        let rows = self.visible();
        if let Some(w) = &self.want
            && let Some(key) = rows.iter().find(|h| &h.alias == w).map(|h| h.key.clone())
        {
            self.selected = Some(key);
            self.want = None;
            self.scroll_to_selected = true;
            return;
        }
        if self.selected.as_ref().is_none_or(|k| !rows.iter().any(|h| &h.key == k)) {
            self.selected = rows.first().map(|h| h.key.clone());
        }
    }

    fn take_outcomes(&mut self, ctx: &egui::Context) {
        while let Ok(o) = self.out_rx.try_recv() {
            self.toast = Some(Toast { ok: o.ok, title: o.title, detail: o.detail, at: Instant::now() });
            ctx.request_repaint();
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.bug.is_open() {
            return;
        }
        let press = |k: K, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        if self.add.is_some() {
            if press(K::Escape, Modifiers::NONE) {
                self.add = None;
            }
            if press(K::Enter, Modifiers::NONE) {
                self.submit_add();
            }
            return;
        }
        let search = Id::unique(SEARCH_ID);
        if ctx.memory(|m| m.has_focus(search)) {
            if press(K::Escape, Modifiers::NONE) {
                self.filter.clear();
                ctx.memory_mut(|m| m.surrender_focus(search));
            }
            if press(K::Enter, Modifiers::NONE) {
                if let Some(h) = self.visible().first() {
                    self.selected = Some(h.key.clone());
                }
                ctx.memory_mut(|m| m.surrender_focus(search));
                self.connect_selected(ctx);
            }
            if press(K::ArrowDown, Modifiers::NONE) {
                ctx.memory_mut(|m| m.surrender_focus(search));
                if let Some(h) = self.visible().first() {
                    self.selected = Some(h.key.clone());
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
            }
        }
        if press(K::Slash, Modifiers::NONE) || press(K::F, Modifiers::COMMAND) {
            self.focus_search = true;
        }
        if press(K::R, Modifiers::NONE) || press(K::F5, Modifiers::NONE) {
            self.refresh();
        }
        if press(K::N, Modifiers::NONE) {
            self.open_add();
        }
        if press(K::P, Modifiers::NONE) {
            self.toggle_pin();
        }
        if press(K::E, Modifiers::NONE) {
            self.edit_selected(ctx);
        }
        let copy = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
        if copy || press(K::C, Modifiers::COMMAND) {
            self.copy_selected(ctx);
        }
        if press(K::Enter, Modifiers::NONE) {
            self.connect_selected(ctx);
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
        let cur = self.selected.as_ref().and_then(|k| rows.iter().position(|h| &h.key == k));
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
        let ready = self.snap.as_ref().is_some_and(|s| !s.discovering && s.hosts.iter().all(probed));
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        shot.frames += 1;
        if !shot.requested && shot.frames >= 10 && (ready || shot.started.elapsed() > Duration::from_secs(15)) {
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

fn probed(h: &Host) -> bool {
    !h.direct() || h.probe.is_some()
}

fn demo_draft() -> Draft {
    Draft {
        name: "metrics".into(),
        address: "metrics.northwind.dev".into(),
        user: "ops".into(),
        port: "".into(),
        key: "~/.ssh/northwind".into(),
        note: "Grafana and Prometheus".into(),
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
        crate::theme::window::title_bar(ui, &t, "Gangway");
        self.take_snapshots();
        self.take_outcomes(&ctx);
        self.keys(&ctx);

        egui::Frame::NONE.fill(t.base).inner_margin(theme::layout::page_margin(ui)).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            views::show(ui, &t, self);
        });
        if self.theme_menu {
            views::theme_menu::show(&ctx, &t, self);
        }
        self.bug.show(&ctx, &t);
        if self.add.is_some() {
            views::add::show(&ctx, &t, self);
        }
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
