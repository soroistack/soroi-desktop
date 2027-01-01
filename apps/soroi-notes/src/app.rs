use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage, Frame, Key, Modifiers, TextEdit, Ui, ViewportCommand};

use crate::account::{Account, DEFAULT_SERVER};
use crate::api::{Api, ApiError, Hit, Page, Summary};
use crate::backend::{Backend, Cmd, Local, Msg, Worker};
use crate::demo::Demo;
use crate::doc::{self, Links};
use crate::editor::{self, Body};
use crate::images::Images;
use crate::instance::{self, Ask};
use crate::plan::{self, Plan};
use crate::settings::Settings;
use crate::signin;
use crate::store::Store;
use crate::theme::{self, Choice, Palette, Theme};
use crate::views;

/// Saves wait this long after the last key press.
const SAVE_AFTER: Duration = Duration::from_millis(700);
/// The page list reloads this often, so pages that sync brought in show up.
const POLL_EVERY: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Options {
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    pub demo: bool,
    pub server: Option<String>,
    /// Screenshots only: "settings", "palette", "links", "when" or "empty". The default opens the first page.
    pub screen: Option<String>,
    /// A page id to open at the start.
    pub open: Option<String>,
    /// Starts on a new blank page.
    pub new: bool,
    /// Checks a task off, or opens it again, without a window.
    pub done: Option<(String, bool)>,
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
                "--server" => o.server = Some(value()?),
                "--screen" => o.screen = Some(value()?),
                "--open" => o.open = Some(value()?),
                "--new" => o.new = true,
                "--done" => o.done = Some((value()?, true)),
                "--undone" => o.done = Some((value()?, false)),
                _ => return Err(format!("unknown argument {a}")),
            }
        }
        Ok(o)
    }
}

/// The "Connect to Soroi" form in Settings.
pub struct Connect {
    pub server: String,
    pub pending: Option<signin::Pending>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum SyncState {
    /// No account connected. Notes stay on this computer.
    Off,
    Syncing,
    /// The time of the last good sync, in seconds since 1970.
    Done(i64),
    Failed(String),
}

pub struct OpenPage {
    pub id: String,
    pub title: String,
    pub body: Body,
    pub share_id: Option<String>,
    pub plan: Plan,
    pub updated_at: String,
    pub backlinks: Vec<Summary>,
    pub links: Links,
    /// The doc has formatting the editor would lose. The title still saves.
    pub read_only: bool,
    /// Local edits count up. A save sends the count and confirms it back.
    pub rev: u64,
    pub saved_rev: u64,
    pub in_flight: Option<u64>,
    pub edited_at: Instant,
    pub retry_at: Option<Instant>,
    pub save_error: Option<String>,
    pub focus_title: bool,
    pub uploads: Vec<u64>,
    pub confirm_delete: Option<Instant>,
}

impl OpenPage {
    pub fn dirty(&self) -> bool {
        self.rev > self.saved_rev
    }
}

#[derive(Default)]
pub struct Search {
    pub query: String,
    pub index: usize,
    pub hits: Vec<Hit>,
    pub seq: u64,
    pub sent: String,
    pub typed_at: Option<Instant>,
}

pub struct Notes {
    /// The connected Soroi account. None keeps every page on this computer only.
    pub account: Option<Account>,
    pub sync: SyncState,
    pub worker: Worker,
    pub pages: Vec<Summary>,
    pub loaded: bool,
    pub open: Option<OpenPage>,
    /// A page asked for, not loaded yet.
    pub opening: Option<String>,
    pub images: Images,
    pub search: Option<Search>,
    pub last_list: Instant,
    pub ticket: u64,
    pub error: Option<String>,
    /// The title of a page asked for from search. It opens when the server confirms it.
    pub open_created: Option<String>,
    /// The open date menu.
    pub when: Option<views::when::Menu>,
    /// Shows every planned page in the sidebar.
    pub all_planned: bool,
    /// A narrow window shows the page list instead of the open page.
    pub list: bool,
}

struct Shot {
    path: PathBuf,
    frames: u32,
    requested: bool,
    image: Arc<Mutex<Option<Arc<ColorImage>>>>,
    started: Instant,
    screen: Option<String>,
}

pub struct App {
    pub notes: Box<Notes>,
    pub connect: Connect,
    pub settings_open: bool,
    pub bug: soroi_desktop_report::BugDialog,
    pub settings: Settings,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub theme_menu: bool,
    pub toast: Option<(String, Instant)>,
    signin_tx: Sender<signin::Event>,
    signin_rx: Receiver<signin::Event>,
    signing_out: Option<JoinHandle<bool>>,
    asks: Receiver<Ask>,
    listening: bool,
    shot: Option<Shot>,
}

fn notes(account: Option<Account>, backend: Backend, ctx: &egui::Context) -> Box<Notes> {
    let worker = Worker::spawn(backend, ctx.clone());
    worker.send(Cmd::List);
    let sync = if account.is_some() { SyncState::Syncing } else { SyncState::Off };
    Box::new(Notes {
        account,
        sync,
        worker,
        pages: Vec::new(),
        loaded: false,
        open: None,
        opening: None,
        images: Images::default(),
        search: None,
        last_list: Instant::now(),
        ticket: 0,
        error: None,
        open_created: None,
        when: None,
        all_planned: false,
        list: false,
    })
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
        let server = opts
            .server
            .clone()
            .or_else(|| std::env::var("SOROI_NOTES_URL").ok())
            .unwrap_or_else(|| DEFAULT_SERVER.to_string());
        let ctx = &cc.egui_ctx;
        let mut problem = None;
        let notes = if opts.demo {
            notes(None, Backend::Demo(Arc::new(Mutex::new(Demo::new()))), ctx)
        } else {
            let account = Account::load();
            let store = match Store::default_dir().ok_or("No data folder.".to_string()).and_then(Store::open) {
                Ok(s) => s,
                Err(e) => {
                    problem = Some(format!("{e} Pages are not saved."));
                    Store::memory()
                }
            };
            let list = store.list();
            let asked = opts.open.clone().filter(|id| list.iter().any(|p| p.id == *id));
            let first = asked.or_else(|| list.first().map(|p| p.id.clone()));
            // After a restart the reminder process may not run yet.
            if opts.screenshot.is_none() && list.iter().any(|p| p.plan.when.is_some_and(|w| w.remind.is_some())) {
                instance::start_reminders();
            }
            let local = Local {
                store: Arc::new(Mutex::new(store)),
                cloud: Arc::new(Mutex::new(account.as_ref().map(|a| Api::new(&a.server, &a.token)))),
            };
            let mut n = notes(account, Backend::Local(local), ctx);
            // Opens the last page, or a blank one on the first start, so typing can begin at once.
            match first.filter(|_| !opts.new) {
                Some(id) => open_id(&mut n, &id),
                None => n.worker.send(Cmd::Create(String::new())),
            }
            n.worker.sync();
            n
        };
        let (signin_tx, signin_rx) = channel();
        let (ask_tx, asks) = channel();
        let listening = !opts.demo && opts.screenshot.is_none();
        if listening {
            instance::listen(ctx.clone(), ask_tx);
        }
        let shot = opts.screenshot.map(|path| Shot {
            path,
            frames: 0,
            requested: false,
            image: Arc::new(Mutex::new(None)),
            started: Instant::now(),
            screen: opts.screen.clone(),
        });
        let mut app = App {
            notes,
            connect: Connect {
                server,
                pending: None,
                error: None,
            },
            settings_open: opts.screen.as_deref() == Some("settings"),
            bug: Default::default(),
            settings,
            system_palette: theme::detect_system(),
            applied: None,
            theme_menu: false,
            toast: None,
            signin_tx,
            signin_rx,
            signing_out: None,
            asks,
            listening,
            shot,
        };
        if let Some(p) = problem {
            app.toast(p);
        }
        app
    }

    pub fn palette(&self, ctx: &egui::Context) -> Palette {
        match self.settings.theme {
            Choice::Fixed(p) => p,
            Choice::System => self.system_palette.unwrap_or_else(|| match ctx.system_theme() {
                Some(egui::Theme::Light) => Palette::RosePineDawn,
                _ => Palette::RosePine,
            }),
        }
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
    }

    /// Starts the browser sign-in. The pages stay usable while it waits.
    pub fn start_connect(&mut self, ctx: &egui::Context) {
        let c = &mut self.connect;
        let server = c.server.trim().trim_end_matches('/').to_string();
        if !(server.starts_with("https://") || server.starts_with("http://")) {
            c.error = Some("The address starts with https://".into());
            return;
        }
        c.error = None;
        match signin::start(&server, ctx.clone(), self.signin_tx.clone()) {
            Ok(p) => c.pending = Some(p),
            Err(e) => c.error = Some(e),
        }
    }

    /// Stops syncing and ends the sign-in here and on the server. Every page stays here.
    pub fn disconnect(&mut self, ctx: &egui::Context, message: Option<String>) {
        let n = &mut self.notes;
        if let Some(a) = n.account.take() {
            Account::forget();
            self.signing_out = Some(signin::sign_out(a, ctx.clone()));
        }
        if let Backend::Local(l) = &n.worker.backend {
            *l.cloud.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        n.sync = SyncState::Off;
        self.connect.error = message;
    }

    fn take_sign_in(&mut self, ctx: &egui::Context) {
        if signin::sign_out_failed(&mut self.signing_out) {
            self.toast(signin::NOT_SIGNED_OUT);
        }
        while let Ok(ev) = self.signin_rx.try_recv() {
            match ev {
                signin::Event::Done(a) => {
                    if let Err(e) = a.save() {
                        eprintln!("soroi-notes: cannot save the sign-in: {e}");
                    }
                    let n = &mut self.notes;
                    if let Backend::Local(l) = &n.worker.backend {
                        l.store().claim(&format!("{} {} {}", a.server, a.workspace, a.email));
                        *l.cloud.lock().unwrap_or_else(|e| e.into_inner()) = Some(Api::new(&a.server, &a.token));
                    }
                    self.connect.server = a.server.clone();
                    self.connect.pending = None;
                    self.connect.error = None;
                    n.account = Some(a);
                    n.sync = SyncState::Syncing;
                    n.worker.sync();
                    ctx.send_viewport_cmd(ViewportCommand::Focus);
                    self.toast("Connected to Soroi. Your notes sync now.");
                }
                signin::Event::Failed(e) => {
                    self.connect.pending = None;
                    self.connect.error = Some(e);
                }
            }
        }
    }

    /// Applies worker answers. Returns an error that ends the session.
    fn take_messages(&mut self, ctx: &egui::Context) -> Option<ApiError> {
        let n = &mut self.notes;
        let mut toast = None;
        let mut fatal = None;
        while let Ok(msg) = n.worker.rx.try_recv() {
            match msg {
                Msg::Pages(pages) => {
                    n.loaded = true;
                    n.error = None;
                    n.pages = pages;
                    if let Some(o) = &mut n.open {
                        o.links.pages = links_of(&n.pages);
                        let newer = n.pages.iter().find(|p| p.id == o.id).is_some_and(|p| p.updated_at > o.updated_at);
                        if newer && !o.dirty() && o.in_flight.is_none() && n.opening.is_none() {
                            n.opening = Some(o.id.clone());
                            n.worker.send(Cmd::Get(o.id.clone()));
                        }
                        if !n.pages.iter().any(|p| p.id == o.id) && !o.dirty() {
                            n.open = None;
                            toast = Some("The page was deleted on another device.".to_string());
                        }
                    }
                }
                Msg::Page(p) => {
                    if n.opening.as_deref() == Some(&p.id) {
                        n.opening = None;
                        let focus = n.open.as_ref().is_some_and(|o| o.id == p.id && o.focus_title);
                        n.open = Some(open_page(p, &n.pages, focus));
                    }
                }
                Msg::PageFailed(id, e) => {
                    if n.opening.as_deref() == Some(&id) {
                        n.opening = None;
                    }
                    if e == ApiError::Unauthorized {
                        fatal = Some(e);
                    } else {
                        toast = Some(e.to_string());
                    }
                }
                Msg::Created(s) => {
                    let asked = n.open_created.as_deref() == Some(s.title.as_str());
                    let open_it = s.title.is_empty() || asked;
                    if asked {
                        n.open_created = None;
                    }
                    n.pages.insert(0, s.clone());
                    n.worker.sync();
                    if let Some(o) = &mut n.open {
                        o.links.pages = links_of(&n.pages);
                    }
                    if open_it {
                        flush(n);
                        let blank = s.title.is_empty();
                        let page = Page {
                            id: s.id,
                            title: s.title,
                            doc: doc::from_markdown("", &Links::default()),
                            share_id: None,
                            updated_at: s.updated_at,
                            plan: s.plan,
                            backlinks: Vec::new(),
                        };
                        n.open = Some(open_page(page, &n.pages, blank));
                        n.opening = None;
                    }
                }
                Msg::Saved { id, rev, summary } => {
                    if let Some(o) = n.open.as_mut().filter(|o| o.id == id) {
                        o.saved_rev = o.saved_rev.max(rev);
                        o.in_flight = None;
                        o.save_error = None;
                        o.retry_at = None;
                        o.updated_at = summary.updated_at.clone();
                    }
                    n.pages.retain(|p| p.id != id);
                    n.pages.insert(0, summary);
                    n.worker.sync();
                    if let Some(o) = &mut n.open {
                        o.links.pages = links_of(&n.pages);
                    }
                }
                Msg::SaveFailed { id, error, .. } => {
                    if error == ApiError::Unauthorized {
                        fatal = Some(error.clone());
                    }
                    if let Some(o) = n.open.as_mut().filter(|o| o.id == id) {
                        o.in_flight = None;
                        o.save_error = Some(error.to_string());
                        o.retry_at = Some(Instant::now() + Duration::from_secs(5));
                    }
                }
                Msg::Planned(summary) => {
                    if let Some(p) = n.pages.iter_mut().find(|p| p.id == summary.id) {
                        *p = summary;
                    }
                }
                Msg::Removed(id) => {
                    n.pages.retain(|p| p.id != id);
                    n.worker.sync();
                    if n.open.as_ref().is_some_and(|o| o.id == id) {
                        n.open = None;
                    }
                    toast = Some("Page deleted.".into());
                }
                Msg::Hits(seq, hits) => {
                    if let Some(s) = n.search.as_mut().filter(|s| s.seq == seq) {
                        s.hits = hits;
                    }
                }
                Msg::Shared(id, share) => {
                    if let Some(p) = n.pages.iter_mut().find(|p| p.id == id) {
                        p.shared = share.is_some();
                    }
                    if let Some(o) = n.open.as_mut().filter(|o| o.id == id) {
                        o.share_id = share.clone();
                    }
                    toast = Some(match share {
                        Some(s) => {
                            ctx.copy_text(format!("{}/s/{s}", n.worker.backend.base()));
                            "Share link copied. Anyone with it can read the page.".into()
                        }
                        None => "Sharing is off. The old link no longer works.".into(),
                    });
                }
                Msg::Image(src, result) => n.images.put(ctx, src, result),
                Msg::Uploaded { url, ticket } => {
                    if let Some(o) = n.open.as_mut().filter(|o| o.uploads.contains(&ticket)) {
                        o.uploads.retain(|t| *t != ticket);
                        o.body.text = o
                            .body
                            .text
                            .replace(&format!("(upload:{ticket})"), &format!("({})", doc::inline::escape_href(&url)));
                        o.rev += 1;
                        o.edited_at = Instant::now();
                    }
                }
                Msg::UploadFailed { ticket, error } => {
                    if let Some(o) = n.open.as_mut().filter(|o| o.uploads.contains(&ticket)) {
                        o.uploads.retain(|t| *t != ticket);
                        remove_placeholder(&mut o.body.text, ticket);
                    }
                    if !error.is_empty() {
                        toast = Some(error);
                    }
                }
                Msg::Failed(e) => {
                    if e == ApiError::Unauthorized {
                        fatal = Some(e);
                    } else if n.loaded {
                        toast = Some(e.to_string());
                    } else {
                        n.error = Some(e.to_string());
                    }
                }
                Msg::Syncing => {
                    if n.account.is_some() {
                        n.sync = SyncState::Syncing;
                    }
                }
                Msg::Synced(result) => {
                    if n.account.is_none() {
                        continue;
                    }
                    match result {
                        Ok(o) => {
                            n.sync = SyncState::Done(crate::format::now());
                            if o.changed {
                                n.worker.send(Cmd::List);
                            }
                            if o.conflicts > 0 {
                                toast = Some("A page changed here and on Soroi. Both versions are kept.".into());
                            } else if let Some(r) = o.refused.first() {
                                toast = Some(format!("Not synced: {r}"));
                            }
                        }
                        Err(ApiError::Unauthorized) => fatal = Some(ApiError::Unauthorized),
                        Err(e) => n.sync = SyncState::Failed(e.to_string()),
                    }
                }
            }
        }
        if let Some(t) = toast {
            self.toast(t);
        }
        fatal
    }

    pub fn open(&mut self, id: &str) {
        open_id(&mut self.notes, id);
    }

    pub fn set_plan(&mut self, id: &str, plan: Plan) {
        let n = &mut self.notes;
        let mut reminds = false;
        if let Some(p) = n.pages.iter_mut().find(|p| p.id == id) {
            reminds = p.plan.when.and_then(|w| w.remind).is_none();
            p.plan = plan;
        }
        if let Some(o) = n.open.as_mut().filter(|o| o.id == id) {
            o.plan = plan;
        }
        n.worker.send(Cmd::Plan(id.to_string(), plan));
        reminds &= plan.when.is_some_and(|w| w.remind.is_some());
        let demo = matches!(n.worker.backend, Backend::Demo(_));
        if reminds && !demo && !instance::start_reminders() {
            self.toast("Reminders need Dayglass, the Soroi calendar. Install it to get notifications.");
        }
    }

    pub fn toggle_when(&mut self, anchor: egui::Rect) {
        let n = &mut self.notes;
        n.when = match (&n.when, &n.open) {
            (None, Some(o)) => Some(views::when::Menu::new(&o.id, &o.plan, anchor, plan::now().date())),
            _ => None,
        };
    }

    /// Requests from later starts of Notes, and from Dayglass.
    fn take_asks(&mut self, ctx: &egui::Context) {
        while let Ok(ask) = self.asks.try_recv() {
            match ask {
                Ask::Focus => instance::focus(ctx),
                Ask::Open(id) => {
                    if self.notes.pages.iter().any(|p| p.id == id) {
                        self.open(&id);
                    }
                    instance::focus(ctx);
                }
                Ask::New => {
                    self.new_page();
                    instance::focus(ctx);
                }
                Ask::Done(id, done) => {
                    let plan = self.notes.pages.iter().find(|p| p.id == id).map(|p| p.plan);
                    if let Some(plan) = plan.filter(|p| p.done.is_some()) {
                        self.set_plan(&id, Plan { done: Some(done), ..plan });
                    }
                }
                Ask::Add(file) => {
                    let page: Option<serde_json::Value> =
                        std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str(&t).ok());
                    let _ = std::fs::remove_file(&file);
                    if let Some(p) = page {
                        let title = p["title"].as_str().unwrap_or_default().to_string();
                        let doc = crate::doc::from_markdown(p["markdown"].as_str().unwrap_or_default(), &Default::default());
                        self.notes.worker.send(Cmd::Insert(title, doc));
                    }
                }
            }
        }
    }

    pub fn new_page(&mut self) {
        self.notes.list = false;
        self.notes.worker.send(Cmd::Create(String::new()));
    }

    /// Starts an upload and puts a placeholder line after the cursor's line.
    pub fn add_image(&mut self, ctx: &egui::Context, bytes: Vec<u8>, name: String) {
        let n = &mut self.notes;
        let Some(o) = n.open.as_mut().filter(|o| !o.read_only) else {
            return;
        };
        let Some(mime) = crate::backend::image_mime(&name) else {
            self.toast("Only PNG, JPEG, GIF, WebP and AVIF images work.");
            return;
        };
        n.ticket += 1;
        let ticket = n.ticket;
        insert_placeholder(ctx, o, ticket);
        n.worker.upload(bytes, mime.to_string(), name, ticket);
    }

    /// Opens the system file picker, then uploads the picked image.
    pub fn pick_image(&mut self, ctx: &egui::Context) {
        let n = &mut self.notes;
        let Some(o) = n.open.as_mut().filter(|o| !o.read_only) else {
            return;
        };
        n.ticket += 1;
        let ticket = n.ticket;
        insert_placeholder(ctx, o, ticket);
        n.worker.pick_and_upload(ticket);
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.bug.is_open() {
            return;
        }
        let (k, n_key, s, date, task) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::COMMAND, Key::K),
                i.consume_key(Modifiers::COMMAND, Key::N),
                i.consume_key(Modifiers::COMMAND, Key::S),
                i.consume_key(Modifiers::COMMAND, Key::D),
                i.consume_key(Modifiers::COMMAND, Key::T),
            )
        });
        if date && let Some(rect) = views::page::date_chip(ctx) {
            self.toggle_when(rect);
        }
        if task && let Some((id, plan)) = self.notes.open.as_ref().map(|o| (o.id.clone(), o.plan)) {
            let done = if plan.done.is_some() { None } else { Some(false) };
            self.set_plan(&id, Plan { done, ..plan });
        }
        let n = &mut self.notes;
        if k {
            n.search = if n.search.is_some() { None } else { Some(Search::default()) };
        }
        if n_key {
            n.worker.send(Cmd::Create(String::new()));
        }
        if s {
            flush(n);
        }
        if n.when.is_some() && n.search.is_none() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            n.when = None;
        }
        if n.search.is_some() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            n.search = None;
        }
    }

    fn tick(&mut self, ctx: &egui::Context) {
        let n = &mut self.notes;
        if n.last_list.elapsed() > POLL_EVERY && ctx.input(|i| i.focused) {
            n.last_list = Instant::now();
            n.worker.send(Cmd::List);
        }
        if let Some(o) = &mut n.open {
            let waited = o.edited_at.elapsed() >= SAVE_AFTER && o.retry_at.is_none_or(|r| Instant::now() >= r);
            if o.dirty() && waited {
                save(&n.worker, o);
            }
            if o.dirty() {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }
        if let Some(s) = &mut n.search {
            let q = s.query.trim().to_string();
            if q.chars().count() >= 2 && q != s.sent && s.typed_at.is_some_and(|t| t.elapsed() > Duration::from_millis(180)) {
                s.seq += 1;
                s.sent = q.clone();
                n.worker.send(Cmd::Search(q, s.seq));
            } else if s.typed_at.is_some() && q != s.sent {
                ctx.request_repaint_after(Duration::from_millis(200));
            }
        }
        ctx.request_repaint_after(POLL_EVERY);
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        shot.frames += 1;
        let screen = shot.screen.clone();
        let frames = shot.frames;
        if frames == 3 {
            let n = &mut self.notes;
            match screen.as_deref() {
                Some("empty") => {}
                Some("links") => {
                    if let Some(p) = n.pages.get(2).cloned() {
                        open_id(n, &p.id);
                    }
                }
                _ => {
                    if let Some(p) = n.pages.first().cloned() {
                        open_id(n, &p.id);
                    }
                }
            }
        }
        if frames == 8 {
            let n = &mut self.notes;
            match screen.as_deref() {
                Some("palette") => {
                    n.search = Some(Search {
                        query: "road".into(),
                        typed_at: Some(Instant::now()),
                        ..Search::default()
                    })
                }
                Some("when") => {
                    if let Some(rect) = views::page::date_chip(ctx) {
                        self.toggle_when(rect);
                    }
                }
                Some("links") => {
                    if let Some(o) = &mut n.open {
                        o.body.text.push_str("\n\nSee [[La");
                        let ci = o.body.text.chars().count();
                        let id = editor::editor_id(&o.id);
                        ctx.memory_mut(|m| m.request_focus(id));
                        let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
                        state
                            .cursor
                            .set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(ci))));
                        TextEdit::store_state(ctx, id, state);
                    }
                }
                _ => {}
            }
        }
        if frames == 8 && screen.as_deref() == Some("links") {
            editor::ASSUME_FOCUS.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        let Some(shot) = &mut self.shot else { return };
        if !shot.requested && shot.frames >= 40 {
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

pub fn links_of(pages: &[Summary]) -> Vec<(String, String)> {
    pages.iter().map(|p| (p.id.clone(), p.title.clone())).collect()
}

fn open_page(p: Page, pages: &[Summary], focus_title: bool) -> OpenPage {
    let mut links = Links::new(links_of(pages));
    links.preferred = doc::link_ids(&p.doc).into_iter().collect();
    let (text, read_only) = match doc::editable(&p.doc, &links) {
        Some(md) => (md, false),
        None => (doc::to_markdown(&p.doc, &links), true),
    };
    OpenPage {
        id: p.id,
        title: p.title,
        body: Body { text, menu: None },
        share_id: p.share_id,
        plan: p.plan,
        updated_at: p.updated_at,
        backlinks: p.backlinks,
        links,
        read_only,
        rev: 0,
        saved_rev: 0,
        in_flight: None,
        edited_at: Instant::now(),
        retry_at: None,
        save_error: None,
        focus_title,
        uploads: Vec::new(),
        confirm_delete: None,
    }
}

fn open_id(n: &mut Notes, id: &str) {
    n.list = false;
    if n.open.as_ref().is_some_and(|o| o.id == id) {
        return;
    }
    flush(n);
    n.search = None;
    n.when = None;
    n.opening = Some(id.to_string());
    n.worker.send(Cmd::Get(id.to_string()));
}

/// Sends the open page's edits now. Uploads in progress wait for their address.
pub fn flush(n: &mut Notes) {
    if let Some(o) = &mut n.open
        && o.dirty()
    {
        save(&n.worker, o);
    }
}

fn save(worker: &Worker, o: &mut OpenPage) {
    if o.in_flight.is_some() || !o.uploads.is_empty() {
        return;
    }
    let doc = (!o.read_only).then(|| doc::from_markdown(&o.body.text, &o.links));
    worker.send(Cmd::Update {
        id: o.id.clone(),
        title: Some(o.title.clone()),
        doc,
        rev: o.rev,
    });
    o.in_flight = Some(o.rev);
    o.retry_at = None;
}

fn insert_placeholder(ctx: &egui::Context, o: &mut OpenPage, ticket: u64) {
    let id = editor::editor_id(&o.id);
    let cursor = TextEdit::load_state(ctx, id)
        .and_then(|s| s.cursor.char_range())
        .map(|r| r.primary.index.0);
    let text = &mut o.body.text;
    let at = cursor.map_or(text.len(), |ci| text.char_indices().nth(ci).map_or(text.len(), |(b, _)| b));
    let line_end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    let line = format!("![](upload:{ticket})");
    let insert = if text.is_empty() { line } else { format!("\n{line}") };
    text.insert_str(line_end, &insert);
    o.uploads.push(ticket);
}

fn remove_placeholder(text: &mut String, ticket: u64) {
    let line = format!("![](upload:{ticket})");
    for pattern in [format!("\n{line}"), line] {
        if let Some(at) = text.find(&pattern) {
            text.replace_range(at..at + pattern.len(), "");
            return;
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
        crate::theme::title_bar(ui, &t, "Notes");
        self.take_sign_in(&ctx);
        if self.take_messages(&ctx).is_some() && self.notes.account.is_some() {
            self.disconnect(&ctx, Some("Your Soroi sign-in ended. Connect again to keep syncing.".into()));
            self.toast("Soroi sign-in ended. Your notes stay on this computer.");
        }
        self.take_asks(&ctx);
        self.keys(&ctx);
        self.tick(&ctx);

        Frame::NONE.fill(t.base).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            views::shell::show(ui, &t, self);
        });
        views::shell::overlays(&ctx, &t, self);
        self.screenshot(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(t) = self.signing_out.take() {
            let _ = t.join();
        }
        if self.listening {
            instance::release();
        }
        // Unsaved edits go out before the window closes. The call waits for the answer.
        let n = &mut self.notes;
        if let Some(o) = &n.open
            && o.dirty()
            && o.uploads.is_empty()
        {
            let doc = (!o.read_only).then(|| doc::from_markdown(&o.body.text, &o.links));
            if let Err(e) = n.worker.backend.update(&o.id, Some(&o.title), doc.as_ref()) {
                eprintln!("soroi-notes: last edits not saved: {e}");
                soroi_desktop_report::capture_message(&format!("last edits not saved: {e}"));
            }
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
}

fn save_png(path: &std::path::Path, img: &ColorImage) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let [w, h] = img.size;
    let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&bytes).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_come_out_cleanly() {
        let mut text = "a\n![](upload:3)\nb".to_string();
        remove_placeholder(&mut text, 3);
        assert_eq!(text, "a\nb");
        let mut only = "![](upload:1)".to_string();
        remove_placeholder(&mut only, 1);
        assert_eq!(only, "");
    }
}
