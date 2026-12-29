//! The window: the queue, what happened, and Settings. The tray process does the work (worker.rs).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Id, Key, Modifiers, Stroke, Ui};
use serde_json::{Value, json};

use crate::account::Account;
use crate::claude::Login;
use crate::model::{Item, State, network_name};
use crate::remote::Api;
use crate::settings::Settings;
use crate::status::{Ready, Status};
use crate::theme::{Choice, Palette, Theme};
use crate::{signin, worker};

const REFRESH: Duration = Duration::from_secs(10);
const BUSY_REFRESH: Duration = Duration::from_secs(3);
const STATUS_REFRESH: Duration = Duration::from_millis(400);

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

/// Where an item of the queue is, on this computer.
#[derive(Clone, Copy, PartialEq)]
pub enum Phase {
    Waiting,
    /// Approved, but not here or before a restart. Enter opens it.
    Paused,
    /// Its page opens after the one before it is done.
    Next,
    Filling,
    /// The text is on the page. Enter sends it.
    Ready,
    Posting,
    /// It may have gone out. Only the person can tell.
    Unclear,
}

pub struct App {
    pub settings: Settings,
    pub bug: soroi_desktop_report::BugDialog,
    pub settings_open: bool,
    pub tab: Tab,
    /// The selected item of the queue. None: the first one.
    pub open: Option<String>,
    /// The selection moved with a key, so the list scrolls to it.
    pub scroll: bool,
    /// The item whose text gets the keyboard once it shows.
    pub edit: Option<String>,
    asked: Vec<String>,
    /// The run with its steps open. None: the newest one. Empty: no run.
    pub open_run: Option<String>,
    /// Texts the person changed, by item. Kept in a file, so a closed window loses nothing.
    texts: HashMap<String, String>,
    /// The pictures of the posts, by id. None: it is on its way, or it cannot be shown.
    pictures: Arc<Mutex<HashMap<String, Option<egui::TextureHandle>>>>,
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
    next_status: Instant,
    pub demo: bool,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
}

enum Change {
    /// An action of the server and its body.
    Call(&'static str, Value),
    /// Sends the text on the page.
    Post(Ready),
}

/// The account, and a change to make before the state is read.
type Job = (Option<Account>, Option<Change>);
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
                Some(Change::Call(action, body)) => api.post(action, body).map(|_| ()).map_err(|e| e.to_string()),
                Some(Change::Post(ready)) => worker::post(&api, &ready),
                None => Ok(()),
            };
            if changed.is_ok() {
                crate::status::wake();
            }
            let state = api.state(None).map_err(|e| e.to_string());
            if tx.send(changed.and(state)).is_err() {
                break;
            }
            ctx.request_repaint();
        }
    });
    (jobs, replies)
}

pub fn text_id(item: &str) -> Id {
    Id::unique(("text", item))
}

fn texts_path() -> Option<PathBuf> {
    Some(dirs::cache_dir()?.join("soroi-posts").join("texts.json"))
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
        let texts =
            texts_path().filter(|_| !opts.demo).and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
        let (jobs, replies) = spawn(cc.egui_ctx.clone());
        let (connect_tx, connect_rx) = channel();
        App {
            settings,
            bug: Default::default(),
            settings_open: opts.settings,
            tab: Tab::Queue,
            open: None,
            scroll: false,
            edit: None,
            asked: Vec::new(),
            open_run: None,
            texts: serde_json::from_str(&texts).unwrap_or_default(),
            pictures: Arc::default(),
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
            next_status: Instant::now(),
            demo: opts.demo,
            system_palette: crate::theme::detect_system(),
            applied: None,
        }
    }

    fn send(&mut self, change: Option<Change>) {
        if self.demo {
            if let (Some(change), Some(state)) = (change, self.state.as_mut()) {
                let (action, body) = match change {
                    Change::Call(action, body) => (action, body),
                    Change::Post(ready) => ("mark-sent", json!({ "itemId": ready.item })),
                };
                crate::demo::change(state, action, &body);
            }
            return;
        }
        self.waiting += 1;
        let _ = self.jobs.send((self.account.clone(), change));
    }

    pub fn selected(&self) -> Option<Item> {
        let state = self.state.as_ref()?;
        state.queue().find(|i| Some(&i.id) == self.open.as_ref()).or(state.queue().next()).cloned()
    }

    /// Selects the item `by` places further down, and stops at the ends.
    fn step(&mut self, by: isize) {
        let Some(selected) = self.selected() else { return };
        let ids: Vec<&String> = self.state.iter().flat_map(State::queue).map(|i| &i.id).collect();
        let at = ids.iter().position(|id| **id == selected.id).unwrap_or(0);
        let to = at.saturating_add_signed(by).min(ids.len() - 1);
        self.open = Some(ids[to].clone());
        self.scroll = true;
    }

    /// The item under this one gets selected, because this one leaves the list.
    fn leave(&mut self, item: &str) {
        let ids: Vec<&String> = self.state.iter().flat_map(State::queue).map(|i| &i.id).collect();
        let at = ids.iter().position(|id| *id == item).unwrap_or(0);
        self.open = ids.get(at + 1).or(at.checked_sub(1).and_then(|i| ids.get(i))).map(|id| id.to_string());
    }

    pub fn phase(&self, item: &Item) -> Phase {
        if item.unclear() {
            Phase::Unclear
        } else if item.status == "posting" {
            Phase::Posting
        } else if item.status == "waiting" {
            Phase::Waiting
        } else if self.status.ready.as_ref().is_some_and(|r| r.item == item.id) {
            Phase::Ready
        } else if self.status.item.as_ref() == Some(&item.id) {
            Phase::Filling
        } else if self.asked.contains(&item.id) {
            Phase::Next
        } else {
            Phase::Paused
        }
    }

    /// Enter: the first one opens the page and fills the text in, the second one sends it.
    pub fn enter(&mut self, item: &Item) {
        match self.phase(item) {
            Phase::Waiting => self.approve(item),
            Phase::Paused => self.ask(&item.id),
            Phase::Ready => {
                let Some(ready) = self.status.ready.take() else { return };
                self.leave(&item.id);
                // Shown at once, so a second press cannot send it again.
                let shown = self.state.iter_mut().flat_map(|s| &mut s.outgoing).find(|i| i.id == item.id);
                if let Some(shown) = shown {
                    shown.status = "posting".into();
                }
                self.send(Some(Change::Post(ready)));
            }
            Phase::Next | Phase::Filling | Phase::Posting | Phase::Unclear => {}
        }
    }

    fn ask(&mut self, item: &str) {
        if self.demo {
            self.status.ready = Some(Ready { item: item.into(), ..Ready::default() });
            return;
        }
        crate::status::ask(item);
        self.asked = crate::status::asked();
        worker::ensure();
        crate::status::wake();
    }

    pub fn text_of(&mut self, item: &Item) -> &mut String {
        let start = item.text.as_ref().unwrap_or(&item.draft);
        self.texts.entry(item.id.clone()).or_insert_with(|| start.clone())
    }

    pub fn save_texts(&mut self) {
        let waiting = self.state.as_ref().map(|s| s.waiting.as_slice()).unwrap_or_default();
        self.texts.retain(|id, _| waiting.iter().any(|i| i.id == *id));
        let Some(p) = texts_path().filter(|_| !self.demo) else { return };
        let write = p
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(&p, json!(self.texts).to_string()));
        if let Err(e) = write {
            self.error = Some(format!("Cannot keep your changes: {e}"));
        }
    }

    fn approve(&mut self, item: &Item) {
        let text = self.text_of(item).trim().to_string();
        if text.is_empty() {
            return;
        }
        // The page changes above it, so it stays selected for the second Enter.
        self.open = Some(item.id.clone());
        self.send(Some(Change::Call("approve", json!({ "itemId": item.id, "text": text }))));
        self.ask(&item.id);
    }

    /// "skip" or "mark-sent".
    pub fn decide(&mut self, action: &'static str, item: &str) {
        self.leave(item);
        self.send(Some(Change::Call(action, json!({ "itemId": item }))));
    }

    /// Back to the text, also when it is on the page already.
    pub fn change_text(&mut self, item: &Item) {
        self.open = Some(item.id.clone());
        self.edit = Some(item.id.clone());
        if item.status != "waiting" {
            self.send(Some(Change::Call("reopen", json!({ "itemId": item.id }))));
        }
    }

    pub fn look(&mut self) {
        if let Some(s) = &mut self.state {
            s.requested_at = Some(chrono::Utc::now());
        }
        self.send(Some(Change::Call("look", json!({}))));
    }

    /// "Look now" was clicked, and the run has not started yet.
    pub fn look_asked(&self) -> bool {
        self.status.problem.is_empty()
            && self.state.as_ref().is_some_and(|s| s.running().is_none() && s.look_is_due(chrono::Local::now()))
    }

    pub fn set_daily(&mut self, daily: Option<String>) {
        if let Some(s) = &mut self.state {
            s.daily_at = daily.clone();
        }
        self.send(Some(Change::Call("daily", json!({ "dailyAt": daily }))));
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

    /// The picture of a post. The first call loads it.
    pub fn picture(&self, ctx: &egui::Context, id: &str) -> Option<egui::TextureHandle> {
        let mut pictures = self.pictures.lock().ok()?;
        if let Some(found) = pictures.get(id) {
            return found.clone();
        }
        pictures.insert(id.into(), None);
        let api = Api::new(self.account.as_ref()?);
        let (ctx, id, pictures) = (ctx.clone(), id.to_string(), self.pictures.clone());
        std::thread::spawn(move || {
            let Some(p) = api.picture(&id).ok().and_then(|file| crate::icon::decode(&file)) else { return };
            let image = egui::ColorImage::from_rgba_unmultiplied([p.width as usize, p.height as usize], &p.rgba);
            // It shows much smaller than it is.
            let options = egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
            let texture = ctx.load_texture(&id, image, options);
            if let Ok(mut pictures) = pictures.lock() {
                pictures.insert(id, Some(texture));
            }
            ctx.request_repaint();
        });
        None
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
        let item = |id: Option<&String>| state.and_then(|s| s.outgoing.iter().find(|i| Some(&i.id) == id));
        if let Some(item) = item(status.ready.as_ref().map(|r| &r.item)) {
            return ("Check it in Rove".into(), format!("Enter here posts it on {}", network_name(&item.network)));
        }
        if let Some(item) = item(status.item.as_ref()) {
            return (format!("Filling in on {}", network_name(&item.network)), item.title.clone());
        }
        let running = state.and_then(State::running);
        if status.run.is_some() || running.is_some() {
            let step = running.and_then(|r| r.steps.last()).map(|s| s.text.clone());
            return ("Looking for threads".into(), step.unwrap_or("Claude starts".into()));
        }
        let next = match state.and_then(|s| s.daily_at.as_deref()) {
            Some(at) => format!("Looks every day at {at}"),
            None => "Looks only when you ask".into(),
        };
        if !self.settings.work {
            ("Off".into(), "This computer does not look for threads".into())
        } else if !status.problem.is_empty() {
            (status.problem.clone(), next)
        } else {
            ("Ready".into(), next)
        }
    }

    pub fn disconnect(&mut self) {
        self.status.stop_look();
        crate::status::stop(self.status.fill);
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
        if Instant::now() >= self.next_status {
            self.next_status = Instant::now() + STATUS_REFRESH;
            let status = Status::load();
            // The text of an item that Claude gave up on comes from the server.
            if status.item != self.status.item {
                self.next_refresh = Instant::now();
            }
            // While a text goes out, the file still says that it waits for Enter.
            let posting = self.state.iter().flat_map(|s| &s.outgoing).any(|i| i.status == "posting");
            self.status = Status { ready: status.ready.clone().filter(|_| !posting), ..status };
            self.asked = crate::status::asked();
        }
        if Instant::now() >= self.next_refresh {
            if self.waiting == 0 && self.account.is_some() {
                self.send(None);
            }
            let soon = self.status.look.is_some() || self.status.item.is_some() || self.look_asked();
            self.next_refresh = Instant::now() + if soon { BUSY_REFRESH } else { REFRESH };
        }
        let going = self.state.as_ref().is_some_and(|s| !s.outgoing.is_empty());
        let next = if going { self.next_status } else { self.next_refresh };
        ctx.request_repaint_after(next.saturating_duration_since(Instant::now()));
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
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Comma)) {
            self.settings_open = !self.settings_open;
        }
        if !self.settings_open && self.tab == Tab::Queue {
            self.queue_keys(ctx);
        }
    }

    fn queue_keys(&mut self, ctx: &egui::Context) {
        let Some(item) = self.selected() else { return };
        // Enter works once per press: a held key must not send the next one too.
        let hit = |modifiers: Modifiers, key: Key, held: bool| {
            ctx.input_mut(|i| {
                let hit = i.events.iter().any(|e| {
                    matches!(e, Event::Key { key: k, pressed: true, repeat, modifiers: m, .. }
                        if *k == key && m.matches_exact(modifiers) && (held || !repeat))
                });
                i.consume_key(modifiers, key);
                hit
            })
        };
        if hit(Modifiers::COMMAND, Key::Enter, false) {
            ctx.memory_mut(|m| m.surrender_focus(text_id(&item.id)));
            return self.enter(&item);
        }
        // A focused field or button takes the plain keys. Escape gives them back to the list.
        if let Some(focused) = ctx.memory(|m| m.focused()) {
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                ctx.memory_mut(|m| m.surrender_focus(focused));
            }
            return;
        }
        let plain = |key: Key, held: bool| hit(Modifiers::NONE, key, held);
        if plain(Key::ArrowDown, true) || plain(Key::J, true) {
            self.step(1);
        } else if plain(Key::ArrowUp, true) || plain(Key::K, true) {
            self.step(-1);
        } else if plain(Key::Enter, false) {
            self.enter(&item);
        } else if self.phase(&item) == Phase::Posting {
            // It is on its way, so there is nothing to change.
        } else if plain(Key::E, false) {
            // The field must not get the letter.
            ctx.input_mut(|i| i.events.retain(|e| !matches!(e, Event::Text(_))));
            self.change_text(&item);
        } else if plain(Key::S, false) {
            self.decide("skip", &item.id);
        } else if plain(Key::O, false)
            && let Some(url) = &item.url
        {
            self.open_page(url);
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
        crate::theme::window::title_bar(ui, &t, "Posts");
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
