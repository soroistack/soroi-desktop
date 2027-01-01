//! The window: the timer, start-again shortcuts, today's entries and the week's total, plus Settings.
//! It opens as a popover by default: Esc closes it, and so does a click outside it.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use eframe::egui::{self, Key, Modifiers, Stroke, Ui, ViewportCommand};
use soroi_desktop_popover::Popover;

use crate::account::Account;
use crate::backend::{self, Backend, Cmd, Failure, Job, Reply};
use crate::model::{Rule, State, hours};
use crate::settings::Settings;
use crate::signin;
use crate::theme::{Choice, Palette, Theme};

const LOCAL_REFRESH: Duration = Duration::from_secs(5);
const SOROI_REFRESH: Duration = Duration::from_secs(30);

pub struct Options {
    pub demo: bool,
    pub theme: Option<Choice>,
    pub settings: bool,
    /// Closes on Esc and when another window takes the focus.
    pub popover: bool,
}

pub struct App {
    pub settings: Settings,
    pub bug: soroi_desktop_report::BugDialog,
    pub settings_open: bool,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    jobs: Sender<Job>,
    replies: Receiver<Reply>,
    pub state: Option<State>,
    pub soroi: bool,
    pub account: Option<Account>,
    waiting: usize,
    pub error: Option<String>,
    pub signed_out: bool,
    pub description: String,
    pub project: Option<String>,
    pub new_project: Option<String>,
    pub connect: Option<signin::Pending>,
    pub connect_tx: Sender<signin::Event>,
    connect_rx: Receiver<signin::Event>,
    signing_out: Option<JoinHandle<bool>>,
    next_refresh: Instant,
    pub demo: bool,
    /// Moves the clock for `--demo`, so screenshots show a working afternoon at any hour.
    shift: chrono::Duration,
    /// "Fix times" waits for a second click.
    pub confirm_fix: bool,
    /// The week's finished time before "Fix times", to say how much it added.
    fix_from: Option<i64>,
    pub notice: Option<String>,
    /// Settings' billing form: the rule and each project's multiplier, saved with one button.
    pub billing: Option<Billing>,
    popover: bool,
    outside: Popover,
    /// The description field takes the keyboard focus once, when the window opens.
    pub focus_field: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Billing {
    pub rule: Rule,
    /// Project id, name and multiplier.
    pub multipliers: Vec<(String, String, f64)>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        crate::theme::install(&cc.egui_ctx);
        let mut settings = if opts.demo { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let (backend, shift, error) = if opts.demo {
            let (data, shift) = crate::demo::data();
            (Backend::Memory(data, shift), shift, None)
        } else {
            match Backend::from_saved() {
                Ok(b) => (b, chrono::Duration::zero(), None),
                Err(e) => (Backend::Memory(Default::default(), chrono::Duration::zero()), chrono::Duration::zero(), Some(e)),
            }
        };
        let ctx = cc.egui_ctx.clone();
        let (jobs, replies) = backend::spawn(backend, move || ctx.request_repaint());
        let _ = jobs.send(Job::Run(Cmd::Refresh));
        let (connect_tx, connect_rx) = channel();
        // macOS does not focus a window without a Dock icon by itself. Without focus, the popover never closes on blur.
        #[cfg(target_os = "macos")]
        if opts.popover {
            cc.egui_ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        App {
            settings,
            bug: Default::default(),
            settings_open: opts.settings,
            system_palette: crate::theme::detect_system(),
            applied: None,
            jobs,
            replies,
            state: None,
            soroi: false,
            account: if opts.demo { None } else { Account::load() },
            waiting: 1,
            error,
            signed_out: false,
            description: String::new(),
            project: None,
            new_project: None,
            connect: None,
            connect_tx,
            connect_rx,
            signing_out: None,
            next_refresh: Instant::now() + LOCAL_REFRESH,
            demo: opts.demo,
            shift,
            confirm_fix: false,
            fix_from: None,
            notice: None,
            billing: None,
            popover: opts.popover,
            outside: Popover::default(),
            focus_field: true,
        }
    }

    pub fn now(&self) -> DateTime<Utc> {
        Utc::now() + self.shift
    }

    pub fn send(&mut self, cmd: Cmd) {
        self.waiting += 1;
        let _ = self.jobs.send(Job::Run(cmd));
    }

    pub fn start(&mut self, description: String, project_id: Option<String>) {
        self.send(Cmd::Start { description, project_id });
        self.description.clear();
    }

    /// Starts what the description field and the project picker hold.
    pub fn start_typed(&mut self) {
        let d = std::mem::take(&mut self.description);
        self.start(d.trim().to_string(), self.project.clone());
    }

    pub fn fix_times(&mut self) {
        self.confirm_fix = false;
        self.fix_from = self.state.as_ref().map(|s| s.week_closed_ms);
        self.notice = None;
        self.send(Cmd::FixTimes);
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(reply) = self.replies.try_recv() {
            self.waiting = self.waiting.saturating_sub(1);
            self.soroi = reply.soroi;
            match reply.result {
                Ok(state) => {
                    if let Some(p) = &self.project
                        && !state.projects.iter().any(|x| &x.id == p)
                    {
                        self.project = None;
                    }
                    if let Some(before) = self.fix_from.take() {
                        let added = state.week_closed_ms - before;
                        self.notice = Some(if added > 0 {
                            format!("Fix times added {} to this week.", hours(added))
                        } else {
                            "Nothing to fix this week.".to_string()
                        });
                    }
                    self.state = Some(state);
                    self.error = None;
                    self.signed_out = false;
                }
                Err(Failure::SignedOut) => self.signed_out = true,
                Err(Failure::Other(e)) => self.error = Some(e),
            }
        }
        if signin::sign_out_failed(&mut self.signing_out) {
            self.error = Some(signin::NOT_SIGNED_OUT.into());
        }
        while let Ok(event) = self.connect_rx.try_recv() {
            self.connect = None;
            match event {
                signin::Event::Done(account) => match account.save() {
                    Ok(()) => {
                        let _ = self.jobs.send(Job::Switch(Backend::Soroi(crate::remote::Api::new(&account.server, &account.token))));
                        self.waiting += 1;
                        self.account = Some(account);
                        self.settings_open = false;
                    }
                    Err(e) => self.error = Some(format!("Cannot save the account: {e}")),
                },
                signin::Event::Failed(e) => self.error = Some(e),
            }
        }
        if Instant::now() >= self.next_refresh {
            if self.waiting == 0 {
                self.send(Cmd::Refresh);
            }
            self.next_refresh = Instant::now() + if self.soroi { SOROI_REFRESH } else { LOCAL_REFRESH };
        }
        let running = self.state.as_ref().is_some_and(|s| s.running.is_some());
        ctx.request_repaint_after(if running { Duration::from_millis(500) } else { self.next_refresh - Instant::now() });
    }

    /// Ends the sign-in here and on the server.
    pub fn disconnect(&mut self, ctx: &egui::Context) {
        Account::forget();
        self.signing_out = self.account.take().map(|a| signin::sign_out(a, ctx.clone()));
        if let Some(path) = crate::local::default_path() {
            let _ = self.jobs.send(Job::Switch(Backend::Local(path)));
            self.waiting += 1;
        }
    }

    pub fn open_settings(&mut self, open: bool) {
        self.settings_open = open;
        self.billing = None;
        self.focus_field = !open;
    }

    fn palette(&self, ctx: &egui::Context) -> Palette {
        match self.settings.theme {
            Choice::Fixed(p) => p,
            Choice::System => self.system_palette.unwrap_or(match ctx.system_theme() {
                Some(egui::Theme::Light) => Palette::RosePineDawn,
                _ => Palette::RosePine,
            }),
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.bug.is_open() {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) && !egui::Popup::is_any_open(ctx) {
            if self.new_project.is_some() {
                self.new_project = None;
            } else if self.confirm_fix {
                self.confirm_fix = false;
            } else if self.settings_open {
                self.open_settings(false);
            } else if self.popover {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            return;
        }
        let pressed = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, k));
        if pressed(Key::Comma) {
            self.open_settings(!self.settings_open);
            return;
        }
        let Some(state) = self.state.clone() else { return };
        if self.settings_open {
            return;
        }
        if state.running.is_some() && pressed(Key::S) {
            self.send(Cmd::Stop);
        }
        let list = crate::tray_menu::startable(&state);
        for (n, key) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4].into_iter().enumerate() {
            if pressed(key)
                && let Some(w) = list.get(n)
            {
                self.start(w.description.clone(), w.project_id.clone());
            }
        }
    }

    /// One frame of the whole app. The window calls it, and so can an offscreen render.
    pub fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let t = self.palette(&ctx).theme();
        if self.applied != Some(t) {
            let v = visuals(&t);
            ctx.set_visuals_of(egui::Theme::Dark, v.clone());
            ctx.set_visuals_of(egui::Theme::Light, v);
            self.applied = Some(t);
        }
        if !self.popover {
            crate::theme::window::title_bar(ui, &t, "Time");
        }
        self.poll(&ctx);
        self.keys(&ctx);
        crate::views::show(ui, &t, self);
        self.bug.show(&ctx, &t);
    }
}

/// The shared visuals without outlines: fields, menus and buttons stand out by their fill.
fn visuals(t: &Theme) -> egui::Visuals {
    let mut v = t.visuals();
    v.window_stroke = Stroke::NONE;
    v.selection.stroke.width = 0.0;
    let w = &mut v.widgets;
    for s in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
        s.bg_stroke = Stroke::NONE;
    }
    v
}

impl eframe::App for App {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(t) = self.signing_out.take() {
            let _ = t.join();
        }
    }

    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.frame(ui);
        if self.popover {
            // The browser asks to confirm Connect.
            let keep_open = self.connect.is_some() || self.bug.is_open();
            if self.outside.clicked_outside(ui.ctx(), frame, keep_open) {
                ui.ctx().send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
}
