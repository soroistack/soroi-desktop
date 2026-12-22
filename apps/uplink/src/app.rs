use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, ColorImage, Id, Key as K, Margin, Modifiers, Order, Rect, Sense, Ui, ViewportCommand, vec2};

use crate::actions::{self, Action, Outcome};
use crate::model::{self, Entry, Key, Security, Snapshot, State};
use crate::poller::{self, Cmd};
use crate::settings::Settings;
use crate::share::Auth;
use crate::theme::parts::{self, Icon};
use crate::theme::{self, Choice, Palette, Theme, W};
use crate::views;

/// Samples kept for the traffic charts. At 1 s per sample this is 3 minutes.
pub const HISTORY: usize = 180;

#[derive(Default)]
pub struct Options {
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    pub select: Option<String>,
    /// A Wi-Fi network to connect to at the start, as if the user pressed Enter on it.
    pub connect: Option<String>,
    pub modal: Option<String>,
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
                "--connect" => o.connect = Some(value()?),
                "--modal" => o.modal = Some(value()?),
                "--theme-menu" => o.theme_menu = true,
                "--demo" => o.demo = true,
                _ => return Err(format!("unknown argument {a}")),
            }
        }
        Ok(o)
    }
}

#[derive(Default)]
pub struct History {
    pub rx: VecDeque<f32>,
    pub tx: VecDeque<f32>,
}

impl History {
    fn add(&mut self, s: &Snapshot) {
        for (q, v) in [(&mut self.rx, s.rx_rate), (&mut self.tx, s.tx_rate)] {
            if q.len() == HISTORY {
                q.pop_front();
            }
            q.push_back(v as f32);
        }
    }
}

pub enum Modal {
    /// Asks for a password, then runs `action` with it.
    Password { action: Action, title: String, password: String, show: bool, error: Option<String> },
    JoinHidden { ssid: String, password: String, show: bool, open: bool },
    Forget { uuid: String, name: String },
    /// A QR code a phone camera reads to join. `password` is `None` while it loads.
    Share { uuid: String, ssid: String, auth: Auth, hidden: bool, password: Option<String> },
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
    pub entries: Vec<Entry>,
    pub hist: History,
    pub settings: Settings,
    pub filter: String,
    pub selected: Option<Key>,
    pub scroll_to_selected: bool,
    pub focus_search: bool,
    /// Rows with an action that runs now, keyed by UUID, SSID or device, with the label to show.
    pub busy: HashMap<String, &'static str>,
    /// A saved password the user asked to see: (UUID, password).
    pub secret: Option<(String, String)>,
    /// The DNS field while the user edits it: (UUID, text).
    pub dns_edit: Option<(String, String)>,
    pub modal: Option<Modal>,
    pub demo: bool,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub theme_menu: bool,
    pub bug: soroi_desktop_report::BugDialog,
    pub theme_button: Rect,
    toast: Option<Toast>,
    shot: Option<Shot>,
    open_modal: Option<String>,
    select_title: Option<String>,
    /// `--connect`: the SSID and when the wait for it started.
    connect: Option<(String, Instant)>,
}

pub const SEARCH_ID: &str = "uplink-search";
/// A scan can take some seconds to list a network that was just turned on.
const CONNECT_WAIT: Duration = Duration::from_secs(15);

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        let mut settings = if opts.screenshot.is_some() { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        // Demo screenshots fill the whole traffic history first.
        let tick = match (opts.screenshot.is_some(), opts.demo) {
            (true, true) => Duration::from_millis(5),
            _ => poller::TICK,
        };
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
            entries: Vec::new(),
            hist: History::default(),
            settings,
            filter: String::new(),
            selected: None,
            scroll_to_selected: false,
            focus_search: false,
            busy: HashMap::new(),
            secret: None,
            dns_edit: None,
            modal: None,
            demo: opts.demo,
            system_palette: theme::detect_system(),
            applied: None,
            theme_menu: opts.theme_menu,
            bug: Default::default(),
            theme_button: Rect::NOTHING,
            toast: None,
            shot,
            open_modal: opts.modal,
            select_title: opts.select,
            connect: opts.connect.map(|ssid| (ssid, Instant::now())),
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

    /// The rows that match the filter.
    pub fn visible(&self) -> Vec<&Entry> {
        let f = self.filter.trim().to_lowercase();
        self.entries.iter().filter(|e| f.is_empty() || e.title.to_lowercase().contains(&f)).collect()
    }

    pub fn selected_entry(&self) -> Option<&Entry> {
        let key = self.selected.as_ref()?;
        self.entries.iter().find(|e| &e.key == key)
    }

    pub fn is_busy(&self, e: &Entry) -> Option<&'static str> {
        let keys = [e.uuid.as_deref(), e.network.as_ref().map(|n| n.ssid.as_str()), e.device.as_deref()];
        keys.into_iter().flatten().find_map(|k| self.busy.get(k).copied())
    }

    pub fn act(&mut self, ctx: &egui::Context, action: Action) {
        if let Some(k) = action.busy_key() {
            self.busy.insert(k, action.busy_label());
        }
        actions::spawn(ctx.clone(), self.out_tx.clone(), action, self.demo);
    }

    pub fn rescan(&self) {
        let _ = self.cmd.send(Cmd::Rescan);
    }

    /// Connects or disconnects the row. Secured networks without a profile ask for the password first.
    pub fn toggle(&mut self, ctx: &egui::Context, e: &Entry) {
        if self.is_busy(e).is_some() {
            return;
        }
        match (e.state, &e.uuid) {
            (State::Connected | State::Connecting, Some(uuid)) => {
                self.act(ctx, Action::Deactivate { uuid: uuid.clone(), name: e.title.clone() });
            }
            (State::Unavailable, _) => {}
            (_, Some(uuid)) => self.act(ctx, Action::Activate { uuid: uuid.clone(), name: e.title.clone() }),
            (_, None) => {
                if let Some(n) = &e.network {
                    let join = Action::Join { ssid: n.ssid.clone(), security: n.security, password: None, hidden: false };
                    if n.security.needs_password() {
                        self.ask_password(join, None);
                    } else {
                        self.act(ctx, join);
                    }
                } else if let Some(d) = &e.device {
                    self.act(ctx, Action::ActivateDevice { device: d.clone() });
                }
            }
        }
    }

    fn ask_password(&mut self, action: Action, error: Option<String>) {
        let title = match &action {
            Action::Join { ssid, .. } => ssid.clone(),
            Action::ActivateWithPassword { name, .. } => name.clone(),
            _ => String::new(),
        };
        self.modal = Some(Modal::Password { action, title, password: String::new(), show: false, error });
    }

    pub fn ask_forget(&mut self, e: &Entry) {
        if let Some(uuid) = &e.uuid {
            self.modal = Some(Modal::Forget { uuid: uuid.clone(), name: e.title.clone() });
        }
    }

    /// Opens the QR dialog for a saved Wi-Fi profile and reads its password when it needs one.
    pub fn share(&mut self, ctx: &egui::Context, e: &Entry) {
        let Some(modal) = self.share_modal(e) else { return };
        if let Modal::Share { uuid, password: None, .. } = &modal {
            self.act(ctx, Action::RevealPassword { uuid: uuid.clone() });
        }
        self.modal = Some(modal);
    }

    fn share_modal(&self, e: &Entry) -> Option<Modal> {
        let uuid = e.uuid.clone()?;
        let settings = self.snap.as_ref().and_then(|s| s.settings.get(&uuid)).cloned().unwrap_or_default();
        let auth = share_auth(e, &settings)?;
        let ssid = settings.ssid.clone().or_else(|| e.network.as_ref().map(|n| n.ssid.clone())).unwrap_or_else(|| e.title.clone());
        let known = self.secret.as_ref().filter(|(u, _)| *u == uuid).map(|(_, s)| s.clone());
        let password = if auth.needs_password() { known } else { Some(String::new()) };
        Some(Modal::Share { uuid, ssid, auth, hidden: settings.hidden, password })
    }

    pub fn copied(&mut self, ctx: &egui::Context, what: &str) {
        ctx.copy_text(what.to_string());
        self.toast = Some(Toast { ok: true, title: "Copied".into(), detail: what.to_string(), at: Instant::now() });
    }

    pub fn fail(&mut self, title: &str, detail: &str) {
        self.toast = Some(Toast { ok: false, title: title.into(), detail: detail.into(), at: Instant::now() });
    }

    /// `--connect`: waits for the network to show up, then connects or asks for its password.
    fn connect_asked(&mut self, ctx: &egui::Context) {
        let Some((ssid, since)) = self.connect.clone() else { return };
        let found = self.entries.iter().find(|e| e.network.as_ref().is_some_and(|n| n.ssid == ssid)).cloned();
        match found {
            Some(e) => {
                self.connect = None;
                self.selected = Some(e.key.clone());
                self.scroll_to_selected = true;
                if !matches!(e.state, State::Connected | State::Connecting) {
                    self.toggle(ctx, &e);
                }
            }
            None if since.elapsed() > CONNECT_WAIT => {
                self.connect = None;
                self.fail("Network not found", &ssid);
            }
            None => ctx.request_repaint_after(Duration::from_millis(250)),
        }
    }

    fn take_samples(&mut self) {
        let mut changed = false;
        while let Ok(s) = self.rx.try_recv() {
            if let Some(p) = s.system_theme {
                self.system_palette = p;
            }
            if let Some(shot) = &mut self.shot {
                shot.samples += 1;
                if shot.requested {
                    continue;
                }
            }
            self.hist.add(&s);
            self.snap = Some(s);
            changed = true;
        }
        if !changed {
            return;
        }
        if let Some(s) = &self.snap {
            self.entries = model::entries(s);
        }
        if let Some(title) = &self.select_title
            && let Some(e) = self.entries.iter().find(|e| e.title.contains(title.as_str()))
        {
            self.selected = Some(e.key.clone());
            self.scroll_to_selected = true;
        }
        // A row can change its key, for example when joining a network makes a profile. Selection follows by title.
        if let Some(key) = &self.selected
            && !self.entries.iter().any(|e| &e.key == key)
        {
            let title = match key {
                Key::Ssid(s) | Key::Device(s) => Some(s.clone()),
                Key::Profile(_) => None,
            };
            self.selected = title.and_then(|t| self.entries.iter().find(|e| e.title == t)).map(|e| e.key.clone());
        }
        if self.selected.is_none() {
            self.selected = self.entries.first().map(|e| e.key.clone());
        }
        if let Some(m) = self.open_modal.take() {
            self.screenshot_modal(&m);
        }
    }

    fn take_outcomes(&mut self, ctx: &egui::Context) {
        while let Ok(o) = self.out_rx.try_recv() {
            if let Some(k) = &o.busy_key {
                self.busy.remove(k);
            }
            let _ = self.cmd.send(Cmd::Refresh);
            if let Some((uuid, pw)) = o.secret {
                match &mut self.modal {
                    Some(Modal::Share { uuid: u, password, .. }) if *u == uuid => *password = Some(pw),
                    _ => self.secret = Some((uuid, pw)),
                }
                continue;
            }
            // A failed password read leaves nothing to show in the QR dialog.
            if !o.ok && matches!(self.modal, Some(Modal::Share { password: None, .. })) {
                self.modal = None;
            }
            if let Some(again) = o.ask_password {
                self.ask_password(again, Some(o.detail));
                continue;
            }
            if o.ok && o.title.is_empty() {
                continue;
            }
            self.toast = Some(Toast { ok: o.ok, title: o.title, detail: o.detail, at: Instant::now() });
            ctx.request_repaint();
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.bug.is_open() {
            return;
        }
        if self.modal.is_some() {
            return;
        }
        let typing = ctx.memory(|m| m.focused().is_some());
        let press = |k: K, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        if ctx.memory(|m| m.has_focus(Id::unique(SEARCH_ID))) {
            if press(K::Escape, Modifiers::NONE) {
                self.filter.clear();
                ctx.memory_mut(|m| m.surrender_focus(Id::unique(SEARCH_ID)));
            }
            if press(K::Enter, Modifiers::NONE) || press(K::ArrowDown, Modifiers::NONE) {
                ctx.memory_mut(|m| m.surrender_focus(Id::unique(SEARCH_ID)));
                if let Some(e) = self.visible().first() {
                    self.selected = Some(e.key.clone());
                }
            }
            return;
        }
        if typing {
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
            self.rescan();
        }
        if press(K::Enter, Modifiers::NONE)
            && let Some(e) = self.selected_entry().cloned()
        {
            self.toggle(ctx, &e);
        }
        if press(K::S, Modifiers::NONE)
            && let Some(e) = self.selected_entry().cloned()
        {
            self.share(ctx, &e);
        }
        if (press(K::Delete, Modifiers::NONE) || press(K::Backspace, Modifiers::NONE))
            && let Some(e) = self.selected_entry().cloned()
        {
            self.ask_forget(&e);
        }
        for (k, step) in [(K::ArrowDown, 1), (K::ArrowUp, -1), (K::PageDown, 8), (K::PageUp, -8), (K::Home, -10_000), (K::End, 10_000)] {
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
        let cur = self.selected.as_ref().and_then(|k| rows.iter().position(|e| &e.key == k));
        let next = match cur {
            None => 0,
            Some(i) => (i as isize + step).clamp(0, rows.len() as isize - 1) as usize,
        };
        self.selected = Some(rows[next].key.clone());
        self.scroll_to_selected = true;
        self.secret = None;
        self.dns_edit = None;
    }

    /// `--modal`: opens a dialog for screenshots.
    fn screenshot_modal(&mut self, which: &str) {
        match which {
            "password" => {
                let e = self.entries.iter().find(|e| e.uuid.is_none() && e.network.as_ref().is_some_and(|n| n.security.needs_password()));
                if let Some(n) = e.and_then(|e| e.network.clone()) {
                    self.selected = e.map(|e| e.key.clone());
                    let join = Action::Join { ssid: n.ssid.clone(), security: n.security, password: None, hidden: false };
                    self.ask_password(join, None);
                }
            }
            "join" => self.modal = Some(Modal::JoinHidden { ssid: String::new(), password: String::new(), show: false, open: false }),
            "share" => {
                let e = self.entries.iter().find(|e| e.kind == model::Kind::Wifi && e.uuid.is_some()).cloned();
                if let Some(e) = e {
                    self.selected = Some(e.key.clone());
                    self.modal = self.share_modal(&e);
                    if let Some(Modal::Share { password: p @ None, .. }) = &mut self.modal {
                        *p = Some("correct-horse-battery".into());
                    }
                }
            }
            "forget" => {
                if let Some(e) = self.selected_entry().cloned() {
                    self.ask_forget(&e);
                }
            }
            _ => {}
        }
    }

    fn show_toast(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(toast) = &self.toast else { return };
        let age = toast.at.elapsed().as_secs_f32();
        let life = if toast.ok { 2.5 } else { 6.0 };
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
                parts::float_frame(t).inner_margin(Margin { left: 14, right: 16, top: 10, bottom: 10 }).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let p = ui.painter().clone();
                        let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                        let (ic, c) = if toast.ok { (Icon::Check, t.foam) } else { (Icon::X, t.love) };
                        parts::icon(&p, r.center(), ic, 15.0, c);
                        ui.label(egui::RichText::new(&toast.title).font(theme::font(W::SemiBold, 13.0)).color(t.text));
                        if !toast.detail.is_empty() {
                            ui.add(egui::Label::new(egui::RichText::new(&toast.detail).font(theme::font(W::Medium, 12.0)).color(t.subtle)).truncate());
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
        let need = if self.demo { HISTORY + 2 } else { 3 };
        if !shot.requested && shot.samples >= need && shot.frames >= 10 {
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
        crate::theme::window::title_bar(ui, &t, "Uplink");
        self.take_samples();
        self.connect_asked(&ctx);
        self.take_outcomes(&ctx);
        self.keys(&ctx);
        if !self.busy.is_empty() || self.snap.as_ref().is_some_and(|s| s.scanning) {
            ctx.request_repaint_after(Duration::from_millis(16));
        }

        egui::Frame::NONE.fill(t.base).inner_margin(theme::layout::page_margin(ui)).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            views::show(ui, &t, self);
        });
        if self.theme_menu {
            views::theme_menu::show(&ctx, &t, self);
        }
        self.bug.show(&ctx, &t);
        views::modals::show(&ctx, &t, self);
        self.show_toast(&ctx, &t);
        self.screenshot(&ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
}

/// How a phone signs in to a saved Wi-Fi profile. `None` for other kinds and for 802.1X.
/// NetworkManager names the key management. macOS does not, so the scan result tells, else WPA.
pub fn share_auth(e: &Entry, settings: &model::ProfileSettings) -> Option<Auth> {
    if e.kind != model::Kind::Wifi || e.uuid.is_none() {
        return None;
    }
    if !cfg!(target_os = "macos") {
        return Auth::of(settings.key_mgmt.as_deref());
    }
    match e.network.as_ref().map(|n| n.security) {
        Some(Security::Enterprise) => None,
        Some(Security::Open | Security::Enhanced) => Some(Auth::Open),
        Some(Security::Wep) => Some(Auth::Wep),
        _ => Some(Auth::Wpa),
    }
}

/// Used by the join dialog: a hidden network's security is unknown until it answers.
pub fn hidden_security(open: bool) -> Security {
    if open { Security::Open } else { Security::Personal }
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
