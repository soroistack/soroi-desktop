//! The macOS menu bar item: the stopwatch glyph with the running time next to it, and a menu with
//! start, stop and the latest work. The window opens as its own `soroi-time` process.

use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{TrayIcon, TrayIconBuilder};
use winit::application::ApplicationHandler;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
use winit::window::WindowId;

use crate::account::Account;
use crate::backend::{self, Backend, Cmd, Failure, Job, Reply};
use crate::model::State;
use crate::tray_menu::{self, Item};

const LOCAL_REFRESH: Duration = Duration::from_secs(5);
const SOROI_REFRESH: Duration = Duration::from_secs(30);
const TICK: Duration = Duration::from_secs(20);

enum Wake {
    Menu(MenuEvent),
    Reply,
}

struct Menubar {
    jobs: Sender<Job>,
    replies: std::sync::mpsc::Receiver<Reply>,
    icon: Option<TrayIcon>,
    state: Option<State>,
    problem: Option<String>,
    soroi: bool,
    account: Option<Account>,
    next_refresh: Instant,
    next_tick: Instant,
}

pub fn run() -> Result<(), String> {
    let event_loop = EventLoop::<Wake>::with_user_event()
        // No Dock icon and no app menu: the item in the menu bar is the whole app.
        .with_activation_policy(ActivationPolicy::Accessory)
        .build()
        .map_err(|e| e.to_string())?;
    let menu_proxy = event_loop.create_proxy();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e| {
        let _ = menu_proxy.send_event(Wake::Menu(e));
    })));
    let reply_proxy = event_loop.create_proxy();
    let (jobs, replies) = backend::spawn(Backend::from_saved()?, move || {
        let _ = reply_proxy.send_event(Wake::Reply);
    });
    let _ = jobs.send(Job::Run(Cmd::Refresh));
    let account = Account::load();
    let mut app = Menubar {
        jobs,
        replies,
        icon: None,
        state: None,
        problem: None,
        soroi: account.is_some(),
        account,
        next_refresh: Instant::now() + LOCAL_REFRESH,
        next_tick: Instant::now() + TICK,
    };
    event_loop.run_app(&mut app).map_err(|e| e.to_string())
}

fn glyph(running: bool) -> Option<tray_icon::Icon> {
    let p = crate::icon::tray(running).into_iter().next()?;
    tray_icon::Icon::from_rgba(p.rgba, p.width, p.height).ok()
}

impl Menubar {
    fn build_menu(&self) -> Menu {
        let menu = Menu::new();
        for item in tray_menu::items(self.state.as_ref(), self.problem.as_deref()) {
            let _ = match item {
                Item::Info(text) => menu.append(&MenuItem::new(text, false, None)),
                Item::Action { id, label } => menu.append(&MenuItem::with_id(id, label, true, None)),
                Item::Separator => menu.append(&PredefinedMenuItem::separator()),
            };
        }
        menu
    }

    fn redraw(&self) {
        let Some(icon) = &self.icon else { return };
        let running = self.state.as_ref().is_some_and(|s| s.running.is_some());
        // The idle glyph follows the menu bar's colours. The running one keeps its accent.
        let _ = if running { icon.set_icon(glyph(true)) } else { icon.set_icon_templated(glyph(false)) };
        icon.set_title(tray_menu::title(self.state.as_ref()).map(|t| format!(" {t}")));
        icon.set_menu(Some(Box::new(self.build_menu())));
    }
}

impl ApplicationHandler<Wake> for Menubar {
    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        // AppKit must be running before the status item exists.
        if cause == StartCause::Init {
            let mut builder = TrayIconBuilder::new().with_tooltip("Time").with_menu(Box::new(self.build_menu()));
            if let Some(g) = glyph(false) {
                builder = builder.with_icon_templated(g);
            }
            self.icon = builder.build().map_err(|e| eprintln!("soroi-time: menu bar item failed: {e}")).ok();
        }
    }

    fn resumed(&mut self, _: &ActiveEventLoop) {}

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: Wake) {
        match event {
            Wake::Reply => {
                while let Ok(reply) = self.replies.try_recv() {
                    self.soroi = reply.soroi;
                    match reply.result {
                        Ok(state) => {
                            self.state = Some(state);
                            self.problem = None;
                        }
                        Err(Failure::SignedOut) => self.problem = Some("Connect again in Time's Settings".into()),
                        Err(Failure::Other(e)) => self.problem = Some(e),
                    }
                }
                self.redraw();
            }
            Wake::Menu(e) => match e.id.0.as_str() {
                "open" => crate::window::open(),
                "quit" => event_loop.exit(),
                id => {
                    if let Some(cmd) = tray_menu::command(self.state.as_ref(), id) {
                        let _ = self.jobs.send(Job::Run(cmd));
                    }
                }
            },
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        if now >= self.next_refresh {
            // The window may have connected or disconnected Soroi.
            let saved = Account::load();
            if saved != self.account {
                self.account = saved;
                if let Ok(b) = Backend::from_saved() {
                    let _ = self.jobs.send(Job::Switch(b));
                }
            } else {
                let _ = self.jobs.send(Job::Run(Cmd::Refresh));
            }
            self.next_refresh = now + if self.soroi { SOROI_REFRESH } else { LOCAL_REFRESH };
        }
        if now >= self.next_tick {
            self.next_tick = now + TICK;
            if self.state.as_ref().is_some_and(|s| s.running.is_some()) {
                self.redraw();
            }
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.next_refresh.min(self.next_tick)));
    }
}
