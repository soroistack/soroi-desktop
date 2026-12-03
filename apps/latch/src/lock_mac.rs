//! The lock on macOS. macOS has no session lock protocol for other apps, so Latch covers every screen
//! with its own windows above all others. It hides the Dock and the menu bar and turns off app
//! switching, Force Quit and log out until the password is right. PAM checks it as on Linux.

use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Color32, ColorImage, Event, Key as EKey, Rect, TextureHandle, TextureOptions, ViewportBuilder, ViewportId,
    pos2, vec2,
};
use tiny_skia::Pixmap;

use crate::auth::{self, Outcome};
use crate::field::{Action, Field, Key};
use crate::render::{self, Assets};
use crate::settings::Settings;
use crate::{clock, layout};

/// One display, in points from the top-left corner of the main display.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Screen {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CGRect {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGGetActiveDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
    fn CGDisplayBounds(display: u32) -> CGRect;
    fn CGMainDisplayID() -> u32;
    fn CGEventSourceFlagsState(state: i32) -> u64;
}

/// The main display first. CoreGraphics bounds already use top-left coordinates in points.
fn screens() -> Vec<Screen> {
    let mut ids = [0u32; 16];
    let mut n = 0u32;
    if unsafe { CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut n) } != 0 {
        n = 0;
    }
    let main = unsafe { CGMainDisplayID() };
    let mut list: Vec<u32> = ids[..n as usize].to_vec();
    list.sort_by_key(|id| *id != main);
    if list.is_empty() {
        list.push(main);
    }
    list.into_iter()
        .map(|id| {
            let b = unsafe { CGDisplayBounds(id) };
            Screen { x: b.x as f32, y: b.y as f32, w: b.w as f32, h: b.h as f32 }
        })
        .collect()
}

fn caps_lock() -> bool {
    const COMBINED_SESSION: i32 = 0;
    const ALPHA_SHIFT: u64 = 1 << 16;
    unsafe { CGEventSourceFlagsState(COMBINED_SESSION) & ALPHA_SHIFT != 0 }
}

/// Keeps other apps out while the lock shows. Raises every Latch window over the screen saver level.
fn kiosk() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationPresentationOptions as O, NSScreenSaverWindowLevel};
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    let opts = O::HideDock
        | O::HideMenuBar
        | O::DisableAppleMenu
        | O::DisableProcessSwitching
        | O::DisableForceQuit
        | O::DisableSessionTermination
        | O::DisableHideApplication;
    if app.presentationOptions() != opts {
        app.setPresentationOptions(opts);
    }
    // Cmd+Q comes from the main menu. Without a menu no key can quit the lock.
    if app.mainMenu().is_some() {
        app.setMainMenu(None);
    }
    #[allow(deprecated)]
    app.activateIgnoringOtherApps(true);
    for w in app.windows().iter() {
        if w.level() != NSScreenSaverWindowLevel {
            w.setLevel(NSScreenSaverWindowLevel);
        }
    }
}

fn texture(ctx: &egui::Context, slot: &mut Option<TextureHandle>, name: &str, pm: &Pixmap) {
    let img = ColorImage::from_rgba_premultiplied([pm.width() as usize, pm.height() as usize], pm.data());
    match slot {
        Some(t) => t.set(img, TextureOptions::LINEAR),
        None => *slot = Some(ctx.load_texture(name, img, TextureOptions::LINEAR)),
    }
}

/// The blurred background with the clock, for one screen size. It is drawn again when the minute changes.
#[derive(Default)]
struct Backdrop {
    key: Option<(u32, u32, String)>,
    tex: Option<TextureHandle>,
}

impl Backdrop {
    fn show(&mut self, ui: &mut egui::Ui, assets: &mut Assets, clock: &str, name: &str) -> Rect {
        let rect = ui.max_rect();
        let scale = ui.ctx().pixels_per_point();
        let (w, h) = ((rect.width() * scale).round() as u32, (rect.height() * scale).round() as u32);
        let key = (w, h, clock.to_string());
        if self.key.as_ref() != Some(&key) && w > 0 && h > 0 {
            let pm = assets.screen(w, h, scale, clock);
            texture(ui.ctx(), &mut self.tex, name, &pm);
            self.key = Some(key);
        }
        if let Some(t) = &self.tex {
            ui.painter().image(t.id(), rect, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        rect
    }
}

struct Lock {
    assets: Assets,
    settings: Settings,
    field: Field,
    user: String,
    service: String,
    screens: Vec<Screen>,
    backdrops: Vec<Backdrop>,
    field_tex: Option<TextureHandle>,
    drawn_view: Option<crate::field::View>,
    now: clock::Now,
    tx: Sender<Outcome>,
    rx: Receiver<Outcome>,
    last_kiosk: Option<Instant>,
}

impl Lock {
    fn keys(&mut self, ctx: &egui::Context) {
        let events = ctx.input(|i| i.events.clone());
        for e in events {
            let key = match e {
                Event::Text(t) if !t.chars().any(char::is_control) => Key::Text(t),
                Event::Key { key, pressed: true, modifiers, .. } => match key {
                    EKey::Enter => Key::Submit,
                    EKey::Backspace if modifiers.ctrl || modifiers.alt || modifiers.mac_cmd => Key::Clear,
                    EKey::Backspace => Key::Backspace,
                    EKey::Escape => Key::Clear,
                    EKey::U if modifiers.ctrl => Key::Clear,
                    _ => Key::Other,
                },
                _ => continue,
            };
            if let Action::Check(password) = self.field.key(key, Instant::now()) {
                let (tx, service, user) = (self.tx.clone(), self.service.clone(), self.user.clone());
                std::thread::spawn(move || {
                    let _ = tx.send(auth::check(&service, &user, password));
                });
            }
        }
    }

    fn tick(&mut self) {
        let now = clock::now();
        if now.yday != self.now.yday {
            self.assets.quote = crate::quote_for(&self.settings, now.yday);
            for b in &mut self.backdrops {
                b.key = None;
            }
        }
        self.now = now;
        self.field.update(Instant::now());
        self.field.caps = caps_lock();
    }

    fn draw_field(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let scale = ui.ctx().pixels_per_point();
        let view = self.field.view(Instant::now());
        if self.drawn_view.as_ref() != Some(&view) {
            let pm = render::field(&self.assets, &view, scale);
            texture(ui.ctx(), &mut self.field_tex, "field", &pm);
            self.drawn_view = Some(view);
        }
        let Some(t) = &self.field_tex else { return };
        let (bx, by) = layout::box_origin(rect.width() as i32, rect.height() as i32);
        let at = Rect::from_min_size(
            rect.min + vec2(bx as f32, by as f32),
            vec2(layout::BOX_W as f32, layout::BOX_H as f32),
        );
        ui.painter().image(t.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
}

impl eframe::App for Lock {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.last_kiosk.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            kiosk();
            self.last_kiosk = Some(Instant::now());
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if let Ok(outcome) = self.rx.try_recv() {
            if outcome.ok {
                std::process::exit(0);
            }
            self.field.finish(outcome, Instant::now());
        }
        self.tick();
        self.keys(&ctx);
        let clock = self.now.text();
        let rect = self.backdrops[0].show(ui, &mut self.assets, &clock, "screen-0");
        self.draw_field(ui, rect);

        for i in 1..self.screens.len() {
            let s = self.screens[i];
            let builder = ViewportBuilder::default()
                .with_title("Latch")
                .with_decorations(false)
                .with_resizable(false)
                .with_window_level(egui::WindowLevel::AlwaysOnTop)
                .with_position([s.x, s.y])
                .with_inner_size([s.w, s.h]);
            let (backdrops, assets) = (&mut self.backdrops, &mut self.assets);
            ctx.show_viewport_immediate(ViewportId::from_hash_of(("latch", i)), builder, |ui, _| {
                if ui.input(|i| i.viewport().close_requested()) {
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::CancelClose);
                }
                backdrops[i].show(ui, assets, &clock, &format!("screen-{i}"));
            });
        }
        let wait = if self.field.animating(Instant::now()) { 16 } else { 500 };
        ctx.request_repaint_after(Duration::from_millis(wait));
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }
}

pub fn run(settings: Settings) -> i32 {
    let Some(user) = auth::current_user() else {
        eprintln!("latch: cannot find the current user");
        return 1;
    };
    let screens = screens();
    let main = screens[0];
    let now = clock::now();
    let assets = crate::load_assets_for(&settings, now.yday);
    let (tx, rx) = mpsc::channel();
    let lock = Lock {
        assets,
        service: settings.pam_service(),
        settings,
        field: Field::new(Instant::now()),
        user,
        backdrops: screens.iter().map(|_| Backdrop::default()).collect(),
        screens,
        field_tex: None,
        drawn_view: None,
        now,
        tx,
        rx,
        last_kiosk: None,
    };
    let viewport = ViewportBuilder::default()
        .with_title("Latch")
        .with_decorations(false)
        .with_resizable(false)
        .with_window_level(egui::WindowLevel::AlwaysOnTop)
        .with_position([main.x, main.y])
        .with_inner_size([main.w, main.h]);
    let native = eframe::NativeOptions { viewport, ..Default::default() };
    match eframe::run_native("Latch", native, Box::new(move |_cc| Ok(Box::new(lock)))) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("latch: {e}");
            1
        }
    }
}
