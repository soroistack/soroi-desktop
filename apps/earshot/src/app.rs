use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, ColorImage, CornerRadius, CursorIcon, Frame, Id, Key, Margin, Modifiers, Order,
    Rect, Sense, Stroke, StrokeKind, Ui, ViewportCommand, pos2, vec2,
};

use crate::audio::{self, Audio, Cmd, Kind, NORM, State, Target};
use crate::settings::Settings;
use crate::theme::parts::{self, Icon};
use crate::theme::{self, Choice, Palette, Theme, W};
use crate::views;

#[derive(Default)]
pub struct Options {
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    pub demo: bool,
    /// Screenshots only: opens a menu ("profiles", "theme", or "output" for the first app's output picker).
    pub menu: Option<String>,
    /// Screenshots only: shows the channel sliders of the first output.
    pub channels: bool,
    /// Screenshots only: puts the pointer here, in points, to show hover states.
    pub pointer: Option<egui::Pos2>,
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
                "--demo" => o.demo = true,
                "--menu" => o.menu = Some(value()?),
                "--channels" => o.channels = true,
                "--pointer" => {
                    let v = value()?;
                    let (x, y) = v.split_once(',').ok_or("--pointer needs x,y")?;
                    let n = |s: &str| {
                        s.trim()
                            .parse::<f32>()
                            .map_err(|_| "--pointer needs numbers".to_string())
                    };
                    o.pointer = Some(egui::pos2(n(x)?, n(y)?));
                }
                _ => return Err(format!("unknown argument {a}")),
            }
        }
        Ok(o)
    }
}

/// One row of a dropdown menu. A row without a command is a group heading.
#[derive(Clone)]
pub struct Item {
    pub label: String,
    pub note: String,
    pub enabled: bool,
    pub selected: bool,
    pub cmd: Option<Cmd>,
}

/// The open dropdown. Only one menu is open at a time.
pub struct Menu {
    pub key: Id,
    pub anchor: Rect,
    pub width: f32,
    pub items: Vec<Item>,
}

struct Shot {
    path: PathBuf,
    frames: usize,
    requested: bool,
    image: Arc<Mutex<Option<Arc<ColorImage>>>>,
    started: Instant,
    menu: Option<String>,
    pointer: Option<egui::Pos2>,
}

pub struct App {
    audio: Audio,
    pub s: State,
    pub settings: Settings,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub theme_menu: bool,
    pub bug: soroi_desktop_report::BugDialog,
    /// Where the top bar drew the theme button this frame. The menu opens under it.
    pub theme_button: Rect,
    pub menu: Option<Menu>,
    /// Screenshots only: the menu to open when the page draws its button.
    pub open_request: Option<String>,
    /// Controls that show one slider per channel.
    pub expanded: HashSet<Target>,
    /// Volumes the user set that the server has not confirmed yet. They win over the server's values, so a drag does not jump back.
    pending: HashMap<Target, (Vec<u32>, Instant)>,
    /// Meter levels as drawn. They fall slowly after a peak.
    meters: HashMap<Target, f32>,
    last_frame: Instant,
    dt: f32,
    shot: Option<Shot>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        // Screenshots start from the defaults, so they never show this machine's saved choices.
        let mut settings = if opts.screenshot.is_some() {
            Settings::default()
        } else {
            Settings::load()
        };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let audio = if opts.demo {
            Audio::demo()
        } else {
            Audio::connect(cc.egui_ctx.clone())
        };
        let mut expanded = HashSet::new();
        if opts.channels && opts.demo {
            expanded.insert(Target {
                kind: Kind::Sink,
                index: audio::demo::state().sinks[0].index,
            });
        }
        let shot = opts.screenshot.map(|path| Shot {
            path,
            frames: 0,
            requested: false,
            image: Arc::new(Mutex::new(None)),
            started: Instant::now(),
            menu: opts.menu.clone(),
            pointer: opts.pointer,
        });
        App {
            audio,
            s: State::default(),
            settings,
            system_palette: theme::detect_system(),
            applied: None,
            theme_menu: false,
            bug: Default::default(),
            theme_button: Rect::NOTHING,
            menu: None,
            open_request: None,
            expanded,
            pending: HashMap::new(),
            meters: HashMap::new(),
            last_frame: Instant::now(),
            dt: 0.0,
            shot,
        }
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

    pub fn send(&self, cmd: Cmd) {
        self.audio.send(cmd);
    }

    pub fn set_volume(&mut self, t: Target, v: Vec<u32>) {
        self.pending.insert(t, (v.clone(), Instant::now()));
        if let Some(vol) = volume_mut(&mut self.s, t) {
            *vol = v.clone();
        }
        self.audio.send(Cmd::Volume(t, v));
    }

    /// The level to draw for `t`, from 0 to 1. It rises at once and falls at 1.6 per second.
    pub fn meter(&mut self, ctx: &egui::Context, t: Target) -> f32 {
        let raw = self.s.peak(t).sqrt();
        let prev = self.meters.get(&t).copied().unwrap_or(0.0);
        let shown = raw.max(prev - self.dt * 1.6).max(0.0);
        self.meters.insert(t, shown);
        if shown > 0.001 {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
        shown
    }

    /// Opens the menu `key` under `anchor`, or closes it if it is open.
    pub fn toggle_menu(&mut self, key: Id, anchor: Rect, width: f32, items: Vec<Item>) {
        self.theme_menu = false;
        if self.menu.as_ref().is_some_and(|m| m.key == key) {
            self.menu = None;
        } else {
            self.menu = Some(Menu {
                key,
                anchor,
                width,
                items,
            });
        }
    }

    /// Keeps an open menu in step with its button and with the latest server state.
    pub fn update_menu(&mut self, key: Id, anchor: Rect, items: impl FnOnce() -> Vec<Item>) {
        if let Some(m) = &mut self.menu
            && m.key == key
        {
            m.anchor = anchor;
            m.items = items();
        }
    }

    pub fn menu_open(&self, key: Id) -> bool {
        self.menu.as_ref().is_some_and(|m| m.key == key)
    }

    fn take_state(&mut self) {
        self.s = self.audio.snapshot();
        self.pending
            .retain(|_, (_, at)| at.elapsed() < Duration::from_millis(700));
        for (t, (v, _)) in &self.pending {
            if let Some(vol) = volume_mut(&mut self.s, *t) {
                *vol = v.clone();
            }
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.bug.is_open() {
            return;
        }
        let press = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if press(Key::Escape) {
            self.menu = None;
            self.theme_menu = false;
        }
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        let Some(sink) = self
            .s
            .sinks
            .iter()
            .find(|d| d.name == self.s.default_sink)
            .cloned()
        else {
            return;
        };
        let t = Target {
            kind: Kind::Sink,
            index: sink.index,
        };
        let step = NORM as i64 / 20;
        for (k, dir) in [
            (Key::ArrowUp, 1),
            (Key::ArrowDown, -1),
            (Key::Plus, 1),
            (Key::Equals, 1),
            (Key::Minus, -1),
        ] {
            if press(k) {
                let now = audio::level(&sink.volume) as i64;
                // Rounds to the next 5 percent step, so 63 percent goes to 65 or 60.
                let next = if dir > 0 {
                    (now / step + 1) * step
                } else {
                    ((now + step - 1) / step - 1) * step
                };
                let next = next.clamp(0, NORM as i64 * 3 / 2) as u32;
                self.set_volume(t, audio::scale(&sink.volume, next));
            }
        }
        if press(Key::M) {
            self.send(Cmd::Mute(t, !sink.muted));
        }
    }

    fn show_menu(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(menu) = &self.menu else { return };
        let anchor = menu.anchor;
        let width = menu.width;
        let screen = ctx.content_rect();
        // Opens to the left when there is no room to the right.
        let (pivot, x) = if anchor.left() + width > screen.right() - 12.0 {
            (Align2::RIGHT_TOP, anchor.right())
        } else {
            (Align2::LEFT_TOP, anchor.left())
        };
        let mut pick = None;
        let area = egui::Area::new(Id::unique("menu"))
            .order(Order::Foreground)
            .pivot(pivot)
            .fixed_pos(pos2(x, anchor.bottom() + 6.0))
            .show(ctx, |ui| {
                parts::float_frame(t)
                    .inner_margin(Margin::same(6))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for (i, item) in menu.items.iter().enumerate() {
                            if menu_row(ui, t, item, width, i == 0).clicked() {
                                pick = item.cmd.clone();
                            }
                        }
                    });
            });
        if let Some(cmd) = pick {
            self.send(cmd);
            self.menu = None;
            return;
        }
        if clicked_outside(ctx, area.response.rect, anchor) {
            self.menu = None;
        }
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
            self.settings.save();
        }
        if reports.toggled {
            self.settings.crash_reports = crash;
            self.settings.save();
        }
        if reports.report {
            self.bug.open();
            self.theme_menu = false;
        }
        if clicked_outside(ctx, area.response.rect, anchor) {
            self.theme_menu = false;
        }
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        shot.frames += 1;
        // Opens the asked menu once the page has drawn its buttons.
        if shot.frames == 4 {
            match shot.menu.as_deref() {
                Some("theme") => self.theme_menu = true,
                Some(m) => self.open_request = Some(m.to_string()),
                None => {}
            }
        }
        let Some(shot) = &mut self.shot else { return };
        if !shot.requested && shot.frames >= 30 {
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
        if let Some(pos) = self.shot.as_ref().and_then(|s| s.pointer) {
            raw_input.events.push(egui::Event::PointerMoved(pos));
        }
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
        crate::theme::window::title_bar(ui, &t, "Earshot");
        self.dt = self.last_frame.elapsed().as_secs_f32().min(0.1);
        self.last_frame = Instant::now();
        self.take_state();
        self.keys(&ctx);

        Frame::NONE
            .fill(t.base)
            .inner_margin(Margin {
                left: 24,
                right: 24,
                top: 18,
                bottom: 0,
            })
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                views::page::show(ui, &t, self);
            });
        self.show_menu(&ctx, &t);
        if self.theme_menu {
            self.theme_popup(&ctx, &t);
        }
        self.bug.show(&ctx, &t);
        if !self.pending.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        self.screenshot(&ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied
            .unwrap_or(Theme::MAIN)
            .base
            .to_normalized_gamma_f32()
    }
}

fn volume_mut(s: &mut State, t: Target) -> Option<&mut Vec<u32>> {
    match t.kind {
        Kind::Sink => s
            .sinks
            .iter_mut()
            .find(|d| d.index == t.index)
            .map(|d| &mut d.volume),
        Kind::Source => s
            .sources
            .iter_mut()
            .find(|d| d.index == t.index)
            .map(|d| &mut d.volume),
        Kind::Playback => s
            .playback
            .iter_mut()
            .find(|d| d.index == t.index)
            .map(|d| &mut d.volume),
        Kind::Record => s
            .record
            .iter_mut()
            .find(|d| d.index == t.index)
            .map(|d| &mut d.volume),
    }
}

/// True when this frame has a click outside the menu and outside the button that opened it.
fn clicked_outside(ctx: &egui::Context, menu: Rect, button: Rect) -> bool {
    ctx.input(|i| i.pointer.any_click())
        && ctx
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|pos| !menu.contains(pos) && !button.contains(pos))
}

/// The palette when the desktop names no known theme: Rosé Pine in dark mode, Dawn in light mode.
fn fallback(ctx: &egui::Context) -> Palette {
    match ctx.system_theme() {
        Some(egui::Theme::Light) => Palette::RosePineDawn,
        _ => Palette::RosePine,
    }
}

fn menu_row(ui: &mut Ui, t: &Theme, item: &Item, width: f32, first: bool) -> egui::Response {
    if item.cmd.is_none() && !item.selected {
        // A group heading. Headings after the first get space above them.
        let h = if first { 26.0 } else { 34.0 };
        let (rect, resp) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
        let p = ui.painter();
        parts::text(
            p,
            pos2(rect.min.x + 10.0, rect.max.y - 13.0),
            Align2::LEFT_CENTER,
            &item.label,
            W::SemiBold,
            12.0,
            t.subtle,
        );
        return resp;
    }
    let sense = if item.enabled && !item.selected {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 34.0), sense);
    let resp = if sense == Sense::click() {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    };
    let p = ui.painter();
    if item.selected {
        p.rect_filled(rect, CornerRadius::same(6), Theme::tint(t.iris, 0.12));
    } else if resp.hovered() && item.enabled {
        p.rect_filled(rect, CornerRadius::same(6), t.hl_med.gamma_multiply(0.7));
    }
    let c = if item.selected {
        t.iris
    } else if item.enabled {
        t.text
    } else {
        t.muted
    };
    let right = rect.max.x - 34.0;
    let note_w = if item.note.is_empty() {
        0.0
    } else {
        parts::text_size(p, &item.note, W::Medium, 11.0).x + 12.0
    };
    let label = parts::fit(
        p,
        &item.label,
        W::Medium,
        13.0,
        right - rect.min.x - 12.0 - note_w,
    );
    let r = parts::text(
        p,
        pos2(rect.min.x + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        &label,
        W::Medium,
        13.0,
        c,
    );
    if !item.note.is_empty() {
        parts::text(
            p,
            pos2(r.max.x + 8.0, rect.center().y + 0.5),
            Align2::LEFT_CENTER,
            &item.note,
            W::Medium,
            11.0,
            t.muted,
        );
    }
    if item.selected {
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
    let x = chip.max.x + 12.0;
    let name_c = if on { t.iris } else { t.text };
    let r = parts::text(
        p,
        pos2(x, rect.center().y),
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
