use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage, Key, Modifiers, Ui, ViewportCommand};

use crate::account::Account;
use crate::api::{Api, ApiError};
use crate::doc::Block;
use crate::editor::Editor;
use crate::files::{self, Picked};
use crate::images::Images;
use crate::model::Document;
use crate::settings::Settings;
use crate::signin;
use crate::store::Store;
use crate::sync::{self, Ask, Outcome};
use crate::theme::{self, Choice, Palette, Theme};
use crate::views;

#[derive(Default)]
pub struct Options {
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    pub demo: bool,
    pub open: Option<PathBuf>,
    pub list: bool,
    pub settings: bool,
    pub doc: Option<String>,
    /// Screenshots: select this text in the open document.
    pub select: Option<String>,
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
                "--doc" => o.doc = Some(value()?),
                "--select" => o.select = Some(value()?),
                "--demo" => o.demo = true,
                "--list" => o.list = true,
                "--settings" => o.settings = true,
                s if s.starts_with('-') => return Err(format!("unknown argument {a}")),
                _ => o.open = Some(PathBuf::from(a)),
            }
        }
        Ok(o)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SyncStatus {
    Off,
    Syncing,
    Done(Instant),
    Failed(String),
}

pub struct Connect {
    pub server: String,
    pub pending: Option<signin::Pending>,
    tx: Sender<signin::Event>,
    rx: Receiver<signin::Event>,
    signing_out: Option<JoinHandle<bool>>,
    pub error: Option<String>,
}

struct Link {
    tx: Sender<Ask>,
    rx: Receiver<Outcome>,
    busy: bool,
    last: Option<Instant>,
}

/// The server's answer to turning a document's public link on or off.
struct Shared {
    doc: String,
    result: Result<Option<String>, String>,
}

struct Toast {
    ok: bool,
    text: String,
    at: Instant,
}

struct Shot {
    path: PathBuf,
    frames: usize,
    requested: bool,
    image: Arc<Mutex<Option<Arc<ColorImage>>>>,
    started: Instant,
}

const SAVE_AFTER: Duration = Duration::from_millis(600);
const SYNC_AFTER_EDIT: Duration = Duration::from_secs(4);

pub struct App {
    pub docs: Vec<Document>,
    store: Store,
    pub editor: Option<Editor>,
    /// The title field of the open document.
    pub title: String,
    pub settings: Settings,
    pub settings_open: bool,
    pub bug: soroi_desktop_report::BugDialog,
    pub demo: bool,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    unsaved: HashSet<String>,
    last_change: Option<Instant>,
    pub account: Option<Account>,
    pub sync_status: SyncStatus,
    link: Option<Link>,
    pub connect: Connect,
    pub confirm_delete: Option<String>,
    pub query: String,
    picked_tx: Sender<Picked>,
    picked_rx: Receiver<Picked>,
    toast: Option<Toast>,
    shot: Option<Shot>,
    shared_tx: Sender<Shared>,
    shared_rx: Receiver<Shared>,
    pub sharing: bool,
    pub images: Images,
    select: Option<String>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        crate::fonts::install(&cc.egui_ctx);
        // Screenshots start from the defaults, so they never show this machine's saved choices.
        let mut settings = if opts.screenshot.is_some() { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let demo = opts.demo;
        let store = Store::new(if demo { None } else { crate::store::default_dir() });
        let docs = if demo { crate::demo::documents() } else { store.load_all() };
        let account = if demo { None } else { Account::load() };
        let (tx, rx) = mpsc::channel();
        let (picked_tx, picked_rx) = mpsc::channel();
        let (shared_tx, shared_rx) = mpsc::channel();
        let mut app = App {
            docs,
            store,
            editor: None,
            title: String::new(),
            connect: Connect { server: settings.server.clone(), pending: None, tx, rx, signing_out: None, error: None },
            settings,
            settings_open: opts.settings,
            bug: Default::default(),
            demo,
            system_palette: theme::detect_system(),
            applied: None,
            unsaved: HashSet::new(),
            last_change: None,
            account: None,
            sync_status: SyncStatus::Off,
            link: None,
            confirm_delete: None,
            query: String::new(),
            picked_tx,
            picked_rx,
            toast: None,
            shared_tx,
            shared_rx,
            sharing: false,
            images: Images::default(),
            select: opts.select.clone(),
            shot: opts.screenshot.map(|path| Shot {
                path,
                frames: 0,
                requested: false,
                image: Arc::new(Mutex::new(None)),
                started: Instant::now(),
            }),
        };
        if let Some(a) = account {
            app.start_sync(&cc.egui_ctx, a);
        }
        if let Some(p) = &opts.open {
            app.import_file(p);
        } else if !opts.list {
            let wanted = opts.doc.as_deref().and_then(|b| app.docs.iter().find(|d| d.title == b || d.id == b));
            // Opens on the newest document, ready to type. A first start gets an empty document,
            // unless sync will bring the documents from Soroi.
            if let Some(id) = wanted.or(app.docs.first()).map(|d| d.id.clone()) {
                app.open(&id);
            } else if app.account.is_none() {
                app.new_doc();
            }
        }
        app
    }

    pub fn palette(&self, ctx: &egui::Context) -> Palette {
        match self.settings.theme {
            Choice::Fixed(p) => p,
            Choice::System => self.system_palette.unwrap_or_else(|| fallback(ctx)),
        }
    }

    pub fn system_palette(&self, ctx: &egui::Context) -> Palette {
        self.system_palette.unwrap_or_else(|| fallback(ctx))
    }

    pub fn toast(&mut self, ok: bool, text: impl Into<String>) {
        self.toast = Some(Toast { ok, text: text.into(), at: Instant::now() });
    }

    // ---- Documents ----

    pub fn doc_index(&self) -> Option<usize> {
        let id = &self.editor.as_ref()?.doc_id;
        self.docs.iter().position(|d| &d.id == id)
    }

    pub fn doc(&self) -> Option<&Document> {
        self.doc_index().map(|i| &self.docs[i])
    }

    pub fn changed(&mut self, id: &str) {
        self.unsaved.insert(id.to_string());
        self.last_change = Some(Instant::now());
    }

    pub fn open(&mut self, id: &str) {
        self.close();
        if let Some(d) = self.docs.iter().find(|d| d.id == id) {
            self.title = d.title.clone();
            self.editor = Some(Editor::new(d));
        }
    }

    pub fn close(&mut self) {
        if self.editor.is_some() {
            self.rename();
        }
        self.editor = None;
    }

    pub fn new_doc(&mut self) {
        let d = Document::new("");
        let id = d.id.clone();
        self.docs.insert(0, d);
        self.changed(&id);
        self.open(&id);
    }

    pub fn rename(&mut self) {
        let Some(i) = self.doc_index() else { return };
        let title: String = self.title.trim().chars().take(200).collect();
        if self.docs[i].title != title {
            self.docs[i].title = title;
            self.docs[i].touch();
            let id = self.docs[i].id.clone();
            self.changed(&id);
        }
    }

    pub fn delete_doc(&mut self, id: &str) {
        if self.editor.as_ref().is_some_and(|e| e.doc_id == id) {
            self.editor = None;
        }
        if let Some(i) = self.docs.iter().position(|d| d.id == id) {
            let d = self.docs.remove(i);
            self.unsaved.remove(id);
            self.store.remove(&d);
            self.sync_soon();
        }
        self.confirm_delete = None;
    }

    pub fn set_page_size(&mut self, size: crate::layout::PageSize) {
        let Some(i) = self.doc_index() else { return };
        if self.docs[i].page_size != size {
            self.docs[i].page_size = size;
            self.docs[i].touch();
            let id = self.docs[i].id.clone();
            self.changed(&id);
        }
    }

    pub fn import_file(&mut self, path: &Path) {
        match files::read(path) {
            Ok((doc, size)) => {
                let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                let mut d = Document::new(&name);
                d.doc = doc;
                if let Some(size) = size {
                    d.page_size = size;
                }
                let id = d.id.clone();
                self.docs.insert(0, d);
                self.changed(&id);
                self.open(&id);
            }
            Err(e) => self.toast(false, format!("Cannot open {}: {e}", path.display())),
        }
    }

    pub fn pick_file(&self, ctx: &egui::Context) {
        files::open(self.picked_tx.clone(), ctx.clone());
    }

    /// The open document as a PDF or Word file: its file name and its bytes.
    fn exported(&mut self, ctx: &egui::Context, pdf: bool) -> Result<(String, Vec<u8>), String> {
        self.rename();
        let d = self.doc().ok_or("No document is open.")?;
        let name = format!("{}.{}", d.shown_title().replace(['/', '\\'], "-"), if pdf { "pdf" } else { "docx" });
        let bytes = if pdf { crate::pdf::export(ctx, d, &self.images)? } else { crate::docx::export(d, &self.images)? };
        Ok((name, bytes))
    }

    pub fn export(&mut self, ctx: &egui::Context, pdf: bool) {
        match self.exported(ctx, pdf) {
            Ok((name, b)) => files::save(name, if pdf { "pdf" } else { "docx" }, b, self.picked_tx.clone(), ctx.clone()),
            Err(e) => self.toast(false, e),
        }
    }

    pub fn copy_file(&mut self, ctx: &egui::Context, pdf: bool) {
        let copied = self.exported(ctx, pdf).and_then(|(name, b)| soroi_desktop_files::copy_bytes("soroi-docs", &name, &b).map(|()| name));
        match copied {
            Ok(name) => self.toast(true, format!("Copied {name}. Paste it in a folder, mail or chat.")),
            Err(e) => self.toast(false, e),
        }
    }

    /// Saves the document as a Word file in Downloads and shows it in the file manager.
    pub fn show_file(&mut self, ctx: &egui::Context) {
        let saved = self.exported(ctx, false).and_then(|(name, b)| soroi_desktop_files::save_in(&soroi_desktop_files::downloads(), &name, &b));
        match saved.and_then(|p| soroi_desktop_files::reveal(&p).map(|()| p)) {
            Ok(p) => self.toast(true, format!("Saved {}.", p.display())),
            Err(e) => self.toast(false, e),
        }
    }

    // ---- Keys outside the editor ----

    fn keys(&mut self, ctx: &egui::Context) {
        if self.bug.is_open() {
            return;
        }
        if self.settings_open {
            return;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::N)) {
            self.new_doc();
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::O)) {
            self.pick_file(ctx);
        }
        if self.editor.is_some() && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::P)) {
            self.export(ctx, true);
        }
    }

    // ---- Saving and sync ----

    fn save_due(&mut self, force: bool) {
        if self.unsaved.is_empty() {
            return;
        }
        if !force && self.last_change.is_some_and(|t| t.elapsed() < SAVE_AFTER) {
            return;
        }
        for id in std::mem::take(&mut self.unsaved) {
            if let Some(d) = self.docs.iter().find(|d| d.id == id)
                && let Err(e) = self.store.save(d)
            {
                self.toast(false, e);
            }
        }
    }

    /// Turns the open document's public link on (and copies it) or off. Needs a Soroi connection
    /// and a document the server already has.
    pub fn share(&mut self, ctx: &egui::Context, on: bool) {
        let Some(account) = &self.account else {
            self.toast(false, "Connect to Soroi in Settings to share a document.");
            return;
        };
        let Some(d) = self.doc() else { return };
        if d.sync.base.is_none() {
            self.sync_now();
            self.toast(false, "The document is not on Soroi yet. Try again after the sync.");
            return;
        }
        let api = Api::new(&account.server, &account.token);
        let (doc, tx, ctx) = (d.id.clone(), self.shared_tx.clone(), ctx.clone());
        self.sharing = true;
        std::thread::spawn(move || {
            let result = api.set_shared(&doc, on).map_err(|e| e.to_string());
            let _ = tx.send(Shared { doc, result });
            ctx.request_repaint();
        });
    }

    fn poll_shared(&mut self, ctx: &egui::Context) {
        let Ok(done) = self.shared_rx.try_recv() else { return };
        self.sharing = false;
        let share_id = match done.result {
            Ok(id) => id,
            Err(e) => return self.toast(false, e),
        };
        if let Some(d) = self.docs.iter_mut().find(|d| d.id == done.doc) {
            d.share_id = share_id.clone();
            self.unsaved.insert(done.doc);
        }
        match (share_id, &self.account) {
            (Some(id), Some(a)) => {
                ctx.copy_text(crate::api::share_url(&a.server, &id));
                self.toast(true, "Public link copied");
            }
            _ => self.toast(true, "Public link turned off"),
        }
    }

    fn sync_soon(&mut self) {
        self.last_change = Some(Instant::now());
    }

    pub fn start_sync(&mut self, ctx: &egui::Context, account: Account) {
        let (ask_tx, ask_rx) = mpsc::channel();
        let (out_tx, out_rx) = mpsc::channel();
        sync::spawn(Box::new(Api::new(&account.server, &account.token)), ask_rx, out_tx, ctx.clone());
        self.link = Some(Link { tx: ask_tx, rx: out_rx, busy: false, last: None });
        self.account = Some(account);
        self.sync_status = SyncStatus::Syncing;
        self.images.retry_failed();
    }

    pub fn sync_now(&mut self) {
        if let Some(l) = &mut self.link {
            l.last = None;
        }
    }

    fn tick_sync(&mut self, ctx: &egui::Context) {
        let Some(link) = &mut self.link else { return };
        if let Ok(outcome) = link.rx.try_recv() {
            link.busy = false;
            link.last = Some(Instant::now());
            self.sync_status = match &outcome.error {
                None => SyncStatus::Done(Instant::now()),
                Some(ApiError::Unauthorized) => SyncStatus::Failed("Sign in again in Settings.".into()),
                Some(e) => SyncStatus::Failed(e.to_string()),
            };
            self.apply_sync(outcome);
        }
        let Some(link) = &mut self.link else { return };
        let edited = self.last_change.is_some_and(|t| t.elapsed() >= SYNC_AFTER_EDIT)
            && self.docs.iter().any(|d| d.sync.dirty)
            && link.last.is_none_or(|l| self.last_change.is_some_and(|c| l < c + SYNC_AFTER_EDIT));
        let due = link.last.is_none_or(|l| l.elapsed() >= sync::EVERY) || edited;
        if !link.busy && due {
            link.busy = true;
            link.last = Some(Instant::now());
            if !matches!(self.sync_status, SyncStatus::Failed(_)) {
                self.sync_status = SyncStatus::Syncing;
            }
            let _ = link.tx.send(Ask::Now(self.docs.clone(), self.store.deleted()));
        }
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    fn apply_sync(&mut self, outcome: Outcome) {
        let done = sync::apply(&mut self.docs, outcome.updates);
        for id in &done.changed {
            if let Some(d) = self.docs.iter().find(|d| &d.id == id)
                && let Err(e) = self.store.save(d)
            {
                self.toast(false, e);
            }
        }
        for id in &done.removed {
            let mut gone = Document::new("");
            gone.id = id.clone();
            self.store.remove(&gone);
            if self.editor.as_ref().is_some_and(|e| &e.doc_id == id) {
                self.editor = None;
            }
        }
        if !done.cleared_deleted.is_empty() {
            let left: Vec<String> = self.store.deleted().into_iter().filter(|d| !done.cleared_deleted.contains(d)).collect();
            self.store.set_deleted(&left);
        }
        if done.conflicts > 0 {
            self.toast(false, "A document changed here and on the web. Both versions are kept.");
        }
        // A pulled document may replace the open one: keep the title and cursor in step.
        if let Some(e) = &mut self.editor
            && done.changed.contains(&e.doc_id)
            && let Some(d) = self.docs.iter().find(|d| d.id == e.doc_id)
        {
            self.title = d.title.clone();
            e.reset_to(d);
        }
    }

    pub fn start_connect(&mut self, ctx: &egui::Context) {
        let server = self.connect.server.trim().trim_end_matches('/').to_string();
        if !(server.starts_with("https://") || server.starts_with("http://")) {
            self.connect.error = Some("The server address starts with https://.".into());
            return;
        }
        self.settings.server = server.clone();
        self.settings.save();
        self.connect.error = None;
        match signin::start(&server, ctx.clone(), self.connect.tx.clone()) {
            Ok(p) => self.connect.pending = Some(p),
            Err(e) => self.connect.error = Some(e),
        }
    }

    fn poll_connect(&mut self, ctx: &egui::Context) {
        if signin::sign_out_failed(&mut self.connect.signing_out) {
            self.toast(false, signin::NOT_SIGNED_OUT);
        }
        let Ok(ev) = self.connect.rx.try_recv() else { return };
        self.connect.pending = None;
        match ev {
            signin::Event::Done(account) => {
                if let Err(e) = account.save() {
                    self.connect.error = Some(format!("Cannot save the sign-in: {e}"));
                    return;
                }
                self.forget_other_server(&account);
                self.toast(true, format!("Connected to {}.", if account.workspace.is_empty() { "Soroi" } else { &account.workspace }));
                self.start_sync(ctx, account);
            }
            signin::Event::Failed(e) => self.connect.error = Some(e),
        }
    }

    /// Sync bases belong to one server and workspace. Another one gets every document as new.
    fn forget_other_server(&mut self, account: &Account) {
        let who = format!("{}\n{}\n{}", account.server, account.workspace, account.email);
        let Some(dir) = crate::store::default_dir() else { return };
        let file = dir.join("synced-with");
        let before = std::fs::read_to_string(&file).unwrap_or_default();
        if before == who {
            return;
        }
        for d in &mut self.docs {
            d.sync = crate::model::SyncState { base: None, dirty: true };
            d.share_id = None;
            self.unsaved.insert(d.id.clone());
        }
        self.store.set_deleted(&[]);
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(file, who);
    }

    /// Ends the sign-in here and on the server.
    pub fn disconnect(&mut self, ctx: &egui::Context) {
        Account::forget();
        self.connect.signing_out = self.account.take().map(|a| signin::sign_out(a, ctx.clone()));
        if let Some(l) = self.link.take() {
            let _ = l.tx.send(Ask::Stop);
        }
        self.sync_status = SyncStatus::Off;
        self.toast(true, "Disconnected. Your documents stay on this computer.");
    }

    // ---- Frame ----

    fn poll_files(&mut self) {
        while let Ok(p) = self.picked_rx.try_recv() {
            match p {
                Picked::Open(path) => self.import_file(&path),
                Picked::Saved(path) => self.toast(true, format!("Saved {}", path.display())),
                Picked::Failed(e) => self.toast(false, e),
            }
        }
    }

    fn drops(&mut self, ctx: &egui::Context) {
        let paths: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        for p in paths {
            self.import_file(&p);
        }
    }

    /// Starts loading the open document's images.
    fn load_images(&mut self, ctx: &egui::Context) {
        if self.images.poll(ctx) {
            ctx.request_repaint();
        }
        let Some(d) = self.doc() else { return };
        let sources: Vec<String> = d
            .doc
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Other(v) if v["type"] == "image" => v["attrs"]["src"].as_str().map(str::to_string),
                _ => None,
            })
            .collect();
        let account = self.account.clone();
        self.images.want(ctx, sources.into_iter(), account.as_ref());
    }

    /// Screenshots: selects the first match of `--select` in the open document.
    fn apply_select(&mut self) {
        let Some(needle) = self.select.take() else { return };
        let Some(i) = self.doc_index() else { return };
        let Some(e) = &mut self.editor else { return };
        for (b, block) in self.docs[i].doc.blocks.iter().enumerate() {
            if let Some(p) = block.para()
                && let Some(at) = p.text.find(&needle)
            {
                let ch = p.text[..at].chars().count();
                e.anchor = crate::doc::edit::Pos::new(b, ch);
                e.cursor = crate::doc::edit::Pos::new(b, ch + needle.chars().count());
                return;
            }
        }
    }

    fn show_toast(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(toast) = &self.toast else { return };
        let age = toast.at.elapsed().as_secs_f32();
        let life = if toast.ok { 3.0 } else { 6.0 };
        if age > life {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        views::toast(ctx, t, toast.ok, &toast.text, ((life - age) / 0.3).clamp(0.0, 1.0));
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        shot.frames += 1;
        if !shot.requested && shot.frames >= 8 && shot.started.elapsed() > Duration::from_millis(600) {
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
        } else if shot.started.elapsed() > Duration::from_secs(60) {
            eprintln!("screenshot timed out");
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    /// One frame of the whole app, without the window. Screenshots render it offscreen.
    pub fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let t = self.palette(&ctx).theme();
        if self.applied != Some(t) {
            let v = t.visuals();
            ctx.set_visuals_of(egui::Theme::Dark, v.clone());
            ctx.set_visuals_of(egui::Theme::Light, v);
            self.applied = Some(t);
        }
        crate::theme::window::title_bar(ui, &t, "Docs");
        self.poll_files();
        self.poll_connect(&ctx);
        self.drops(&ctx);
        self.keys(&ctx);
        self.load_images(&ctx);
        self.apply_select();
        views::shell(ui, &t, self);
        if self.settings_open {
            views::settings::show(&ctx, &t, self);
        }
        self.bug.show(&ctx, &t);
        self.save_due(false);
        if !self.unsaved.is_empty() {
            ctx.request_repaint_after(SAVE_AFTER);
        }
        self.tick_sync(&ctx);
        self.poll_shared(&ctx);
        self.show_toast(&ctx, &t);
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
        let ctx = ui.ctx().clone();
        self.screenshot(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.close();
        self.save_due(true);
        if let Some(t) = self.connect.signing_out.take() {
            let _ = t.join();
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
}

/// The palette when the desktop names no known theme: Rosé Pine in dark mode, Dawn in light mode.
fn fallback(ctx: &egui::Context) -> Palette {
    match ctx.system_theme() {
        Some(egui::Theme::Light) => Palette::RosePineDawn,
        _ => Palette::RosePine,
    }
}

pub fn save_png(path: &Path, img: &ColorImage) -> Result<(), String> {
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
