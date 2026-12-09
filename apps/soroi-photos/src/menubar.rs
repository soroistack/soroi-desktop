//! The macOS menu bar item: a photo glyph and a menu with progress, pause and "last synced".
//! It runs the sync engine. The window opens as its own `soroi-photos` process.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{TrayIcon, TrayIconBuilder};
use winit::application::ApplicationHandler;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
use winit::window::WindowId;

use crate::engine::{self, Control, Shared};
use crate::tray_menu::{self, Glyph, Item};

const TICK: Duration = Duration::from_secs(2);

enum Wake {
    Menu(MenuEvent),
    Status,
}

struct Menubar {
    shared: Shared,
    control: Arc<Control>,
    icon: Option<TrayIcon>,
    shown: Vec<Item>,
    glyph: Option<Glyph>,
    next_tick: Instant,
}

pub fn run() -> Result<(), String> {
    let event_loop = EventLoop::<Wake>::with_user_event()
        // No Dock icon and no app menu: the item in the menu bar is the whole app.
        .with_activation_policy(ActivationPolicy::Accessory)
        .build()
        .map_err(|e| e.to_string())?;
    let menu_proxy = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(Arc::new(move |e| {
        let _ = menu_proxy.send_event(Wake::Menu(e));
    })));
    let status_proxy = event_loop.create_proxy();
    let (shared, control) = engine::spawn(move || {
        let _ = status_proxy.send_event(Wake::Status);
    });
    let mut app =
        Menubar { shared, control, icon: None, shown: Vec::new(), glyph: None, next_tick: Instant::now() + TICK };
    event_loop.run_app(&mut app).map_err(|e| e.to_string())
}

fn icon(glyph: Glyph) -> Option<tray_icon::Icon> {
    let p = crate::icon::tray(glyph).into_iter().next()?;
    tray_icon::Icon::from_rgba(p.rgba, p.width, p.height).ok()
}

impl Menubar {
    fn items(&self) -> Vec<Item> {
        let paused = self.control.paused.load(Ordering::Relaxed);
        self.shared.lock().map(|s| tray_menu::items(&s, paused, crate::now_ms())).unwrap_or_default()
    }

    fn build_menu(items: &[Item]) -> Menu {
        let menu = Menu::new();
        for item in items {
            let _ = match item {
                Item::Info(text) => menu.append(&MenuItem::new(text, false, None)),
                Item::Action { id, label } => menu.append(&MenuItem::with_id(*id, label, true, None)),
                Item::Separator => menu.append(&PredefinedMenuItem::separator()),
            };
        }
        menu
    }

    fn redraw(&mut self) {
        let Some(tray) = &self.icon else { return };
        let items = self.items();
        let glyph = self.shared.lock().map_or(Glyph::Idle, |s| tray_menu::glyph(&s));
        if self.glyph != Some(glyph) {
            // The idle glyph follows the menu bar's colours. The others keep their accent.
            let _ = if glyph == Glyph::Idle { tray.set_icon_templated(icon(glyph)) } else { tray.set_icon(icon(glyph)) };
            self.glyph = Some(glyph);
        }
        if items != self.shown {
            tray.set_menu(Some(Box::new(Self::build_menu(&items))));
            self.shown = items;
        }
    }
}

impl ApplicationHandler<Wake> for Menubar {
    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        // AppKit must be running before the status item exists.
        if cause == StartCause::Init {
            let items = self.items();
            let mut builder = TrayIconBuilder::new().with_tooltip("Photos").with_menu(Box::new(Self::build_menu(&items)));
            if let Some(g) = icon(Glyph::Idle) {
                builder = builder.with_icon_templated(g);
            }
            self.icon = builder.build().map_err(|e| eprintln!("soroi-photos: menu bar item failed: {e}")).ok();
            self.shown = items;
        }
    }

    fn resumed(&mut self, _: &ActiveEventLoop) {}

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Wake) {
        match event {
            Wake::Status => {}
            Wake::Menu(e) => {
                tray_menu::act(&self.control, e.id.0.as_str());
                if self.control.quit.load(Ordering::Relaxed) {
                    // Lets the engine save its index before the process ends.
                    std::thread::sleep(Duration::from_millis(600));
                    event_loop.exit();
                    return;
                }
            }
        }
        self.redraw();
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if Instant::now() >= self.next_tick {
            self.next_tick = Instant::now() + TICK;
            self.redraw();
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_tick));
    }
}
