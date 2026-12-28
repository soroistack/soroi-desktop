use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, ColorImage, Id, Key as K, Margin, Modifiers, Order, Rect, Sense, Ui, ViewportCommand, vec2,
};

use crate::server::{self, Listen};
use crate::settings::Settings;
use crate::store::{self, Mail, Store, Summary};
use crate::theme::parts::{self, Icon};
use crate::theme::{self, Choice, Palette, Theme, W};
use crate::views;

/// "Delete all" asks for a second click within this time.
const ARM_FOR: Duration = Duration::from_secs(4);

#[derive(Default)]
pub struct Options {
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    pub search: Option<String>,
    pub tab: Option<Tab>,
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
                "--search" => o.search = Some(value()?),
                "--tab" => o.tab = Some(Tab::from_key(&value()?).ok_or("unknown tab")?),
                "--theme-menu" => o.theme_menu = true,
                "--demo" => o.demo = true,
                _ => return Err(format!("unknown argument {a}")),
            }
        }
        Ok(o)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Preview,
    Text,
    Html,
    Headers,
    Raw,
}

impl Tab {
    pub const ALL: [Tab; 5] = [Tab::Preview, Tab::Text, Tab::Html, Tab::Headers, Tab::Raw];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Preview => "Preview",
            Tab::Text => "Text",
            Tab::Html => "HTML",
            Tab::Headers => "Headers",
            Tab::Raw => "Source",
        }
    }

    fn from_key(k: &str) -> Option<Tab> {
        Tab::ALL.into_iter().find(|t| t.label().eq_ignore_ascii_case(k) || (k == "raw" && *t == Tab::Raw))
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

/// What the watcher thread sends: the mail list after a change, and the GTK theme.
pub struct Update {
    mails: Option<Vec<Summary>>,
    system_theme: Option<Option<Palette>>,
}

pub struct App {
    rx: Receiver<Update>,
    wake: Sender<()>,
    store: Store,
    pub mails: Vec<Summary>,
    pub loaded: bool,
    pub settings: Settings,
    pub smtp: Listen,
    pub http: Listen,
    pub search: String,
    pub selected: Option<String>,
    /// The selected mail, parsed.
    pub open: Option<Mail>,
    pub preview: Option<crate::preview::Preview>,
    pub tab: Tab,
    pub scroll_to_selected: bool,
    pub focus_search: bool,
    armed: Option<Instant>,
    pub demo: bool,
    /// A login service runs `mailroom --serve`, so mail is caught with the window closed.
    pub background: bool,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub theme_menu: bool,
    pub bug: soroi_desktop_report::BugDialog,
    pub theme_button: Rect,
    toast: Option<Toast>,
    shot: Option<Shot>,
}

pub const SEARCH_ID: &str = "mailroom-search";

/// Polls the folder: the window sees mail that this process or a `--serve` process saved.
fn watch(ctx: egui::Context, dir: PathBuf, tx: Sender<Update>, wake: Receiver<()>) {
    thread::Builder::new()
        .name("watcher".into())
        .spawn(move || {
            let mut st = Store::open(dir);
            let mut seen = None;
            let mut theme_at = Instant::now() - Duration::from_secs(10);
            loop {
                let stamp = st.stamp();
                let mails = (stamp != seen || seen.is_none()).then(|| {
                    seen = stamp;
                    st.list()
                });
                let system_theme = (theme_at.elapsed() > Duration::from_secs(2)).then(|| {
                    theme_at = Instant::now();
                    theme::detect_system()
                });
                if mails.is_some() || system_theme.is_some() {
                    if tx.send(Update { mails, system_theme }).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
                match wake.recv_timeout(Duration::from_millis(400)) {
                    Ok(()) => seen = None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
            }
        })
        .expect("spawn watcher thread");
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        let mut settings = if opts.screenshot.is_some() || opts.demo { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let dir = if opts.demo { crate::demo::folder() } else { store::default_dir() };
        let (tx, rx) = mpsc::channel();
        let (wake, wake_rx) = mpsc::channel();
        watch(cc.egui_ctx.clone(), dir.clone(), tx, wake_rx);
        let mut app = App {
            rx,
            wake,
            store: Store::open(dir),
            mails: Vec::new(),
            loaded: false,
            smtp: Listen::Off,
            http: Listen::Off,
            settings,
            search: opts.search.unwrap_or_default(),
            selected: None,
            open: None,
            preview: None,
            tab: opts.tab.unwrap_or(Tab::Preview),
            scroll_to_selected: false,
            focus_search: false,
            armed: None,
            demo: opts.demo,
            background: !opts.demo && crate::service::installed(),
            system_palette: theme::detect_system(),
            applied: None,
            theme_menu: opts.theme_menu,
            bug: Default::default(),
            theme_button: Rect::NOTHING,
            toast: None,
            shot: opts.screenshot.map(|path| Shot {
                path,
                frames: 0,
                requested: false,
                image: Arc::new(Mutex::new(None)),
                started: Instant::now(),
            }),
        };
        app.listen(&cc.egui_ctx);
        app
    }

    /// Starts the listeners that are not up yet. Demo mode only pretends.
    pub fn listen(&mut self, ctx: &egui::Context) {
        if self.demo {
            self.smtp = Listen::Ours(self.settings.smtp.clone());
            self.http = Listen::Ours(self.settings.http.clone());
            return;
        }
        let dir = self.store.dir().to_path_buf();
        if !self.http.up() {
            self.http = server::http(&self.settings.http, dir.clone());
        }
        if !self.smtp.up() {
            let ctx = ctx.clone();
            let wake = Arc::new(Mutex::new(self.wake.clone()));
            let on_mail = move |_: &str| {
                if let Ok(w) = wake.lock() {
                    let _ = w.send(());
                }
                ctx.request_repaint();
            };
            self.smtp = server::smtp(&self.settings.smtp, &self.settings.http, dir, self.settings.keep, on_mail);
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
        if !self.demo {
            self.settings.save();
        }
    }

    pub fn set_crash_reports(&mut self, on: bool) {
        self.settings.crash_reports = on;
        if !self.demo {
            self.settings.save();
        }
    }

    pub fn visible(&self) -> Vec<&Summary> {
        self.mails.iter().filter(|s| store::matches(s, &self.search)).collect()
    }

    pub fn unread(&self) -> usize {
        self.mails.iter().filter(|s| !s.read).count()
    }

    /// Selects a mail, loads it and marks it read, as opening it in Mailpit does.
    pub fn select(&mut self, id: &str) {
        if self.selected.as_deref() == Some(id) && self.open.is_some() {
            return;
        }
        self.selected = Some(id.to_string());
        self.open = self.store.load(id);
        if self.open.as_ref().is_some_and(|m| !m.summary.read) {
            self.store.set_read(id, true);
            if let Some(s) = self.mails.iter_mut().find(|s| s.id == id) {
                s.read = true;
            }
        }
    }

    fn refresh(&self) {
        let _ = self.wake.send(());
    }

    pub fn toggle_read(&mut self) {
        let Some(id) = self.selected.clone() else { return };
        let Some(s) = self.mails.iter_mut().find(|s| s.id == id) else { return };
        s.read = !s.read;
        self.store.set_read(&id, s.read);
        self.refresh();
    }

    /// Deletes the selected mail and selects the next one in the list.
    pub fn delete_selected(&mut self) {
        let Some(id) = self.selected.clone() else { return };
        let rows: Vec<String> = self.visible().iter().map(|s| s.id.clone()).collect();
        let next = rows
            .iter()
            .position(|r| *r == id)
            .and_then(|i| rows.get(i + 1).or(i.checked_sub(1).and_then(|j| rows.get(j))));
        let next = next.cloned();
        self.store.remove(&id);
        self.mails.retain(|s| s.id != id);
        self.open = None;
        self.selected = None;
        if let Some(n) = next {
            self.select(&n);
            self.scroll_to_selected = true;
        }
        self.refresh();
    }

    /// Turns the login service on or off. Off hands the ports back to this window.
    pub fn set_background(&mut self, ctx: &egui::Context, on: bool) {
        if self.demo {
            self.background = on;
            return;
        }
        match crate::service::set(on) {
            Ok(()) => {
                self.background = on;
                if on {
                    self.toast_ok("Mail is caught with the window closed too", "");
                } else {
                    // The service held the ports that show as shared. This window takes them now.
                    for l in [&mut self.smtp, &mut self.http] {
                        if matches!(l, Listen::Shared(_)) {
                            *l = Listen::Off;
                        }
                    }
                    self.listen(ctx);
                    self.toast_ok("Mail is caught only while this window is open", "");
                }
            }
            Err(e) => self.report(Err(e), "", ""),
        }
    }

    pub fn is_armed(&self) -> bool {
        self.armed.is_some_and(|at| at.elapsed() < ARM_FOR)
    }

    /// The first click arms the button. A second click soon after deletes every mail.
    pub fn delete_all(&mut self) {
        if !self.is_armed() {
            self.armed = Some(Instant::now());
            return;
        }
        self.armed = None;
        let n = self.store.remove_all();
        self.mails.clear();
        self.open = None;
        self.selected = None;
        self.refresh();
        self.toast_ok("Deleted", &crate::format::count(n, "mail"));
    }

    /// Writes the HTML with its images into the cache and opens it in the browser.
    pub fn open_link(&mut self, url: &str) {
        let r = open(url);
        self.report(r, "Opened in the browser", url);
    }

    pub fn open_in_browser(&mut self) {
        let Some(m) = &self.open else { return };
        let page = crate::http::view_html(m);
        let path = cache().join("view").join(format!("{}.html", m.summary.id));
        let r = write(&path, page.as_bytes()).and_then(|()| open(&path.display().to_string()));
        self.report(r, "Opened in the browser", &m.summary.subject.clone());
    }

    pub fn open_part(&mut self, id: usize) {
        let Some(m) = &self.open else { return };
        let Some(p) = m.parts.iter().find(|p| p.id == id) else { return };
        let path = cache().join("files").join(&m.summary.id).join(safe_name(&p.name));
        let r = m
            .part_bytes(id)
            .ok_or("cannot read the part".to_string())
            .and_then(|b| write(&path, &b))
            .and_then(|()| open(&path.display().to_string()));
        let name = p.name.clone();
        self.report(r, "Opened", &name);
    }

    /// Saves an attachment to Downloads without overwriting a file there.
    pub fn save_part(&mut self, id: usize) {
        let Some(m) = &self.open else { return };
        let Some(p) = m.parts.iter().find(|p| p.id == id) else { return };
        let dir = dirs::download_dir().or_else(dirs::home_dir).unwrap_or_else(|| PathBuf::from("."));
        let path = free_path(&dir, &safe_name(&p.name));
        let r = m.part_bytes(id).ok_or("cannot read the part".to_string()).and_then(|b| write(&path, &b));
        self.report(r, "Saved", &path.display().to_string());
    }

    pub fn copied(&mut self, ctx: &egui::Context, what: &str, label: &str) {
        ctx.copy_text(what.to_string());
        self.toast_ok("Copied", label);
    }

    fn report(&mut self, r: Result<(), String>, title: &str, detail: &str) {
        self.toast = Some(match r {
            Ok(()) => Toast { ok: true, title: title.into(), detail: detail.into(), at: Instant::now() },
            Err(e) => Toast { ok: false, title: "Failed".into(), detail: e, at: Instant::now() },
        });
    }

    pub fn toast_ok(&mut self, title: &str, detail: &str) {
        self.toast = Some(Toast { ok: true, title: title.into(), detail: detail.into(), at: Instant::now() });
    }

    fn take_updates(&mut self) {
        while let Ok(u) = self.rx.try_recv() {
            if let Some(p) = u.system_theme {
                self.system_palette = p;
            }
            if let Some(m) = u.mails {
                self.mails = m;
                self.loaded = true;
            }
        }
        let rows = self.visible();
        let keep = self.selected.as_ref().is_some_and(|id| rows.iter().any(|s| &s.id == id));
        if !keep {
            let first = rows.first().map(|s| s.id.clone());
            self.open = None;
            self.selected = None;
            if let Some(id) = first {
                self.select(&id);
            }
        } else if let (Some(m), Some(s)) =
            (&mut self.open, self.selected.as_ref().and_then(|id| self.mails.iter().find(|s| &s.id == id)))
        {
            m.summary.read = s.read;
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
                self.search.clear();
                ctx.memory_mut(|m| m.surrender_focus(search));
            }
            if press(K::Enter, Modifiers::NONE) || press(K::ArrowDown, Modifiers::NONE) {
                ctx.memory_mut(|m| m.surrender_focus(search));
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
                self.search.clear();
                self.armed = None;
            }
        }
        if press(K::Slash, Modifiers::NONE) || press(K::F, Modifiers::COMMAND) {
            self.focus_search = true;
        }
        if press(K::Enter, Modifiers::NONE) || press(K::O, Modifiers::NONE) {
            self.open_in_browser();
        }
        if press(K::Delete, Modifiers::NONE) || press(K::D, Modifiers::NONE) {
            self.delete_selected();
        }
        if press(K::U, Modifiers::NONE) {
            self.toggle_read();
        }
        for (i, k) in [K::Num1, K::Num2, K::Num3, K::Num4, K::Num5].into_iter().enumerate() {
            if press(k, Modifiers::NONE) {
                self.tab = Tab::ALL[i];
            }
        }
        if press(K::ArrowRight, Modifiers::NONE) || press(K::Tab, Modifiers::NONE) {
            let i = Tab::ALL.iter().position(|t| *t == self.tab).unwrap_or(0);
            self.tab = Tab::ALL[(i + 1) % Tab::ALL.len()];
        }
        if press(K::ArrowLeft, Modifiers::NONE) {
            let i = Tab::ALL.iter().position(|t| *t == self.tab).unwrap_or(0);
            self.tab = Tab::ALL[(i + Tab::ALL.len() - 1) % Tab::ALL.len()];
        }
        for (k, step) in [
            (K::ArrowDown, 1),
            (K::J, 1),
            (K::ArrowUp, -1),
            (K::K, -1),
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
        let rows: Vec<String> = self.visible().iter().map(|s| s.id.clone()).collect();
        if rows.is_empty() {
            return;
        }
        let cur = self.selected.as_ref().and_then(|k| rows.iter().position(|s| s == k));
        let next = match cur {
            None => 0,
            Some(i) => (i as isize + step).clamp(0, rows.len() as isize - 1) as usize,
        };
        self.select(&rows[next]);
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
        let ready = self.loaded;
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        shot.frames += 1;
        if !shot.requested && shot.frames >= 12 && ready {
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

    /// The UI pass. main.rs and the offscreen test harness both call it.
    pub fn ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let t = self.palette(&ctx).theme();
        if self.applied != Some(t) {
            let v = t.visuals();
            ctx.set_visuals_of(egui::Theme::Dark, v.clone());
            ctx.set_visuals_of(egui::Theme::Light, v);
            self.applied = Some(t);
        }
        crate::theme::window::title_bar(ui, &t, "Mailroom");
        self.take_updates();
        self.keys(&ctx);
        if self.is_armed() {
            ctx.request_repaint_after(Duration::from_millis(250));
        } else {
            self.armed = None;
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
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        App::ui(self, ui);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
}

fn cache() -> PathBuf {
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("mailroom")
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// A file name from a mail cannot climb out of its folder.
fn safe_name(name: &str) -> String {
    let n: String = name.chars().map(|c| if matches!(c, '/' | '\\' | '\0') { '_' } else { c }).collect();
    let n = n.trim().trim_start_matches('.').to_string();
    if n.is_empty() { "attachment".into() } else { n }
}

/// `name`, or `name (2)`, `name (3)`... when it exists.
fn free_path(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.to_string(), String::new()),
    };
    (2..1000).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).unwrap_or(first)
}

#[cfg(target_os = "macos")]
fn open(target: &str) -> Result<(), String> {
    soroi_desktop_mac::open(target)
}

#[cfg(not(target_os = "macos"))]
fn open(target: &str) -> Result<(), String> {
    use std::os::unix::process::CommandExt;
    let mut cmd = std::process::Command::new("xdg-open");
    cmd.arg(target)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    // Its own session, so closing Mailroom does not close the browser it started.
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let mut child = cmd.spawn().map_err(|e| format!("xdg-open: {e}"))?;
    thread::spawn(move || child.wait());
    Ok(())
}

fn save_png(path: &Path, img: &ColorImage) -> Result<(), String> {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_stay_in_their_folder() {
        assert_eq!(safe_name("../../.bashrc"), "_.._.bashrc");
        assert_eq!(safe_name(".."), "attachment");
        assert_eq!(safe_name("bill.pdf"), "bill.pdf");
    }
}
