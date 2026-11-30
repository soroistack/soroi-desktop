//! The macOS menu bar item. It shows the event that runs now or comes next, like the waybar module.
//! A click opens the popover under the item, or closes it. The popover is its own `dayglass --popover`
//! process, as on Linux, so this process stays small and never shows a window.

use std::process::{Child, Command};
use std::sync::mpsc::{Sender, channel};
use std::time::{Duration, Instant};

use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use winit::application::ApplicationHandler;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
use winit::window::WindowId;

const REFRESH: Duration = Duration::from_secs(60);
const POPOVER_WIDTH: f64 = 400.0;
const GAP: f64 = 6.0;
/// A click on the item takes focus from the popover, so the popover closes just before the click arrives.
/// A click this soon after the popover closed means "close", not "open again".
const CLOSE_GRACE: Duration = Duration::from_millis(400);
const POLL: Duration = Duration::from_millis(100);

enum Wake {
    Tray(TrayIconEvent),
    Title(String),
}

struct Menubar {
    refresh: Sender<()>,
    icon: Option<TrayIcon>,
    popover: Option<Child>,
    closed_at: Option<Instant>,
    next_refresh: Instant,
}

pub fn run() -> Result<(), String> {
    let event_loop = EventLoop::<Wake>::with_user_event()
        // No Dock icon and no app menu: the item in the menu bar is the whole app.
        .with_activation_policy(ActivationPolicy::Accessory)
        .build()
        .map_err(|e| e.to_string())?;
    let proxy = event_loop.create_proxy();
    let tray_proxy = proxy.clone();
    TrayIconEvent::set_event_handler(Some(move |e| {
        let _ = tray_proxy.send_event(Wake::Tray(e));
    }));
    let mut app = Menubar {
        refresh: spawn_refresher(proxy),
        icon: None,
        popover: None,
        closed_at: None,
        next_refresh: Instant::now(),
    };
    event_loop.run_app(&mut app).map_err(|e| e.to_string())
}

/// Computes the title off the main thread, because a stale feed is fetched first.
fn spawn_refresher(proxy: EventLoopProxy<Wake>) -> Sender<()> {
    let (tx, rx) = channel::<()>();
    std::thread::spawn(move || {
        while rx.recv().is_ok() {
            let (text, _, _) = crate::waybar::summary();
            if proxy.send_event(Wake::Title(text)).is_err() {
                return;
            }
        }
    });
    tx
}

impl ApplicationHandler<Wake> for Menubar {
    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        // AppKit must be running before the status item exists.
        if cause == StartCause::Init {
            self.icon = TrayIconBuilder::new()
                .with_icon_templated(glyph())
                .with_tooltip("Dayglass")
                .build()
                .map_err(|e| eprintln!("dayglass: menu bar item failed: {e}"))
                .ok();
        }
    }

    fn resumed(&mut self, _: &ActiveEventLoop) {}

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Wake) {
        match event {
            Wake::Title(text) => {
                if let Some(icon) = &self.icon {
                    icon.set_title((!text.is_empty()).then_some(format!(" {text}")));
                }
            }
            Wake::Tray(TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                rect,
                ..
            }) => {
                let scale = event_loop
                    .primary_monitor()
                    .map_or(2.0, |m| m.scale_factor());
                let center = (rect.position.x + f64::from(rect.size.width) / 2.0) / scale;
                let bottom = (rect.position.y + f64::from(rect.size.height)) / scale;
                self.toggle((center - POPOVER_WIDTH / 2.0).max(GAP), bottom + GAP);
            }
            Wake::Tray(_) => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.reap();
        let now = Instant::now();
        if now >= self.next_refresh {
            let _ = self.refresh.send(());
            self.next_refresh = now + REFRESH;
        }
        // While a popover is open, look for its exit often, for the click grace above.
        let wake = if self.popover.is_some() {
            (now + POLL).min(self.next_refresh)
        } else {
            self.next_refresh
        };
        event_loop.set_control_flow(ControlFlow::WaitUntil(wake));
    }
}

impl Menubar {
    fn toggle(&mut self, x: f64, y: f64) {
        self.reap();
        if let Some(mut child) = self.popover.take() {
            let _ = child.kill();
            let _ = child.wait();
            return;
        }
        if self.closed_at.is_some_and(|t| t.elapsed() < CLOSE_GRACE) {
            self.closed_at = None;
            return;
        }
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        match Command::new(exe)
            .args(["--popover", "--at", &format!("{x:.0},{y:.0}")])
            .spawn()
        {
            Ok(child) => self.popover = Some(child),
            Err(e) => eprintln!("dayglass: could not open the popover: {e}"),
        }
    }

    /// Notes when the popover closed on its own. The popover may have changed the calendars,
    /// so the title refreshes then.
    fn reap(&mut self) {
        let exited = self
            .popover
            .as_mut()
            .is_some_and(|c| !matches!(c.try_wait(), Ok(None)));
        if exited {
            self.popover = None;
            self.closed_at = Some(Instant::now());
            self.next_refresh = Instant::now();
        }
    }
}

/// A small calendar glyph. macOS tints template images to match the menu bar.
fn glyph() -> tray_icon::Icon {
    const S: usize = 36;
    let mut rgba = vec![0u8; S * S * 4];
    let mut set = |x: usize, y: usize| {
        let i = (y * S + x) * 4;
        rgba[i + 3] = 255;
    };
    for y in 6..32 {
        for x in 4..32 {
            let edge = !(7..29).contains(&x) || !(13..29).contains(&y);
            let corner = (y == 6 || y == 31) && (x == 4 || x == 31);
            if edge && !corner {
                set(x, y);
            }
        }
    }
    for y in 2..9 {
        for x in [10, 11, 12, 23, 24, 25] {
            set(x, y);
        }
    }
    for (cx, cy) in [(12, 18), (18, 18), (24, 18), (12, 24), (18, 24)] {
        for y in cy - 1..=cy + 1 {
            for x in cx - 1..=cx + 1 {
                set(x, y);
            }
        }
    }
    tray_icon::Icon::from_rgba(rgba, S as u32, S as u32).expect("glyph size matches its buffer")
}
