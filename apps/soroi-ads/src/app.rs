//! The window: what to approve, what happened, and Settings. The tray process does the work (worker.rs).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui::{self, Key, Modifiers, Stroke, Ui};
use serde_json::{Value, json};

use crate::account::Account;
use crate::claude::Login;
use crate::model::{Item, State, network_name};
use crate::remote::Api;
use crate::settings::Settings;
use crate::status::Status;
use crate::theme::{Choice, Palette, Theme};
use crate::{signin, worker};

const REFRESH: Duration = Duration::from_secs(10);
const BUSY_REFRESH: Duration = Duration::from_secs(3);

pub struct Options {
    pub demo: bool,
    pub theme: Option<Choice>,
    pub settings: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    Queue,
    Activity,
}

pub struct App {
    pub settings: Settings,
    pub bug: soroi_desktop_report::BugDialog,
    pub settings_open: bool,
    pub tab: Tab,
    /// The waiting item with its text open. None: the first one.
    pub open: Option<String>,
    /// The run with its steps open. None: the newest one. Empty: no run.
    pub open_run: Option<String>,
    /// Texts the person changed, by item. Kept in a file, so a closed window loses nothing.
    texts: HashMap<String, String>,
    pub state: Option<State>,
    pub status: Status,
    pub account: Option<Account>,
    pub logins: Option<Vec<Login>>,
    pub error: Option<String>,
    pub connect: Option<signin::Pending>,
    pub connect_tx: Sender<signin::Event>,
    connect_rx: Receiver<signin::Event>,
    jobs: Sender<Job>,
    replies: Receiver<Reply>,
    waiting: usize,
    next_refresh: Instant,
    pub demo: bool,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
}

/// The account, and a change (an action and its body) to make before the state is read.
type Job = (Option<Account>, Option<(&'static str, Value)>);
type Reply = Result<State, String>;

/// Runs the calls in order on one thread. Each change is followed by the new state.
fn spawn(ctx: egui::Context) -> (Sender<Job>, Receiver<Reply>) {
    let (jobs, job_rx) = channel::<Job>();
    let (tx, replies) = channel();
    std::thread::spawn(move || {
        for (account, change) in job_rx {
            let Some(account) = account else { continue };
            let api = Api::new(&account);
            let changed = match change {
                Some((action, body)) => api.post(action, body).map(|_| crate::status::wake()),
                None => Ok(()),
            };
            let result = api.state(None);
            if tx.send(changed.and(result.clone()).map_err(|e| e.to_string())).is_err() {
                break;
            }
            ctx.request_repaint();
        }
    });
    (jobs, replies)
}

fn texts_path() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join("soroi-ads").join("texts.json"))
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        crate::theme::install(&cc.egui_ctx);
        let mut settings = if opts.demo { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let account = if opts.demo { Some(crate::demo::account()) } else { Account::load() };
        if !opts.demo && account.is_some() {
            worker::ensure();
        }
        let texts = texts_path().filter(|_| !opts.demo).and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        let (jobs, replies) = spawn(cc.egui_ctx.clone());
        let (connect_tx, connect_rx) = channel();
        App {
            settings,
            bug: Default::default(),
            settings_open: opts.settings,
            tab: Tab::Queue,
            open: None,
            open_run: None,
            texts: serde_json::from_str(&texts).unwrap_or_default(),
            state: opts.demo.then(crate::demo::state),
            status: Status::default(),
            account,
            logins: None,
            error: None,
            connect: None,
            connect_tx,
            connect_rx,
            jobs,
            replies,
            waiting: 0,
            next_refresh: Instant::now(),
            demo: opts.demo,
            system_palette: crate::theme::detect_system(),
            applied: None,
        }
    }

    fn send(&mut self, change: Option<(&'static str, Value)>) {
        if self.demo {
            if let (Some((action, body)), Some(state)) = (change, self.state.as_mut()) {
                crate::demo::change(state, action, &body);
            }
            return;
        }
        self.waiting += 1;
        let _ = self.jobs.send((self.account.clone(), change));
    }

    pub fn open_item(&self) -> Option<String> {
        let waiting = &self.state.as_ref()?.waiting;
        let open = waiting.iter().find(|i| Some(&i.id) == self.open.as_ref()).or(waiting.first());
        open.map(|i| i.id.clone())
    }

    pub fn text_of(&mut self, item: &Item) -> &mut String {
        let start = item.text.as_ref().unwrap_or(&item.draft);
        self.texts.entry(item.id.clone()).or_insert_with(|| start.clone())
    }

    pub fn save_texts(&mut self) {
        let waiting = self.state.as_ref().map(|s| s.waiting.as_slice()).unwrap_or_default();
        self.texts.retain(|id, _| waiting.iter().any(|i| i.id == *id));
        let Some(p) = texts_path().filter(|_| !self.demo) else { return };
        let write = p.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&p, json!(self.texts).to_string()));
        if let Err(e) = write {
            self.error = Some(format!("Cannot keep your changes: {e}"));
        }
    }

    pub fn approve(&mut self, item: &Item) {
        let text = self.text_of(item).trim().to_string();
        if item.by_hand || text.is_empty() {
            return;
        }
        self.open = None;
        self.send(Some(("approve", json!({ "itemId": item.id, "text": text }))));
    }

    /// "skip", "mark-sent" or "reopen".
    pub fn decide(&mut self, action: &'static str, item: &str) {
        self.open = None;
        self.send(Some((action, json!({ "itemId": item }))));
    }

    pub fn look(&mut self) {
        if let Some(s) = &mut self.state {
            s.requested_at = Some(chrono::Utc::now());
        }
        self.send(Some(("look", json!({}))));
    }

    /// "Look now" was clicked, and the run has not started yet.
    pub fn look_asked(&self) -> bool {
        self.status.problem.is_empty() && self.state.as_ref().is_some_and(|s| s.running().is_none() && s.look_is_due(chrono::Local::now()))
    }

    pub fn set_daily(&mut self, daily: Option<String>) {
        if let Some(s) = &mut self.state {
            s.daily_at = daily.clone();
        }
        self.send(Some(("daily", json!({ "dailyAt": daily }))));
    }

    pub fn set_work(&mut self, on: bool) {
        self.settings.work = on;
        if !self.demo {
            self.settings.save();
            if on {
                worker::ensure();
            }
            crate::status::wake();
        }
    }

    pub fn open_page(&self, url: &str) {
        // The address comes from the server, and xdg-open also opens files and other apps.
        if !self.demo && (url.starts_with("https://") || url.starts_with("http://")) {
            signin::open_url(url);
        }
    }

    /// The title and the detail of the work card.
    pub fn work_line(&self) -> (String, String) {
        let state = self.state.as_ref();
        let status = &self.status;
        let running = state.and_then(State::running);
        if status.run.is_some() || running.is_some() {
            let step = running.and_then(|r| r.steps.last()).map(|s| s.text.clone());
            return ("Looking for threads".into(), step.unwrap_or("Claude starts".into()));
        }
        let item = state.and_then(|s| s.outgoing.iter().find(|i| Some(&i.id) == status.item.as_ref()));
        if let Some(item) = item {
            return (format!("Posting on {}", network_name(&item.network)), item.title.clone());
        }
        let next = match state.and_then(|s| s.daily_at.as_deref()) {
            Some(at) => format!("Looks every day at {at}"),
            None => "Looks only when you ask".into(),
        };
        if !self.settings.work {
            ("Off".into(), "This computer does not look or post".into())
        } else if !status.problem.is_empty() {
            (status.problem.clone(), next)
        } else {
            ("Ready".into(), next)
        }
    }

    pub fn disconnect(&mut self) {
        self.status.stop();
        if !self.demo {
            Account::forget();
        }
        self.account = None;
        self.state = None;
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(reply) = self.replies.try_recv() {
            self.waiting = self.waiting.saturating_sub(1);
            match reply {
                Ok(state) if self.account.is_some() => {
                    self.state = Some(state);
                    self.error = None;
                }
                Ok(_) => {}
                Err(e) => {
                    self.error = Some(e);
                    // A refused change may come from an old list.
                    self.next_refresh = self.next_refresh.min(Instant::now() + BUSY_REFRESH);
                }
            }
        }
        while let Ok(event) = self.connect_rx.try_recv() {
            self.connect = None;
            match event {
                signin::Event::Done(account) => match account.save() {
                    Ok(()) => {
                        self.account = Some(account);
                        self.settings_open = false;
                        self.error = None;
                        self.next_refresh = Instant::now();
                        worker::ensure();
                        crate::status::wake();
                        // The daily run needs the tray after a restart too. Settings can turn it off.
                        if let Err(e) = crate::autostart::set(true) {
                            self.error = Some(format!("Cannot start the tray at login: {e}"));
                        }
                    }
                    Err(e) => self.error = Some(format!("Cannot save the account: {e}")),
                },
                signin::Event::Failed(e) => self.error = Some(e),
            }
        }
        if self.demo {
            return;
        }
        if Instant::now() >= self.next_refresh {
            self.status = Status::load();
            if self.waiting == 0 && self.account.is_some() {
                self.send(None);
            }
            let soon = self.status.busy() || self.look_asked();
            self.next_refresh = Instant::now() + if soon { BUSY_REFRESH } else { REFRESH };
        }
        ctx.request_repaint_after(self.next_refresh.saturating_duration_since(Instant::now()));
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
        if self.settings_open && ctx.input(|i| i.key_pressed(Key::Escape)) && !egui::Popup::is_any_open(ctx) {
            self.settings_open = false;
        }
        let pressed = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, k));
        if pressed(Key::Comma) {
            self.settings_open = !self.settings_open;
        }
        if !self.settings_open
            && self.tab == Tab::Queue
            && pressed(Key::Enter)
            && let Some(id) = self.open_item()
            && let Some(item) = self.state.as_ref().and_then(|s| s.waiting.iter().find(|i| i.id == id)).cloned()
        {
            self.approve(&item);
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
        crate::theme::window::title_bar(ui, &t, "Ads");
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
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
}
