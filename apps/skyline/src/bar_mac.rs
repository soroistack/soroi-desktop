//! The bar on macOS: a borderless window along the top or bottom edge that stays above other windows.
//! It draws the same pixmap as the Wayland bar. macOS reserves no room for it, so maximized windows
//! go under it, and it leaves the Dock and the app switcher alone.

use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage, PointerButton, TextureHandle, TextureOptions, pos2, vec2};

pub use crate::format::clock_text;
use crate::model::{Model, Update};
use crate::render::{Hit, Hover, Painter, Target};
pub use crate::settings::Options;
use crate::settings::{Button, Module, Settings};
use crate::sources::{self, Refresh, mac};
use crate::{demo, format};

struct Bar {
    settings: Settings,
    painter: Painter,
    model: Model,
    rx: Receiver<Update>,
    refresh: Option<Refresh>,
    demo: bool,
    hits: Vec<Hit>,
    hover: Option<Target>,
    tex: Option<TextureHandle>,
    /// What the texture shows, so an unchanged frame reuses it.
    drawn: Option<(Model, Option<Target>, u32, u32)>,
    last_tick: Instant,
    ticks: u32,
    placed: bool,
}

impl Bar {
    fn tick(&mut self) {
        if self.last_tick.elapsed() < Duration::from_secs(1) {
            return;
        }
        self.last_tick = Instant::now();
        self.ticks += 1;
        self.model.clock = clock_text(&self.settings.clock_format);
        if !self.demo && self.ticks.is_multiple_of(5) && self.settings.shows(Module::Battery) {
            self.model.battery = mac::battery();
        }
    }

    fn click(&mut self, target: Target, b: Button) {
        let Target::Module(m) = target else { return };
        if let Some(cmd) = self.settings.command(m, b) {
            let again = match (m, &self.refresh) {
                (Module::Updates, Some(r)) => Some(r.updates.clone()),
                (Module::Clock | Module::Calendar, Some(r)) => Some(r.agenda.clone()),
                _ => None,
            };
            let done: Option<Box<dyn FnOnce() + Send>> = again.map(|tx| {
                Box::new(move || {
                    let _ = tx.send(());
                }) as Box<dyn FnOnce() + Send>
            });
            sources::run_shell(&cmd, done);
            return;
        }
        match (m, b) {
            (Module::Network, Button::Left) => self.model.show_speed = !self.model.show_speed,
            (Module::Battery, Button::Left) => self.model.show_time = !self.model.show_time,
            (Module::Volume, Button::Left) => mac::toggle_mute(),
            (Module::Notifications, Button::Left) => mac::toggle_pause(),
            _ => {}
        }
    }

    /// Fills the screen width and sticks to the top edge, under the menu bar, or to the bottom.
    fn place(&mut self, ctx: &egui::Context) {
        let Some(size) = ctx.input(|i| i.viewport().monitor_size) else { return };
        let h = self.painter.bar_height() as f32;
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(size.x, h)));
        let y = if self.settings.bottom { size.y - h } else { 0.0 };
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos2(0.0, y)));
        self.placed = true;
    }
}

impl eframe::App for Bar {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.placed {
            self.place(&ctx);
        }
        while let Ok(u) = self.rx.try_recv() {
            if !matches!(u, Update::Menu(_)) {
                self.model.apply(u);
            }
        }
        self.tick();
        let rect = ui.max_rect();
        let scale = ctx.pixels_per_point();
        let width = rect.width().round() as u32;
        let pointer = ctx.input(|i| i.pointer.hover_pos()).filter(|p| rect.contains(*p));
        let at = |hits: &[Hit], x: f32| hits.iter().find(|h| x >= h.x0 && x < h.x1).map(|h| h.target.clone());
        self.hover = pointer.and_then(|p| at(&self.hits, p.x - rect.min.x));
        let key = (self.model.clone(), self.hover.clone(), width, (scale * 100.0) as u32);
        if self.drawn.as_ref() != Some(&key) {
            let (pm, hits) =
                self.painter.bar(&self.model, &self.settings, "macos", width, scale, &Hover(self.hover.clone()));
            let img = ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
            match &mut self.tex {
                Some(t) => t.set(img, TextureOptions::LINEAR),
                None => self.tex = Some(ctx.load_texture("bar", img, TextureOptions::LINEAR)),
            }
            self.hits = hits;
            self.drawn = Some(key);
        }
        let resp = ui.allocate_rect(rect, egui::Sense::click());
        if let Some(t) = &self.tex {
            ui.painter().image(
                t.id(),
                rect,
                egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                egui::Color32::WHITE,
            );
        }
        if let Some(p) = pointer {
            let x = p.x - rect.min.x;
            for (btn, b) in [
                (PointerButton::Primary, Button::Left),
                (PointerButton::Secondary, Button::Right),
                (PointerButton::Middle, Button::Middle),
            ] {
                if ctx.input(|i| i.pointer.button_clicked(btn))
                    && let Some(t) = at(&self.hits, x)
                {
                    self.click(t, b);
                }
            }
            let scroll = ctx.input(|i| i.smooth_scroll_delta.y);
            if scroll.abs() > 4.0 && self.hover == Some(Target::Module(Module::Volume)) {
                mac::change_volume(if scroll > 0.0 { 5 } else { -5 });
            }
            if let Some(lines) = self.hover.as_ref().and_then(|t| format::tooltip(&self.model, t)) {
                resp.on_hover_text(lines.join("\n"));
            }
        }
        ctx.request_repaint_after(Duration::from_millis(250));
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }
}

/// Keeps the bar out of the Dock and the app switcher.
fn accessory() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    if let Some(mtm) = MainThreadMarker::new() {
        NSApplication::sharedApplication(mtm).setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    }
}

pub fn run(settings: Settings, opts: Options) -> Result<(), Box<dyn std::error::Error>> {
    let painter = Painter::new(&settings.palette(), settings.font.as_deref(), settings.font_size);
    let (tx, rx) = mpsc::channel();
    let (model, refresh) = if opts.demo {
        (demo::model(), None)
    } else {
        let m = Model { battery: settings.shows(Module::Battery).then(mac::battery).flatten(), ..Default::default() };
        (m, Some(sources::start(&settings, &tx)))
    };
    let h = painter.bar_height() as f32;
    let viewport = egui::ViewportBuilder::default()
        .with_title("Skyline")
        .with_decorations(false)
        .with_resizable(false)
        .with_transparent(true)
        .with_window_level(egui::WindowLevel::AlwaysOnTop)
        .with_inner_size([1440.0, h])
        .with_position([0.0, 0.0]);
    let native = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        "Skyline",
        native,
        Box::new(move |_cc| {
            accessory();
            Ok(Box::new(Bar {
                settings,
                painter,
                model,
                rx,
                refresh,
                demo: opts.demo,
                hits: Vec::new(),
                hover: None,
                tex: None,
                drawn: None,
                last_tick: Instant::now() - Duration::from_secs(2),
                ticks: 0,
                placed: false,
            }))
        }),
    )
    .map_err(|e| e.to_string().into())
}
