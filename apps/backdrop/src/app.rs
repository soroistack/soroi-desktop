use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, NaiveTime, TimeZone};
use eframe::egui::{
    self, Align2, ColorImage, CornerRadius, CursorIcon, Id, Key, Margin, Modifiers, Order, Rect,
    Sense, Stroke, StrokeKind, Ui, ViewportCommand, pos2, vec2,
};

use crate::backend::Effect;
use crate::library::{self, Image, Set};
use crate::settings::{Mode, Picture, Settings};
use crate::theme::parts::{self, Icon};
use crate::theme::{self, Choice, Palette, Theme, W};
use crate::thumbs::Thumbs;
use crate::{backend, views};
use crate::{builtin, rotation};

#[derive(Default)]
pub struct Options {
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    /// Pretends the clock shows this time, to check the rotation.
    pub at: Option<NaiveTime>,
    /// Screenshots only: the set to show.
    pub view: Option<String>,
    /// Screenshots only: opens the theme menu.
    pub menu: bool,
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
                "--at" => o.at = Some(parse_at(&value()?)?),
                "--view" => o.view = Some(value()?),
                "--menu" => o.menu = value()? == "theme",
                _ => return Err(format!("unknown argument {a}")),
            }
        }
        Ok(o)
    }
}

pub fn parse_at(v: &str) -> Result<NaiveTime, String> {
    NaiveTime::parse_from_str(v, "%H:%M").map_err(|_| "--at needs a time like 14:30".to_string())
}

/// Today at `at`, or the real time.
pub fn now(at: Option<NaiveTime>) -> DateTime<Local> {
    at.and_then(|t| {
        Local
            .from_local_datetime(&Local::now().date_naive().and_time(t))
            .earliest()
    })
    .unwrap_or_else(Local::now)
}

struct Shot {
    path: PathBuf,
    frames: usize,
    requested: bool,
    image: Arc<Mutex<Option<Arc<ColorImage>>>>,
    started: Instant,
    menu: bool,
}

/// The preview shows the new picture with the same effect the screen plays.
pub struct Reveal {
    pub from: PathBuf,
    pub to: PathBuf,
    pub effect: Effect,
    /// Set on the first frame both pictures are loaded.
    pub started: Option<Instant>,
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

pub struct App {
    pub settings: Settings,
    pub sets: Vec<Set>,
    /// The images right in the library folder.
    pub pictures: Vec<Image>,
    pub reveal: Option<Reveal>,
    /// The set on the right side. It can differ from the active set.
    pub view: String,
    /// The image in the large preview. None shows the one that is on now.
    pub preview: Option<PathBuf>,
    pub thumbs: Thumbs,
    pub rotating: bool,
    pub toast: Option<Toast>,
    pub theme_menu: bool,
    pub bug: soroi_desktop_report::BugDialog,
    /// Where the top bar drew the theme button this frame. The menu opens under it.
    pub theme_button: Rect,
    at: Option<NaiveTime>,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    scanned: Instant,
    done_tx: Sender<Result<PathBuf, String>>,
    done_rx: Receiver<Result<PathBuf, String>>,
    painted: Receiver<PathBuf>,
    shot: Option<Shot>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        let mut settings = Settings::load();
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let sets = library::scan_all(&settings.library);
        let pictures = library::loose(&settings.library, settings.link.as_deref());
        let view = opts.view.unwrap_or_else(|| settings.set.clone());
        let (done_tx, done_rx) = channel();
        let painted = paint_builtins(&cc.egui_ctx);
        let shot = opts.screenshot.map(|path| Shot {
            path,
            frames: 0,
            requested: false,
            image: Arc::new(Mutex::new(None)),
            started: Instant::now(),
            menu: opts.menu,
        });
        App {
            settings,
            sets,
            pictures,
            reveal: None,
            view,
            preview: None,
            thumbs: Thumbs::new(&cc.egui_ctx),
            rotating: rotation::daemon_running(),
            toast: None,
            theme_menu: false,
            bug: Default::default(),
            theme_button: Rect::NOTHING,
            at: opts.at,
            system_palette: theme::detect_system(),
            applied: None,
            scanned: Instant::now(),
            done_tx,
            done_rx,
            painted,
            shot,
        }
    }

    pub fn now(&self) -> DateTime<Local> {
        now(self.at)
    }

    pub fn view_set(&self) -> Option<&Set> {
        self.sets.iter().find(|s| s.name == self.view)
    }

    /// The image that is on now: the picture, or the active set's image for this time.
    pub fn on_now(&self) -> Option<PathBuf> {
        rotation::plan(&self.settings, self.now())
            .ok()
            .map(|p| p.image)
    }

    pub fn palette(&self, ctx: &egui::Context) -> Palette {
        match self.settings.theme {
            Choice::Fixed(p) => p,
            Choice::System => self.system_palette(ctx),
        }
    }

    fn system_palette(&self, ctx: &egui::Context) -> Palette {
        self.system_palette.unwrap_or_else(|| fallback(ctx))
    }

    pub fn use_set(&mut self, name: &str) {
        self.settings.set = name.to_string();
        self.settings.mode = Mode::Timed;
        self.preview = None;
        self.commit(Effect::Fade);
    }

    /// Switches between one picture and a timed set. A new user gets the first built-in set.
    pub fn set_mode(&mut self, mode: Mode) {
        if self.settings.mode == mode {
            return;
        }
        let from = self.on_now();
        self.settings.mode = mode;
        if mode == Mode::Timed
            && library::find(&self.settings.library, &self.settings.set).is_none()
        {
            self.settings.set = builtin::SETS[0].to_string();
        }
        if mode == Mode::Timed {
            self.view = self.settings.set.clone();
        }
        self.preview = None;
        self.start_reveal(from);
        self.commit(self.settings.effect);
        // A timed set needs the rotation to change on time.
        if mode == Mode::Timed && !self.rotating && self.shot.is_none() {
            self.start_rotation();
        }
    }

    pub fn set_picture(&mut self, picture: Picture) {
        if self.settings.mode == Mode::Picture && self.settings.picture == picture {
            return;
        }
        let from = self.on_now();
        self.settings.picture = picture;
        self.settings.mode = Mode::Picture;
        self.preview = None;
        self.start_reveal(from);
        self.commit(self.settings.effect);
    }

    pub fn set_effect(&mut self, effect: Effect) {
        self.settings.effect = effect;
        if self.shot.is_none() {
            self.settings.save();
        }
    }

    pub fn set_every(&mut self, minutes: u32) {
        self.settings.every = minutes;
        self.commit(Effect::Fade);
    }

    fn start_reveal(&mut self, from: Option<PathBuf>) {
        let (Some(from), Some(to)) = (from, self.on_now()) else {
            return;
        };
        if from != to {
            self.reveal = Some(Reveal {
                from,
                to,
                effect: self.settings.effect,
                started: None,
            });
        }
    }

    /// Saves the settings and shows the planned image on a thread, so the UI never waits.
    fn commit(&mut self, effect: Effect) {
        if self.shot.is_some() {
            return;
        }
        self.settings.save();
        let plan = rotation::plan(&self.settings, self.now());
        let link = self.settings.link.clone();
        let tx = self.done_tx.clone();
        std::thread::spawn(move || {
            let r = plan
                .and_then(|p| backend::apply(&p.image, link.as_deref(), effect).map(|()| p.image));
            let _ = tx.send(r);
        });
    }

    /// Starts `backdrop --daemon` as a LaunchAgent, so it also runs after the next login.
    #[cfg(target_os = "macos")]
    pub fn start_rotation(&mut self) {
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("backdrop"));
        let exe = exe.to_string_lossy();
        match soroi_desktop_mac::install_launch_agent("dev.soroi.backdrop", &[&exe, "--daemon"]) {
            Ok(()) => {
                self.rotating = true;
                self.say("Rotation started", false);
            }
            Err(e) => self.say(&format!("Cannot start the rotation: {e}"), true),
        }
    }

    /// Starts `backdrop --daemon`, which draws the wallpaper.
    #[cfg(not(target_os = "macos"))]
    pub fn start_rotation(&mut self) {
        match rotation::spawn_daemon() {
            Ok(()) => {
                self.rotating = true;
                self.say("Rotation started", false);
            }
            Err(e) => self.say(&format!("Cannot start the rotation: {e}"), true),
        }
    }

    pub fn open_folder(&mut self) {
        let dir = match (self.settings.mode, self.view_set()) {
            (Mode::Timed, Some(s)) if !s.builtin => s.path.clone(),
            _ => self.settings.library.clone(),
        };
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.say(&format!("Cannot make {}: {e}", dir.display()), true);
            return;
        }
        if let Err(e) = std::process::Command::new(if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        })
        .arg(&dir)
        .spawn()
        {
            self.say(&format!("Cannot open {}: {e}", dir.display()), true);
        }
    }

    pub fn rescan(&mut self) {
        self.sets = library::scan_all(&self.settings.library);
        self.pictures = library::loose(&self.settings.library, self.settings.link.as_deref());
        self.thumbs.clear();
        self.scanned = Instant::now();
    }

    pub fn say(&mut self, text: &str, error: bool) {
        self.toast = Some(Toast {
            text: text.to_string(),
            error,
            at: Instant::now(),
        });
    }

    /// Picks up new and removed folders and the rotation state every few seconds.
    fn refresh(&mut self, ctx: &egui::Context) {
        if self.scanned.elapsed() > Duration::from_secs(3) {
            let sets = library::scan_all(&self.settings.library);
            if sets != self.sets {
                self.sets = sets;
            }
            let pictures = library::loose(&self.settings.library, self.settings.link.as_deref());
            if pictures != self.pictures {
                self.pictures = pictures;
            }
            self.rotating = rotation::daemon_running();
            self.scanned = Instant::now();
        }
        while let Ok(r) = self.done_rx.try_recv() {
            if let Err(e) = r {
                self.say(&e, true);
            }
        }
        while let Ok(path) = self.painted.try_recv() {
            self.thumbs.forget(&path);
        }
        ctx.request_repaint_after(Duration::from_secs(3));
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.bug.is_open() {
            return;
        }
        let press = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if press(Key::Escape) {
            self.theme_menu = false;
            self.preview = None;
        }
        let step = if press(Key::ArrowRight) {
            1
        } else if press(Key::ArrowLeft) {
            -1
        } else {
            return;
        };
        if self.settings.mode != Mode::Timed {
            return;
        }
        let Some(set) = self.view_set() else { return };
        let current = self.preview.clone().or_else(|| {
            set.images
                .get(set.index_at(self.now(), self.settings.every))
                .map(|i| i.path.clone())
        });
        let i = set
            .images
            .iter()
            .position(|i| Some(&i.path) == current.as_ref())
            .unwrap_or(0);
        let n = set.images.len() as i64;
        let next = (i as i64 + step).rem_euclid(n) as usize;
        self.preview = Some(set.images[next].path.clone());
    }

    fn show_toast(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(toast) = &self.toast else { return };
        if toast.at.elapsed() > Duration::from_secs(4) {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        let screen = ctx.content_rect();
        egui::Area::new(Id::unique("toast"))
            .order(Order::Foreground)
            .pivot(Align2::CENTER_BOTTOM)
            .fixed_pos(pos2(screen.center().x, screen.bottom() - 20.0))
            .show(ctx, |ui| {
                ui.set_max_width(screen.width() - 24.0);
                parts::float_frame(t)
                    .inner_margin(Margin::symmetric(14, 9))
                    .show(ui, |ui| {
                        let c = if toast.error {
                            t.readable(t.love, t.overlay)
                        } else {
                            t.text
                        };
                        ui.label(
                            egui::RichText::new(&toast.text)
                                .font(theme::font(W::Medium, 13.0))
                                .color(c),
                        );
                    });
            });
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
                parts::float_frame(t)
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        let p = ui.painter().clone();
                        let (head, _) = ui.allocate_exact_size(vec2(300.0, 30.0), Sense::hover());
                        parts::text(
                            &p,
                            head.left_center() + vec2(10.0, 0.0),
                            Align2::LEFT_CENTER,
                            "Theme",
                            W::SemiBold,
                            13.0,
                            t.text,
                        );
                        let note = if detected {
                            format!("{}, from GTK", system.label())
                        } else {
                            format!(
                                "{} for {} mode",
                                system.label(),
                                if system.theme().dark { "dark" } else { "light" }
                            )
                        };
                        if theme_row(
                            ui,
                            t,
                            &system.theme(),
                            "System",
                            &note,
                            current == Choice::System,
                        )
                        .clicked()
                        {
                            pick = Some(Choice::System);
                        }
                        let (sep, _) = ui.allocate_exact_size(vec2(300.0, 9.0), Sense::hover());
                        p.hline(
                            sep.x_range().shrink(8.0),
                            sep.center().y,
                            Stroke::new(1.0, t.hl_med),
                        );
                        for palette in Palette::ALL {
                            let note = if palette.theme().dark {
                                "Dark"
                            } else {
                                "Light"
                            };
                            let on = current == Choice::Fixed(palette);
                            if theme_row(ui, t, &palette.theme(), palette.label(), note, on)
                                .clicked()
                            {
                                pick = Some(Choice::Fixed(palette));
                            }
                        }
                        let (sep, _) = ui.allocate_exact_size(vec2(300.0, 9.0), Sense::hover());
                        p.hline(sep.x_range().shrink(8.0), sep.center().y, Stroke::new(1.0, t.hl_med));
                        reports = soroi_desktop_report::rows(ui, t, &mut crash, 300.0);
                    });
            });
        if let Some(c) = pick {
            self.settings.theme = c;
            if self.shot.is_none() {
                self.settings.save();
            }
        }
        if reports.toggled {
            self.settings.crash_reports = crash;
            if self.shot.is_none() {
                self.settings.save();
            }
        }
        if reports.report {
            self.bug.open();
            self.theme_menu = false;
        }
        let outside = ctx.input(|i| i.pointer.any_click())
            && ctx
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|pos| !area.response.rect.contains(pos) && !anchor.contains(pos));
        if outside {
            self.theme_menu = false;
        }
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        shot.frames += 1;
        if shot.frames == 4 && shot.menu {
            self.theme_menu = true;
        }
        let Some(shot) = &mut self.shot else { return };
        // Waits for the thumbnails, or 10 seconds at most.
        let loaded = shot.frames >= 30 && shot.started.elapsed() > Duration::from_millis(1500);
        if !shot.requested && (loaded || shot.started.elapsed() > Duration::from_secs(10)) {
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
        crate::theme::window::title_bar(ui, &t, "Backdrop");
        self.thumbs.poll(&ctx);
        self.refresh(&ctx);
        self.keys(&ctx);

        egui::Frame::NONE
            .fill(t.base)
            .inner_margin(Margin {
                bottom: 0,
                ..theme::layout::page_margin(ui)
            })
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                views::page::show(ui, &t, self);
            });
        if self.theme_menu {
            self.theme_popup(&ctx, &t);
        }
        self.bug.show(&ctx, &t);
        self.show_toast(&ctx, &t);
        self.screenshot(&ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied
            .unwrap_or(Theme::MAIN)
            .base
            .to_normalized_gamma_f32()
    }
}

/// Paints the built-in wallpapers that are not on disk yet, one at a time, and sends each path.
fn paint_builtins(ctx: &egui::Context) -> Receiver<PathBuf> {
    let (tx, rx) = channel();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        builtin::prune();
        for path in builtin::all() {
            if path.exists() {
                continue;
            }
            match builtin::ensure(&path) {
                Ok(()) => {
                    if tx.send(path).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
                Err(e) => eprintln!("backdrop: {e}"),
            }
        }
    });
    rx
}

/// The palette when the desktop names no known theme: Rosé Pine in dark mode, Dawn in light mode.
fn fallback(ctx: &egui::Context) -> Palette {
    match ctx.system_theme() {
        Some(egui::Theme::Light) => Palette::RosePineDawn,
        _ => Palette::RosePine,
    }
}

fn theme_row(
    ui: &mut Ui,
    t: &Theme,
    swatch: &Theme,
    label: &str,
    note: &str,
    on: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(300.0, 40.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    if on {
        p.rect_filled(rect, CornerRadius::same(6), Theme::tint(t.iris, 0.12));
    } else if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(6), t.hl_med.gamma_multiply(0.7));
    }
    let chip = Rect::from_min_size(
        pos2(rect.min.x + 10.0, rect.center().y - 11.0),
        vec2(40.0, 22.0),
    );
    p.rect(
        chip,
        CornerRadius::same(6),
        swatch.base,
        Stroke::new(1.0, t.hl_med),
        StrokeKind::Inside,
    );
    for (i, c) in [swatch.iris, swatch.foam, swatch.love]
        .into_iter()
        .enumerate()
    {
        p.circle_filled(
            pos2(chip.min.x + 10.0 + i as f32 * 10.0, chip.center().y),
            3.5,
            c,
        );
    }
    let name_c = if on { t.iris } else { t.text };
    let r = parts::text(
        p,
        pos2(chip.max.x + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        W::SemiBold,
        13.0,
        name_c,
    );
    parts::text(
        p,
        pos2(r.max.x + 8.0, rect.center().y + 0.5),
        Align2::LEFT_CENTER,
        note,
        W::Medium,
        11.0,
        t.muted,
    );
    if on {
        parts::icon(
            p,
            pos2(rect.max.x - 16.0, rect.center().y),
            Icon::Check,
            14.0,
            t.iris,
        );
    }
    resp
}

fn save_png(path: &std::path::Path, img: &ColorImage) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let [w, h] = img.size;
    let bytes: Vec<u8> = img
        .pixels
        .iter()
        .flat_map(|c| c.to_srgba_unmultiplied())
        .collect();
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&bytes).map_err(|e| e.to_string())
}
