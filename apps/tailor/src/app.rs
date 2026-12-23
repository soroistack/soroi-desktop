use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, ColorImage, FontData, FontFamily, Id, Key as K, Margin, Modifiers, Order, Rect, Sense, TextureHandle,
    TextureOptions, Ui, ViewportCommand, vec2,
};

use crate::draft::Draft;
use crate::settings::Settings;
use crate::state::Snapshot;
use crate::sys::claude::{self, Claude};
use crate::sys::light::State;
use crate::sys::{Paths, cursor, fonts, icons::Icons};
use crate::theme::parts::{self, Icon};
use crate::theme::{self, Choice, Palette, Theme, W};
use crate::views;
use crate::worker::{self, Change, Job, Msg};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Appearance,
    Fonts,
    Cursor,
    Keyboard,
    Shortcuts,
    Pointer,
    Display,
    Apps,
    Network,
    Claude,
}

impl Page {
    pub const ALL: [Page; 10] = [
        Page::Appearance,
        Page::Fonts,
        Page::Cursor,
        Page::Keyboard,
        Page::Shortcuts,
        Page::Pointer,
        Page::Display,
        Page::Apps,
        Page::Network,
        Page::Claude,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Page::Appearance => "Appearance",
            Page::Fonts => "Fonts",
            Page::Cursor => "Cursor",
            Page::Keyboard => "Keyboard",
            Page::Shortcuts => "Shortcuts",
            Page::Pointer => "Mouse and touchpad",
            Page::Display => "Brightness and night light",
            Page::Apps => "Default apps",
            Page::Network => "Network",
            Page::Claude => "Claude",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Page::Appearance => "appearance",
            Page::Fonts => "fonts",
            Page::Cursor => "cursor",
            Page::Keyboard => "keyboard",
            Page::Shortcuts => "shortcuts",
            Page::Pointer => "pointer",
            Page::Display => "display",
            Page::Apps => "apps",
            Page::Network => "network",
            Page::Claude => "claude",
        }
    }

    pub fn icon(self) -> Icon {
        match self {
            Page::Appearance => Icon::Palette,
            Page::Fonts => Icon::Font,
            Page::Cursor => Icon::Cursor,
            Page::Keyboard => Icon::Keyboard,
            Page::Shortcuts => Icon::Bolt,
            Page::Pointer => Icon::Mouse,
            Page::Display => Icon::Sun,
            Page::Apps => Icon::Grid,
            Page::Network => Icon::Globe,
            Page::Claude => Icon::Laptop,
        }
    }
}

/// A list that opens over the page: font families, keyboard layouts, the apps for one file type or all apps.
#[derive(Clone, Debug, PartialEq)]
pub enum Popup {
    Font { mono: bool },
    Layout,
    App(crate::sys::apps::Cat),
    /// An app for a new shortcut, with its keys when they are known.
    Launch(Option<String>),
}

/// This computer's address on the internet. Asked once each time the Network page opens.
pub enum PublicIp {
    Unasked,
    Asking,
    Known(String),
    Failed(String),
}

#[derive(Default)]
pub struct Options {
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    pub page: Option<Page>,
    pub popup: Option<String>,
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
                "--page" => {
                    let v = value()?;
                    o.page = Some(Page::ALL.into_iter().find(|p| p.key() == v).ok_or(format!("unknown page {v}"))?);
                }
                "--popup" => o.popup = Some(value()?),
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

pub struct App {
    tx: Sender<Job>,
    rx: Receiver<Msg>,
    pub snap: Option<Snapshot>,
    pub page: Page,
    pub busy: bool,
    pub settings: Settings,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub theme_menu: bool,
    pub bug: soroi_desktop_report::BugDialog,
    pub theme_button: Rect,
    toast: Option<Toast>,
    shot: Option<Shot>,
    pub icons: Option<Icons>,
    cursor_tex: HashMap<String, Vec<Option<TextureHandle>>>,
    preview_fonts: HashMap<String, bool>,
    pub popup: Option<(Popup, Rect)>,
    pub query: String,
    /// The shortcut being recorded.
    pub draft: Option<Draft>,
    open_popup: Option<String>,
    last_brightness: Instant,
    pub public_ip: PublicIp,
    /// The DNS field while the user edits it: the connection's UUID and the text.
    pub dns_edit: Option<(String, String)>,
    last_network: Instant,
    /// Access from the Claude app, or the error when soroi-mcp is missing or too old.
    pub claude: Option<Result<Claude, String>>,
    claude_tx: Sender<Vec<String>>,
    claude_rx: Receiver<Result<Claude, String>>,
    /// Commands that soroi-mcp did not answer yet.
    claude_open: usize,
    last_claude: Instant,
    /// The folders that the Claude page offers to share.
    pub home_folders: Vec<PathBuf>,
    /// Shows the whole log, not only the newest requests.
    pub claude_all: bool,
    pub demo: bool,
    home: PathBuf,
    /// When the last save finished. The header shows "Saved" for a moment.
    pub saved_at: Option<Instant>,
    /// The macOS settings. Unused on Linux.
    pub mac: crate::sys::macos::Prefs,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        let mut settings = if opts.screenshot.is_some() { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let paths = Paths::system();
        let home = paths.home.clone();
        let (tx, rx) = worker::spawn(cc.egui_ctx.clone(), paths, opts.demo);
        let _ = tx.send(Job::Read);
        let (claude_tx, claude_rx) = claude::spawn(cc.egui_ctx.clone());
        let claude_open = if opts.demo { 0 } else { claude_tx.send(vec!["status".into()]).map_or(0, |()| 1) };
        let shot = opts.screenshot.map(|path| Shot {
            path,
            frames: 0,
            requested: false,
            image: Arc::new(Mutex::new(None)),
            started: Instant::now(),
        });
        App {
            tx,
            rx,
            snap: None,
            page: opts.page.unwrap_or(Page::Appearance),
            busy: true,
            settings,
            system_palette: theme::detect_system(),
            applied: None,
            theme_menu: opts.theme_menu,
            bug: Default::default(),
            theme_button: Rect::NOTHING,
            toast: None,
            shot,
            icons: None,
            cursor_tex: HashMap::new(),
            preview_fonts: HashMap::new(),
            popup: None,
            query: String::new(),
            draft: None,
            open_popup: opts.popup,
            last_brightness: Instant::now() - Duration::from_secs(1),
            public_ip: PublicIp::Unasked,
            dns_edit: None,
            last_network: Instant::now(),
            claude: opts.demo.then(|| Ok(crate::demo::claude(&home))),
            claude_tx,
            claude_rx,
            claude_open,
            last_claude: Instant::now(),
            home_folders: if opts.demo { crate::demo::home_folders(&home) } else { claude::home_folders(&home) },
            claude_all: false,
            demo: opts.demo,
            home,
            saved_at: None,
            mac: if cfg!(target_os = "macos") && !opts.demo { crate::sys::macos::read() } else { Default::default() },
        }
    }

    /// The pages this desktop supports, in order.
    pub fn pages(&self) -> Vec<Page> {
        if cfg!(target_os = "macos") && !self.demo {
            return vec![Page::Appearance, Page::Keyboard, Page::Pointer];
        }
        let can_bind = self.snap.as_ref().is_some_and(|s| s.can_bind);
        Page::ALL.into_iter().filter(|p| *p != Page::Shortcuts || can_bind).collect()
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

    /// Changes one macOS setting and writes it at once. A failed write reads the settings back.
    pub fn mac_set(&mut self, f: crate::sys::macos::Field, change: impl FnOnce(&mut crate::sys::macos::Prefs)) {
        change(&mut self.mac);
        match crate::sys::macos::write(f, &self.mac) {
            Ok(()) => self.saved_at = Some(Instant::now()),
            Err(detail) => {
                self.mac = crate::sys::macos::read();
                self.fail(&detail);
            }
        }
    }

    pub fn fail(&mut self, detail: &str) {
        self.toast = Some(Toast { ok: false, title: "Could not save".into(), detail: detail.into(), at: Instant::now() });
    }

    /// Reads the connections again every 3 seconds while the Network page shows.
    pub fn watch_network(&mut self, ctx: &egui::Context) {
        const EVERY: Duration = Duration::from_secs(3);
        if self.demo {
            return;
        }
        if !self.busy && self.last_network.elapsed() >= EVERY {
            self.last_network = Instant::now();
            let _ = self.tx.send(Job::Network);
        }
        ctx.request_repaint_after(EVERY);
    }

    /// Reads the state and the log again every 2 seconds while the Claude page shows.
    pub fn watch_claude(&mut self, ctx: &egui::Context) {
        const EVERY: Duration = Duration::from_secs(2);
        if self.demo {
            return;
        }
        if self.claude_open == 0 && self.last_claude.elapsed() >= EVERY {
            self.claude_do(&["status"]);
        }
        ctx.request_repaint_after(EVERY);
    }

    /// Runs `soroi-mcp remote` with these words. The page shows the choice at once.
    pub fn claude_do(&mut self, args: &[&str]) {
        if let Some(Ok(c)) = &mut self.claude {
            match *args {
                ["allow", tool] => c.allowed.push(tool.into()),
                ["deny", tool] => c.allowed.retain(|t| t != tool),
                ["folder", "add", path] => c.folders.push(path.into()),
                ["folder", "remove", path] => c.folders.retain(|f| f != std::path::Path::new(path)),
                ["on"] if self.demo => c.state = "connected".into(),
                ["on"] if c.state == "off" => c.state = "connecting".into(),
                ["off"] => c.state = "off".into(),
                _ => {}
            }
        }
        if !self.demo && self.claude_tx.send(args.iter().map(|a| a.to_string()).collect()).is_ok() {
            self.claude_open += 1;
        }
    }

    /// Opens the page in Soroi Account where the person picks which agents may use this computer.
    pub fn open_agents(&mut self) {
        let Some(Ok(c)) = &self.claude else { return };
        let opener = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
        let started = std::process::Command::new(opener).arg(format!("{}/agents", c.server)).spawn();
        if let Err(e) = started {
            self.fail(&format!("{opener}: {e}"));
        }
    }

    pub fn home(&self) -> &std::path::Path {
        &self.home
    }

    pub fn look_up_public_ip(&mut self) {
        self.public_ip = PublicIp::Asking;
        let _ = self.tx.send(Job::PublicIp);
    }

    /// Sets a connection's DNS servers. An empty list goes back to automatic.
    pub fn set_dns(&mut self, uuid: &str, device: &str, servers: Vec<String>) {
        let in_use = if self.demo && servers.is_empty() { vec![crate::demo::ROUTER.into()] } else { servers.clone() };
        self.change(
            |x| {
                if let Ok(n) = &mut x.network
                    && let Some(c) = n.connections.iter_mut().find(|c| c.uuid.as_deref() == Some(uuid))
                {
                    c.own_dns = servers.clone();
                    c.dns = in_use;
                }
            },
            Change::Dns { uuid: uuid.into(), device: device.into(), servers: servers.clone() },
        );
    }

    pub fn refresh(&mut self) {
        self.busy = true;
        self.public_ip = PublicIp::Unasked;
        let _ = self.tx.send(Job::Read);
    }

    /// Changes the snapshot at once, so the page shows the new value, then saves it on the worker.
    pub fn change(&mut self, edit: impl FnOnce(&mut Snapshot), c: Change) {
        let Some(s) = &mut self.snap else { return };
        edit(s);
        let sidecar = s.sidecar();
        if !matches!(c, Change::Brightness(..) | Change::NightPreview(_)) {
            self.busy = true;
        }
        let _ = self.tx.send(Job::Apply { change: c, sidecar: Box::new(sidecar) });
    }

    /// Sends brightness while the slider moves, at most 20 times a second, and always the last value.
    pub fn brightness(&mut self, i: usize, percent: u32, released: bool) {
        let Some(State::Ready { control, .. }) = self.snap.as_ref().and_then(|s| s.screens.get(i)).map(|s| s.state.clone()) else { return };
        if let Some(s) = &mut self.snap {
            s.screens[i].state = State::Ready { control: control.clone(), percent };
        }
        if released || self.last_brightness.elapsed() > Duration::from_millis(50) {
            self.last_brightness = Instant::now();
            let sidecar = self.snap.as_ref().map(Snapshot::sidecar);
            if let Some(sidecar) = sidecar {
                let _ = self.tx.send(Job::Apply { change: Change::Brightness(control, percent), sidecar: Box::new(sidecar) });
            }
        }
    }

    pub fn night_preview(&mut self, kelvin: u32) {
        if let Some(s) = &mut self.snap {
            s.night.temperature = kelvin;
            let running = s.sunset_running;
            let sidecar = s.sidecar();
            if running {
                let _ = self.tx.send(Job::Apply { change: Change::NightPreview(kelvin), sidecar: Box::new(sidecar) });
            }
        }
    }

    /// Cursor images for a theme's preview row, loaded once.
    pub fn cursor_previews(&mut self, ctx: &egui::Context, theme: &str, dir: &std::path::Path) -> Vec<Option<TextureHandle>> {
        if let Some(v) = self.cursor_tex.get(theme) {
            return v.clone();
        }
        let px = (32.0 * ctx.pixels_per_point()).round() as u32;
        let v: Vec<Option<TextureHandle>> = cursor::PREVIEW
            .iter()
            .map(|names| {
                let img = cursor::shape(dir, *names, px)?;
                let ci = ColorImage::from_rgba_premultiplied([img.w, img.h], &img.rgba);
                Some(ctx.load_texture(format!("cursor:{theme}:{}", names.0), ci, TextureOptions::LINEAR))
            })
            .collect();
        self.cursor_tex.insert(theme.to_string(), v.clone());
        v
    }

    /// A font family for previews, loaded from the file fontconfig picks. None when it cannot load.
    pub fn preview_font(&mut self, ctx: &egui::Context, family: &str) -> Option<FontFamily> {
        let name = format!("preview:{family}");
        let ok = *self.preview_fonts.entry(family.to_string()).or_insert_with(|| {
            let Some(bytes) = fonts::file(family).and_then(|f| std::fs::read(f).ok()) else { return false };
            let mut data = FontData::from_owned(bytes);
            data.tweak.y_offset_factor = 0.0;
            ctx.add_font(egui::epaint::text::FontInsert::new(
                &name,
                data,
                vec![egui::epaint::text::InsertFontFamily {
                    family: FontFamily::Name(name.clone().into()),
                    priority: egui::epaint::text::FontPriority::Highest,
                }],
            ));
            true
        });
        ok.then(|| FontFamily::Name(name.into()))
    }

    pub fn open_popup(&mut self, p: Popup, anchor: Rect) {
        if self.popup.as_ref().is_some_and(|(q, _)| *q == p) {
            self.popup = None;
        } else {
            self.popup = Some((p, anchor));
            self.query.clear();
        }
    }

    fn take_messages(&mut self, ctx: &egui::Context) {
        while let Ok(c) = self.claude_rx.try_recv() {
            self.claude_open -= 1;
            self.last_claude = Instant::now();
            // An answer from before a newer choice would show the old choice for a moment.
            if self.claude_open > 0 {
                continue;
            }
            if let (Some(Ok(_)), Err(e)) = (&self.claude, &c) {
                let e = e.clone();
                self.fail(&e);
                self.claude_do(&["status"]);
                continue;
            }
            self.claude = Some(c);
        }
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Snapshot(s) => {
                    if self.icons.is_none() {
                        self.icons = Some(Icons::new(ctx, self.home.clone(), s.gtk.icons.clone()));
                    }
                    // External screens arrive later. Keep the ones a refresh already found.
                    let ddc: Vec<_> = self.snap.as_ref().map(|o| o.screens.iter().filter(|x| !x.internal).cloned().collect()).unwrap_or_default();
                    let mut s = *s;
                    if !s.screens.iter().any(|x| !x.internal) {
                        s.screens.extend(ddc);
                    }
                    if self.page == Page::Shortcuts && !s.can_bind {
                        self.page = Page::Appearance;
                    }
                    // The list can have changed under an edit.
                    if self.snap.as_ref().is_some_and(|o| o.shortcuts != s.shortcuts) {
                        self.draft = None;
                    }
                    self.snap = Some(s);
                    self.busy = false;
                }
                Msg::Screens(list) => {
                    if let Some(s) = &mut self.snap {
                        s.screens.retain(|x| x.internal);
                        s.screens.extend(list);
                    }
                }
                Msg::Network(n) => {
                    // A read from before a change still has the old servers.
                    if let Some(s) = self.snap.as_mut().filter(|_| !self.busy) {
                        s.network = n;
                    }
                }
                Msg::PublicIp(res) => self.public_ip = res.map_or_else(PublicIp::Failed, PublicIp::Known),
                Msg::Done { ok, title, detail, reread } => {
                    self.busy = false;
                    if reread {
                        self.refresh();
                    }
                    self.saved_at = ok.then(Instant::now);
                    if !ok || !detail.is_empty() {
                        self.toast = Some(Toast { ok, title, detail, at: Instant::now() });
                    }
                }
            }
        }
        if self.snap.is_some()
            && let Some(p) = self.open_popup.take()
        {
            let anchor = Rect::from_min_size(egui::pos2(620.0, 200.0), vec2(300.0, 30.0));
            let popup = match p.as_str() {
                "font" => Some(Popup::Font { mono: false }),
                "layout" => Some(Popup::Layout),
                "launch" => Some(Popup::Launch(None)),
                "app" => Some(Popup::App(crate::sys::apps::Cat::Browser)),
                _ => None,
            };
            self.popup = popup.map(|p| (p, anchor));
            // "key" or "key:SUPER+E" opens the key recorder.
            if let (Some(keys), Some(s)) = (p.strip_prefix("key"), &self.snap) {
                let keys = keys.strip_prefix(':');
                let app = s.installed.iter().find(|a| a.command == "burrow").or(s.installed.first());
                self.draft = app.map(|a| Draft::new(a.id.clone(), a.command.clone(), keys));
            }
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.bug.is_open() {
            return;
        }
        if self.page != Page::Shortcuts {
            self.draft = None;
        }
        if self.page != Page::Network {
            self.dns_edit = None;
            self.public_ip = PublicIp::Unasked;
        }
        if let Some(d) = self.draft.as_mut().filter(|d| d.listening && self.popup.is_none()) {
            let keep = ctx.input_mut(|i| d.record(&mut i.events));
            if !keep {
                if d.key.is_some() {
                    d.listening = false;
                } else {
                    self.draft = None;
                }
            }
            return;
        }
        let press = |k: K, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        if press(K::Escape, Modifiers::NONE) {
            if self.popup.is_some() {
                self.popup = None;
            } else if self.draft.is_some() {
                self.draft = None;
            } else if self.dns_edit.is_some() {
                self.dns_edit = None;
            } else {
                self.theme_menu = false;
            }
        }
        if self.popup.is_some() || ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        if self.draft.as_ref().is_some_and(|d| d.problem().is_none()) && press(K::Enter, Modifiers::NONE) {
            views::shortcuts::save(self);
        }
        if press(K::F5, Modifiers::NONE) || press(K::R, Modifiers::COMMAND) {
            self.refresh();
        }
        let pages = self.pages();
        for (k, step) in [(K::ArrowUp, -1i32), (K::ArrowDown, 1)] {
            if press(k, Modifiers::COMMAND) {
                let i = pages.iter().position(|p| *p == self.page).unwrap_or(0) as i32;
                self.page = pages[(i + step).clamp(0, pages.len() as i32 - 1) as usize];
            }
        }
        let digits = [K::Num1, K::Num2, K::Num3, K::Num4, K::Num5, K::Num6, K::Num7, K::Num8, K::Num9];
        for (page, key) in pages.into_iter().zip(digits) {
            if press(key, Modifiers::COMMAND) {
                self.page = page;
            }
        }
    }

    fn show_toast(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(toast) = &self.toast else { return };
        let age = toast.at.elapsed().as_secs_f32();
        let life = if toast.ok { 2.5 } else { 7.0 };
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
        egui::Area::new(Id::unique("toast"))
            .order(Order::Tooltip)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -28.0 + 8.0 * (1.0 - enter)))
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
                        if !toast.detail.is_empty() {
                            ui.label(egui::RichText::new(&toast.detail).font(theme::font(W::Medium, 12.0)).color(t.subtle));
                        }
                    });
                });
            });
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        let ready = self.snap.is_some() && !self.icons.as_ref().is_some_and(Icons::loading);
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        shot.frames += 1;
        if !shot.requested && ready && shot.frames >= 30 {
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
        crate::theme::window::title_bar(ui, &t, "Tailor");
        self.take_messages(&ctx);
        if let Some(i) = &mut self.icons {
            i.poll(&ctx);
        }
        self.keys(&ctx);
        if self.busy {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        egui::Frame::NONE.fill(t.base).inner_margin(Margin { left: 24, right: 24, top: 18, bottom: 18 }).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            views::show(ui, &t, self);
        });
        views::popup::show(&ctx, &t, self);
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
