//! The app's state and everything that changes it. The views only draw and report clicks.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions, ViewportCommand};

use crate::account::Account;
use crate::api::{Api, ApiError};
use crate::engine::{self, Engine, Field, PageInfo, Reply, Req, SaveJob};
use crate::files::{self, Picked, Purpose};
use crate::library::{self, Library};
use crate::plan::{FieldValue, History, HIGHLIGHTS, INKS, Kind, Markup, PageKey, Plan, Rgb};
use crate::settings::Settings;
use crate::signin;
use crate::sync::{self, Outcome, Snapshot};
use crate::text::{self, Ch};
use crate::theme::{self, Choice, Palette, Theme};
use crate::util::{pdf_name, split_name, stem};
use crate::views;

#[derive(Default)]
pub struct Options {
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    pub open: Option<PathBuf>,
    pub list: bool,
    pub settings: bool,
    pub library: Option<PathBuf>,
    pub page: Option<usize>,
    pub search: Option<String>,
    pub zoom: Option<f32>,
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
                "--library" => o.library = Some(PathBuf::from(value()?)),
                "--page" => o.page = Some(value()?.parse::<usize>().map_err(|_| "--page needs a number")?.max(1) - 1),
                "--search" => o.search = Some(value()?),
                "--zoom" => o.zoom = Some(value()?.trim_end_matches('%').parse::<f32>().map_err(|_| "--zoom needs a percent")? / 100.0),
                "--list" => o.list = true,
                "--settings" => o.settings = true,
                s if s.starts_with('-') => return Err(format!("unknown argument {a}")),
                _ => o.open = Some(PathBuf::from(a)),
            }
        }
        Ok(o)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Select,
    Highlight,
    Draw,
    Text,
    Note,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Origin {
    Library(String),
    File(PathBuf),
}

pub struct Source {
    pub key: u64,
    pub name: String,
    pub pages: Vec<PageInfo>,
    pub fields: Vec<Field>,
    pub chars: HashMap<u32, Vec<Ch>>,
    pub asked_text: HashSet<u32>,
}

/// Selected text: chars `from..to` of one page of the result.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextSel {
    pub page: usize,
    pub anchor: usize,
    pub from: usize,
    pub to: usize,
}

#[derive(Default)]
pub struct Search {
    pub open: bool,
    pub focus: bool,
    pub query: String,
    /// Result page, char range.
    pub hits: Vec<(usize, usize, usize)>,
    pub current: usize,
    /// The query and plan the hits are for.
    searched: Option<(String, usize)>,
}

pub enum Drag {
    Select(TextSel),
    Ink { page: usize, points: Vec<[f32; 2]> },
    Move { id: u64, last: [f32; 2], moved: bool },
    Box { page: usize, from: [f32; 2], to: [f32; 2] },
    Pages { from: usize },
}

pub struct Doc {
    pub origin: Origin,
    pub name: String,
    pub sources: Vec<Source>,
    pub ready: bool,
    pub error: Option<String>,
    pub locked: bool,
    pub history: History,
    pub zoom: f32,
    pub fit: bool,
    pub tool: Tool,
    pub highlight: Rgb,
    pub ink: Rgb,
    pub current: usize,
    pub selected: Vec<usize>,
    pub scroll_to: Option<usize>,
    pub page_input: String,
    pub sel: Option<TextSel>,
    pub drag: Option<Drag>,
    pub picked: Option<u64>,
    pub editing: Option<u64>,
    /// The editor of `editing` takes the keyboard on its next frame.
    pub focus_edit: bool,
    /// The edit of `editing` already has its undo step.
    edit_stepped: bool,
    pub search: Search,
    pub saving: bool,
}

impl Doc {
    pub fn plan(&self) -> &Plan {
        &self.history.plan
    }

    pub fn info(&self, key: PageKey) -> Option<&PageInfo> {
        self.sources.get(key.source as usize)?.pages.get(key.index as usize)
    }

    pub fn chars(&self, key: PageKey) -> Option<&Vec<Ch>> {
        self.sources.get(key.source as usize)?.chars.get(&key.index)
    }

    pub fn fields_on(&self, key: PageKey) -> impl Iterator<Item = &Field> {
        self.sources.get(key.source as usize).into_iter().flat_map(move |s| s.fields.iter().filter(move |f| f.page == key.index && key.source == 0))
    }

    /// The pages the page actions work on: the selected ones, else the current one.
    pub fn targets(&self) -> Vec<usize> {
        if self.selected.is_empty() { vec![self.current] } else { self.selected.clone() }
    }

    pub fn dirty(&self) -> bool {
        self.history.plan.has_changes()
    }

    pub fn field_value(&self, f: &Field) -> FieldValue {
        if let Some(v) = self.history.plan.fields.get(&f.name) {
            return v.clone();
        }
        match f.kind {
            engine::FieldKind::Check => FieldValue::Checked(f.checked),
            engine::FieldKind::Radio => {
                let on = self.sources[0].fields.iter().find(|o| o.name == f.name && o.checked);
                FieldValue::Choice(on.map(|o| o.export.clone()).unwrap_or_default())
            }
            _ => FieldValue::Text(f.value.clone()),
        }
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
    tx: Sender<Snapshot>,
    rx: Receiver<Outcome>,
    busy: bool,
    last: Option<Instant>,
}

/// What a save is for, so its bytes go to the right place.
enum Job {
    Save,
    SaveAsNew,
    SaveAsFile,
    Export,
    Extract(String),
    Print,
    Copy,
    Show,
}

/// A question that blocks the window until it is answered.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// Unsaved changes; then do `then`.
    Unsaved(Then),
    Delete(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Then {
    Close,
    Quit,
    Open(Origin),
}

struct Toast {
    ok: bool,
    text: String,
    at: Instant,
}

struct Shot {
    path: PathBuf,
    frames: u32,
    started: Instant,
    requested: bool,
    image: Arc<Mutex<Option<Arc<ColorImage>>>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct TexKey {
    pub key: u64,
    pub page: u32,
    pub rotate: i32,
}

pub struct App {
    pub settings: Settings,
    pub account: Option<Account>,
    pub connect: Connect,
    pub lib: Library,
    pub engine: Result<Engine, String>,
    pub doc: Option<Doc>,
    pub settings_open: bool,
    pub bug: soroi_desktop_report::BugDialog,
    pub sync_status: SyncStatus,
    pub ask: Option<Ask>,
    pub renaming: Option<(String, String)>,
    pub textures: HashMap<TexKey, (f32, TextureHandle)>,
    asked: HashSet<(TexKey, u32)>,
    link: Option<Link>,
    files_tx: Sender<Picked>,
    files_rx: Receiver<Picked>,
    jobs: HashMap<u64, Job>,
    next_key: u64,
    toast: Option<Toast>,
    applied: Option<Theme>,
    system_palette: Option<Palette>,
    shot: Option<Shot>,
    quitting: bool,
    after_save: Option<Then>,
    start_page: Option<usize>,
    start_search: Option<String>,
    start_zoom: Option<f32>,
}

fn fallback(ctx: &egui::Context) -> Palette {
    match ctx.system_theme() {
        Some(egui::Theme::Light) => Palette::RosePineDawn,
        _ => Palette::RosePine,
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        // Screenshots start from the defaults, so they never show this machine's saved choices.
        let mut settings = if opts.screenshot.is_some() { Settings::default() } else { Settings::load() };
        if let Some(t) = opts.theme {
            settings.theme = t;
        }
        let account = Account::load();
        let (tx, rx) = mpsc::channel();
        let (files_tx, files_rx) = mpsc::channel();
        let lib = Library::open(opts.library.clone().or_else(library::default_dir));
        let mut app = App {
            connect: Connect { server: settings.server.clone(), pending: None, tx, rx, signing_out: None, error: None },
            settings,
            account,
            lib,
            engine: engine::start(cc.egui_ctx.clone()),
            doc: None,
            settings_open: opts.settings,
            bug: Default::default(),
            sync_status: SyncStatus::Off,
            ask: None,
            renaming: None,
            textures: HashMap::new(),
            asked: HashSet::new(),
            link: None,
            files_tx,
            files_rx,
            jobs: HashMap::new(),
            next_key: 1,
            toast: None,
            applied: None,
            system_palette: theme::detect_system(),
            shot: opts.screenshot.map(|path| Shot { path, frames: 0, started: Instant::now(), requested: false, image: Arc::new(Mutex::new(None)) }),
            quitting: false,
            after_save: None,
            start_page: opts.page,
            start_search: opts.search,
            start_zoom: opts.zoom,
        };
        if app.account.is_some() {
            app.start_link(&cc.egui_ctx);
        }
        if let Some(p) = opts.open {
            app.open_file(&p);
        } else if !opts.list
            && let Some(id) = opts.library.as_ref().and(app.lib.entries.first()).map(|e| e.id.clone())
        {
            app.open_entry(&id);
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

    fn send(&self, req: Req) {
        if let Ok(e) = &self.engine {
            e.send(req);
        }
    }

    fn key(&mut self) -> u64 {
        self.next_key += 1;
        self.next_key
    }

    // ---- Opening and closing ----

    /// Runs `then` now, or asks first when the open PDF has unsaved changes.
    pub fn guard(&mut self, then: Then) {
        if self.doc.as_ref().is_some_and(Doc::dirty) {
            self.ask = Some(Ask::Unsaved(then));
        } else {
            self.run_then(then);
        }
    }

    pub fn run_then(&mut self, then: Then) {
        match then {
            Then::Close => self.close(),
            Then::Quit => {
                self.quitting = true;
                self.close();
            }
            Then::Open(Origin::Library(id)) => self.open_entry(&id),
            Then::Open(Origin::File(p)) => self.open_file(&p),
        }
    }

    pub fn close(&mut self) {
        if let Some(doc) = self.doc.take() {
            for s in &doc.sources {
                self.send(Req::Close { key: s.key });
            }
        }
        self.textures.clear();
        self.asked.clear();
    }

    pub fn open_entry(&mut self, id: &str) {
        let Some(e) = self.lib.get(id).cloned() else { return };
        match self.lib.read(id) {
            Ok(bytes) => self.open_bytes(Origin::Library(e.id), e.name, bytes),
            Err(err) => self.toast(false, err),
        }
    }

    pub fn open_file(&mut self, path: &std::path::Path) {
        match std::fs::read(path) {
            Ok(bytes) => {
                self.lib.remember(path);
                let name = path.file_name().map_or("Untitled.pdf".into(), |n| n.to_string_lossy().into_owned());
                let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
                self.open_bytes(Origin::File(path), name, bytes);
            }
            Err(e) => self.toast(false, format!("Cannot open {}: {e}", path.display())),
        }
    }

    fn open_bytes(&mut self, origin: Origin, name: String, bytes: Vec<u8>) {
        // Keeps the view when the same PDF comes back after a save.
        let keep = self.doc.as_ref().filter(|d| d.origin == origin).map(|d| (d.zoom, d.fit, d.current, d.tool, d.highlight, d.ink));
        self.close();
        let key = self.key();
        self.send(Req::Open { key, bytes: Arc::new(bytes) });
        let (zoom, fit, current, tool, highlight, ink) = keep.unwrap_or((1.0, true, 0, Tool::Select, HIGHLIGHTS[0], INKS[0]));
        self.doc = Some(Doc {
            origin,
            name: name.clone(),
            sources: vec![Source { key, name, pages: Vec::new(), fields: Vec::new(), chars: HashMap::new(), asked_text: HashSet::new() }],
            ready: false,
            error: None,
            locked: false,
            history: History::default(),
            zoom,
            fit,
            tool,
            highlight,
            ink,
            current,
            selected: Vec::new(),
            scroll_to: Some(current),
            page_input: String::new(),
            sel: None,
            drag: None,
            picked: None,
            editing: None,
            focus_edit: false,
            edit_stepped: false,
            search: Search::default(),
            saving: false,
        });
    }

    pub fn pick_file(&mut self, ctx: &egui::Context, purpose: Purpose) {
        files::open(purpose, self.files_tx.clone(), ctx.clone());
    }

    fn add_pages(&mut self, path: &std::path::Path) {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => return self.toast(false, format!("Cannot open {}: {e}", path.display())),
        };
        let key = self.key();
        let Some(doc) = &mut self.doc else { return };
        let name = path.file_name().map_or("PDF".into(), |n| n.to_string_lossy().into_owned());
        doc.sources.push(Source { key, name, pages: Vec::new(), fields: Vec::new(), chars: HashMap::new(), asked_text: HashSet::new() });
        self.send(Req::Open { key, bytes: Arc::new(bytes) });
    }

    // ---- Engine replies ----

    fn poll_engine(&mut self, ctx: &egui::Context) {
        let replies: Vec<Reply> = match &self.engine {
            Ok(e) => e.rx.try_iter().collect(),
            Err(_) => return,
        };
        for r in replies {
            match r {
                Reply::Opened { key, result } => self.opened(key, result),
                Reply::Rendered { key, page, scale, rotate, image } => {
                    let tk = TexKey { key, page, rotate };
                    // Mipmaps keep a sharp page readable when a thumbnail shows it small.
                    let tex = ctx.load_texture(format!("p{key}-{page}-{rotate}"), image, TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)));
                    self.textures.insert(tk, (scale, tex));
                    self.asked.remove(&(tk, scale.to_bits()));
                }
                Reply::Text { key, page, chars } => {
                    if let Some(s) = self.doc.as_mut().and_then(|d| d.sources.iter_mut().find(|s| s.key == key)) {
                        s.chars.insert(page, chars);
                    }
                }
                Reply::Saved { id, result } => self.saved(ctx, id, result),
            }
        }
    }

    fn opened(&mut self, key: u64, result: Result<engine::Opened, String>) {
        let Some(doc) = &mut self.doc else { return };
        let Some(at) = doc.sources.iter().position(|s| s.key == key) else { return };
        match result {
            Ok(o) => {
                let n = o.pages.len() as u32;
                doc.sources[at].pages = o.pages;
                doc.sources[at].fields = o.fields;
                if at == 0 {
                    doc.locked = o.locked;
                    doc.history = History::new(Plan::empty(n));
                    doc.ready = true;
                    doc.current = doc.current.min(n.saturating_sub(1) as usize);
                    if let Some(p) = self.start_page.take() {
                        doc.current = p.min(n.saturating_sub(1) as usize);
                        doc.scroll_to = Some(doc.current);
                    }
                    if let Some(z) = self.start_zoom.take() {
                        doc.zoom = z.clamp(0.25, 5.0);
                        doc.fit = false;
                    }
                    if let Some(q) = self.start_search.take() {
                        doc.search.open = true;
                        doc.search.query = q;
                    }
                } else {
                    let first = doc.plan().pages.len();
                    doc.history.change(|p| p.append_source(at as u32, n));
                    doc.scroll_to = Some(first);
                    let name = doc.sources[at].name.clone();
                    self.toast(true, format!("Added {n} pages from {name}."));
                }
            }
            Err(e) => {
                if at == 0 {
                    doc.error = Some(e);
                } else {
                    doc.sources[at].pages.clear();
                    self.toast(false, e);
                }
            }
        }
    }

    // ---- Rendering ----

    /// The texture for a page and whether a sharper one is on its way. Asks the engine when needed.
    /// A thumbnail takes any texture that is sharp enough, so it never fights the page view over one.
    pub fn texture(&mut self, key: u64, page: u32, rotate: i32, scale: f32, thumb: bool) -> Option<TextureHandle> {
        let tk = TexKey { key, page, rotate };
        let have = self.textures.get(&tk).map(|(s, t)| (*s, t.clone()));
        let want = (scale * 4.0).ceil() / 4.0;
        let sharp_enough = have.as_ref().is_some_and(|(s, _)| *s >= want * 0.95 && (thumb || *s <= want * 1.6));
        if !sharp_enough && self.asked.insert((tk, want.to_bits())) {
            self.send(Req::Render { key, page, scale: want.clamp(0.1, 6.0), rotate });
        }
        have.map(|(_, t)| t)
    }

    /// Asks for a page's text once, for search, selection and highlights.
    pub fn want_text(&mut self, key: PageKey) {
        let Some(doc) = &mut self.doc else { return };
        let Some(s) = doc.sources.get_mut(key.source as usize) else { return };
        if s.asked_text.insert(key.index) {
            let k = s.key;
            self.send(Req::Text { key: k, page: key.index });
        }
    }

    /// Drops textures of pages far from view, so long PDFs do not fill the GPU.
    pub fn trim_textures(&mut self, keep: &HashSet<TexKey>) {
        if self.textures.len() > 40 {
            self.textures.retain(|k, _| keep.contains(k));
        }
    }

    // ---- Edits ----

    pub fn edit(&mut self, f: impl FnOnce(&mut Plan)) {
        if let Some(d) = &mut self.doc
            && !d.locked
        {
            d.history.change(f);
        }
    }

    pub fn undo(&mut self) {
        if let Some(d) = &mut self.doc {
            d.history.undo();
            d.picked = None;
            d.editing = None;
        }
    }

    pub fn redo(&mut self) {
        if let Some(d) = &mut self.doc {
            d.history.redo();
        }
    }

    pub fn rotate(&mut self, by: i32) {
        let Some(t) = self.doc.as_ref().map(Doc::targets) else { return };
        self.edit(|p| p.rotate(&t, by));
    }

    pub fn delete_pages(&mut self) {
        let Some(d) = &self.doc else { return };
        let t = d.targets();
        if t.len() >= d.plan().pages.len() {
            return self.toast(false, "A PDF needs at least one page.");
        }
        let n = t.len();
        self.edit(|p| p.delete(&t));
        if let Some(d) = &mut self.doc {
            d.selected.clear();
            d.current = d.current.min(d.plan().pages.len().saturating_sub(1));
        }
        self.toast(true, if n == 1 { "Deleted 1 page. Undo brings it back.".into() } else { format!("Deleted {n} pages. Undo brings them back.") });
    }

    pub fn move_pages(&mut self, pages: Vec<usize>, to: usize) {
        let Some(d) = &mut self.doc else { return };
        if d.locked {
            return;
        }
        let mut moved = Vec::new();
        d.history.change(|p| moved = p.move_pages(&pages, to));
        if let Some(&first) = moved.first() {
            d.current = first;
            d.selected = if moved.len() > 1 { moved } else { Vec::new() };
        }
    }

    pub fn add_markup(&mut self, page: PageKey, kind: Kind) -> u64 {
        let Some(d) = &mut self.doc else { return 0 };
        let id = d.plan().next_id();
        d.history.change(|p| p.markups.push(Markup { id, page, kind }));
        id
    }

    pub fn delete_markup(&mut self, id: u64) {
        self.edit(|p| p.markups.retain(|m| m.id != id));
        if let Some(d) = &mut self.doc {
            d.picked = None;
            d.editing = None;
        }
    }

    /// Starts typing into a text or note. A new one already has its undo step.
    pub fn start_editing(&mut self, id: u64, new: bool) {
        self.finish_editing();
        if let Some(d) = &mut self.doc {
            d.editing = Some(id);
            d.picked = Some(id);
            d.focus_edit = true;
            d.edit_stepped = new;
        }
    }

    pub fn set_markup_text(&mut self, id: u64, value: String) {
        let Some(d) = &mut self.doc else { return };
        let f = |p: &mut Plan| {
            if let Some(m) = p.markups.iter_mut().find(|m| m.id == id)
                && let Kind::Text { text, .. } | Kind::Note { text, .. } = &mut m.kind
            {
                *text = value;
            }
        };
        if d.edit_stepped {
            d.history.amend(f);
        } else {
            d.history.change(f);
            d.edit_stepped = true;
        }
    }

    /// Moves a markup while it is dragged. The first move of a drag is the undo step.
    pub fn shift_markup(&mut self, id: u64, by: [f32; 2], first: bool) {
        let Some(d) = &mut self.doc else { return };
        let f = |p: &mut Plan| {
            if let Some(m) = p.markups.iter_mut().find(|m| m.id == id) {
                m.kind.shift(by);
            }
        };
        if first { d.history.change(f) } else { d.history.amend(f) }
    }

    /// Ends editing a text or note: an empty one goes away.
    pub fn finish_editing(&mut self) {
        let Some(d) = &mut self.doc else { return };
        let Some(id) = d.editing.take() else { return };
        let empty = d.plan().markup(id).is_some_and(|m| match &m.kind {
            Kind::Text { text, .. } | Kind::Note { text, .. } => text.trim().is_empty(),
            _ => false,
        });
        if empty {
            d.history.amend(|p| p.markups.retain(|m| m.id != id));
        }
    }

    pub fn set_field(&mut self, name: &str, value: FieldValue) {
        let Some(d) = &mut self.doc else { return };
        if d.locked {
            return;
        }
        // The first change of a field is an undo step; typing more into it is not.
        if d.plan().fields.contains_key(name) && matches!(value, FieldValue::Text(_)) {
            d.history.amend(|p| {
                p.fields.insert(name.to_string(), value);
            });
        } else {
            d.history.change(|p| {
                p.fields.insert(name.to_string(), value);
            });
        }
    }

    pub fn copy_selection(&mut self, ctx: &egui::Context) {
        let Some(d) = &self.doc else { return };
        let Some(sel) = d.sel else { return };
        let Some(pref) = d.plan().pages.get(sel.page) else { return };
        let Some(chars) = d.chars(pref.key) else { return };
        let s = text::text_of(chars, sel.from, sel.to);
        if !s.is_empty() {
            ctx.copy_text(s);
            self.toast(true, "Copied the text.");
        }
    }

    // ---- Search ----

    pub fn run_search(&mut self) {
        let Some(d) = &mut self.doc else { return };
        let q = d.search.query.trim().to_string();
        let marker = (q.clone(), d.plan().pages.len());
        let missing: Vec<PageKey> = d.plan().pages.iter().map(|p| p.key).filter(|k| d.chars(*k).is_none()).collect();
        if d.search.searched.as_ref() == Some(&marker) && missing.is_empty() {
            return;
        }
        if !q.is_empty() {
            for k in missing {
                self.want_text(k);
            }
        }
        let Some(d) = &mut self.doc else { return };
        let mut hits = Vec::new();
        if !q.is_empty() {
            for (i, p) in d.plan().pages.iter().enumerate() {
                if let Some(chars) = d.chars(p.key) {
                    hits.extend(text::find(chars, &q).into_iter().map(|(a, b)| (i, a, b)));
                }
            }
        }
        let changed = d.search.hits != hits;
        d.search.hits = hits;
        if d.search.searched.as_ref().map(|s| &s.0) != Some(&q) {
            d.search.current = 0;
            if let Some(&(page, ..)) = d.search.hits.first() {
                d.scroll_to = Some(page);
            }
        } else if changed {
            d.search.current = d.search.current.min(d.search.hits.len().saturating_sub(1));
        }
        d.search.searched = Some(marker);
    }

    pub fn search_step(&mut self, by: isize) {
        let Some(d) = &mut self.doc else { return };
        let n = d.search.hits.len();
        if n == 0 {
            return;
        }
        d.search.current = (d.search.current as isize + by).rem_euclid(n as isize) as usize;
        d.scroll_to = Some(d.search.hits[d.search.current].0);
    }

    // ---- Saving ----

    fn start_save(&mut self, job: Job, plan: Plan) {
        let Some(d) = &mut self.doc else { return };
        if !d.ready || d.saving {
            return;
        }
        d.saving = true;
        let sources = d.sources.iter().map(|s| s.key).collect();
        self.next_key += 1;
        let id = self.next_key;
        self.jobs.insert(id, job);
        self.send(Req::Save(Box::new(SaveJob { id, sources, plan })));
    }

    pub fn save(&mut self) {
        let Some(d) = &self.doc else { return };
        if !d.dirty() {
            return;
        }
        if d.locked {
            return self.toast(false, "This PDF is protected. PDF shows it but cannot change it.");
        }
        self.finish_editing();
        let Some(plan) = self.doc.as_ref().map(|d| d.plan().clone()) else { return };
        self.start_save(Job::Save, plan);
    }

    /// Saves over the PDF, then runs `then`.
    pub fn save_then(&mut self, then: Then) {
        if !self.doc.as_ref().is_some_and(Doc::dirty) {
            return self.run_then(then);
        }
        self.after_save = Some(then);
        self.save();
        if !self.doc.as_ref().is_some_and(|d| d.saving) {
            self.after_save = None;
        }
    }

    /// Drops the unsaved changes, before the PDF closes.
    pub fn forget_changes(&mut self) {
        if let Some(d) = &mut self.doc {
            d.history = History::new(Plan::empty(0));
        }
    }

    pub fn save_as_new(&mut self) {
        self.finish_editing();
        let Some(d) = &self.doc else { return };
        let plan = d.plan().clone();
        let job = if matches!(d.origin, Origin::File(_)) { Job::SaveAsFile } else { Job::SaveAsNew };
        self.start_save(job, plan);
    }

    pub fn export(&mut self) {
        let Some(d) = &self.doc else { return };
        let plan = d.plan().clone();
        self.start_save(Job::Export, plan);
    }

    /// Copies the open PDF as a file, with the changes that are not saved yet.
    pub fn copy_file(&mut self) {
        let Some(d) = &self.doc else { return };
        if d.dirty() {
            let plan = d.plan().clone();
            return self.start_save(Job::Copy, plan);
        }
        match d.origin.clone() {
            Origin::Library(id) => self.copy_entry(&id),
            Origin::File(path) => {
                let name = d.name.clone();
                self.copied(&name, soroi_desktop_files::copy(&path));
            }
        }
    }

    /// Shows the open file in the file manager. A PDF from the list has no named file of its own,
    /// so it goes to Downloads first.
    pub fn show_file(&mut self) {
        let Some(d) = &self.doc else { return };
        match d.origin.clone() {
            Origin::File(path) => {
                if let Err(e) = soroi_desktop_files::reveal(&path) {
                    self.toast(false, e);
                }
            }
            Origin::Library(_) if d.dirty() => {
                let plan = d.plan().clone();
                self.start_save(Job::Show, plan);
            }
            Origin::Library(id) => self.show_entry(&id),
        }
    }

    pub fn copy_entry(&mut self, id: &str) {
        let Some(name) = self.lib.get(id).map(|e| e.name.clone()) else { return };
        let result = self.lib.read(id).and_then(|b| soroi_desktop_files::copy_bytes("soroi-pdf", &name, &b));
        self.copied(&name, result);
    }

    pub fn show_entry(&mut self, id: &str) {
        let Some(name) = self.lib.get(id).map(|e| e.name.clone()) else { return };
        match self.lib.read(id) {
            Ok(b) => self.show_in_downloads(&name, &b),
            Err(e) => self.toast(false, e),
        }
    }

    fn copied(&mut self, name: &str, result: Result<(), String>) {
        match result {
            Ok(()) => self.toast(true, format!("Copied {name}. Paste it in a folder, mail or chat.")),
            Err(e) => self.toast(false, e),
        }
    }

    fn show_in_downloads(&mut self, name: &str, bytes: &[u8]) {
        match soroi_desktop_files::save_in(&soroi_desktop_files::downloads(), name, bytes).and_then(|p| soroi_desktop_files::reveal(&p).map(|()| p)) {
            Ok(p) => self.toast(true, format!("Saved {}.", p.display())),
            Err(e) => self.toast(false, e),
        }
    }

    pub fn print(&mut self) {
        let Some(d) = &self.doc else { return };
        let plan = d.plan().clone();
        self.start_save(Job::Print, plan);
    }

    /// Writes the target pages, with their markups and form values, into a new PDF in the library.
    pub fn extract(&mut self) {
        let Some(d) = &self.doc else { return };
        let t = d.targets();
        let mut plan = d.plan().clone();
        plan.pages = t.iter().filter_map(|&i| plan.pages.get(i).copied()).collect();
        let name = split_name(&d.name, &t);
        self.start_save(Job::Extract(name), plan);
    }

    fn saved(&mut self, ctx: &egui::Context, id: u64, result: Result<Vec<u8>, String>) {
        let Some(job) = self.jobs.remove(&id) else { return };
        let Some(d) = &mut self.doc else { return };
        d.saving = false;
        let bytes = match result {
            Ok(b) => b,
            Err(e) => {
                self.after_save = None;
                return self.toast(false, e);
            }
        };
        let pages = match &job {
            Job::Extract(_) => 0,
            _ => d.plan().pages.len() as u32,
        };
        let (origin, name) = (d.origin.clone(), d.name.clone());
        match job {
            Job::Save => {
                let r = match &origin {
                    Origin::Library(id) => self.lib.replace(id, &bytes, pages, None),
                    Origin::File(p) => std::fs::write(p, &bytes).map_err(|e| format!("Cannot save {}: {e}", p.display())),
                };
                match r {
                    Ok(()) => {
                        self.open_bytes(origin, name.clone(), bytes);
                        self.toast(true, format!("Saved {name}."));
                        self.sync_soon();
                        if let Some(then) = self.after_save.take() {
                            self.run_then(then);
                        }
                    }
                    Err(e) => {
                        self.after_save = None;
                        self.toast(false, e);
                    }
                }
            }
            Job::SaveAsNew => {
                let new = pdf_name(&format!("{} (edited)", stem(&name)));
                match self.lib.add(None, &new, &bytes, pages, None) {
                    Ok(id) => {
                        // The old PDF stays as it was; the new one opens.
                        if let Some(d) = &mut self.doc {
                            d.history = History::new(Plan::empty(0));
                        }
                        self.open_bytes(Origin::Library(id), new.clone(), bytes);
                        self.toast(true, format!("Saved as {new}."));
                        self.sync_soon();
                    }
                    Err(e) => self.toast(false, e),
                }
            }
            Job::SaveAsFile => files::save(Purpose::SaveAs, pdf_name(&format!("{} (edited)", stem(&name))), bytes, self.files_tx.clone(), ctx.clone()),
            Job::Export => files::save(Purpose::Export, name, bytes, self.files_tx.clone(), ctx.clone()),
            Job::Extract(new) => {
                let n = self.doc.as_ref().map_or(0, |d| d.targets().len()) as u32;
                match self.lib.add(None, &new, &bytes, n, None) {
                    Ok(_) => {
                        self.toast(true, format!("Saved {new} in your PDFs."));
                        self.sync_soon();
                    }
                    Err(e) => self.toast(false, e),
                }
            }
            Job::Copy => self.copied(&name, soroi_desktop_files::copy_bytes("soroi-pdf", &name, &bytes)),
            Job::Show => self.show_in_downloads(&name, &bytes),
            Job::Print => match files::print(&bytes, &name) {
                Ok(()) => self.toast(true, "Sent to the printer."),
                Err(e) => self.toast(false, format!("Cannot print: {e}")),
            },
        }
    }

    fn poll_files(&mut self) {
        while let Ok(p) = self.files_rx.try_recv() {
            match p {
                Picked::Open(Purpose::AddPages, path) => self.add_pages(&path),
                Picked::Open(_, path) => self.guard(Then::Open(Origin::File(path))),
                Picked::Saved(Purpose::SaveAs, path) => {
                    if let Some(d) = &mut self.doc {
                        d.history = History::new(Plan::empty(0));
                    }
                    self.open_file(&path);
                    self.toast(true, format!("Saved {}.", path.display()));
                }
                Picked::Saved(_, path) => self.toast(true, format!("Saved {}.", path.display())),
                Picked::Failed(e) => self.toast(false, e),
            }
        }
    }

    /// Copies the open file into the library, where it syncs.
    pub fn keep_in_library(&mut self) {
        let Some(d) = &self.doc else { return };
        let Origin::File(path) = &d.origin else { return };
        let (path, name, pages) = (path.clone(), d.name.clone(), d.sources[0].pages.len() as u32);
        match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|b| self.lib.add(None, &name, &b, pages, None)) {
            Ok(id) => {
                self.toast(true, format!("{name} is in your PDFs now."));
                if self.doc.as_ref().is_some_and(|d| !d.dirty()) {
                    self.open_entry(&id);
                }
                self.sync_soon();
            }
            Err(e) => self.toast(false, e),
        }
    }

    pub fn rename_entry(&mut self, id: &str, name: &str) {
        if name.trim().is_empty() {
            return;
        }
        if let Err(e) = self.lib.rename(id, name) {
            self.toast(false, e);
        }
        if let Some(d) = &mut self.doc
            && d.origin == Origin::Library(id.to_string())
            && let Some(e) = self.lib.get(id)
        {
            d.name = e.name.clone();
        }
        self.sync_soon();
    }

    pub fn delete_entry(&mut self, id: &str) {
        if self.doc.as_ref().is_some_and(|d| d.origin == Origin::Library(id.to_string())) {
            self.close();
        }
        match self.lib.delete(id) {
            Ok(()) => self.toast(true, "Deleted the PDF."),
            Err(e) => self.toast(false, e),
        }
        self.sync_soon();
    }

    // ---- Sync ----

    pub fn start_connect(&mut self, ctx: &egui::Context) {
        let server = self.connect.server.trim().trim_end_matches('/').to_string();
        if !server.starts_with("http") {
            self.connect.error = Some("The server address starts with https://".into());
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
        while let Ok(ev) = self.connect.rx.try_recv() {
            self.connect.pending = None;
            match ev {
                signin::Event::Done(a) => {
                    if let Err(e) = a.save() {
                        self.connect.error = Some(format!("Cannot save the account: {e}"));
                        continue;
                    }
                    self.forget_other_server(&a);
                    self.toast(true, format!("Connected to {}.", if a.workspace.is_empty() { "Soroi" } else { &a.workspace }));
                    self.account = Some(a);
                    self.start_link(ctx);
                }
                signin::Event::Failed(e) => self.connect.error = Some(e),
            }
        }
    }

    /// Sync bases belong to one server and workspace. Another one gets every PDF as new.
    fn forget_other_server(&mut self, a: &Account) {
        let who = format!("{}\n{}\n{}", a.server, a.workspace, a.email);
        let Some(dir) = self.lib.dir.clone() else { return };
        let file = dir.join("synced-with");
        if std::fs::read_to_string(&file).unwrap_or_default() == who {
            return;
        }
        for e in &mut self.lib.entries {
            e.base = None;
            e.dirty = true;
        }
        self.lib.deleted.clear();
        if let Err(e) = self.lib.save_index() {
            self.toast(false, e);
        }
        let _ = std::fs::write(file, who);
    }

    /// Ends the sign-in here and on the server.
    pub fn disconnect(&mut self, ctx: &egui::Context) {
        Account::forget();
        self.connect.signing_out = self.account.take().map(|a| signin::sign_out(a, ctx.clone()));
        self.link = None;
        self.sync_status = SyncStatus::Off;
        self.toast(true, "Disconnected. Your PDFs stay on this computer.");
    }

    fn start_link(&mut self, ctx: &egui::Context) {
        let Some(a) = &self.account else { return };
        let api = Api::new(&a.server, &a.token);
        let (tx, rx_snap) = mpsc::channel::<Snapshot>();
        let (out_tx, rx) = mpsc::channel::<Outcome>();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            while let Ok(snap) = rx_snap.recv() {
                let out = sync::plan(&snap, &api);
                if out_tx.send(out).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        self.link = Some(Link { tx, rx, busy: false, last: None });
    }

    pub fn sync_now(&mut self) {
        let Some(l) = &mut self.link else { return };
        if l.busy {
            return;
        }
        l.busy = true;
        l.last = Some(Instant::now());
        let _ = l.tx.send(Snapshot::of(&self.lib));
        self.sync_status = SyncStatus::Syncing;
    }

    /// Syncs a few seconds from now, after a save.
    fn sync_soon(&mut self) {
        if let Some(l) = &mut self.link
            && !l.busy
        {
            l.last = Instant::now().checked_sub(sync::EVERY - Duration::from_secs(3));
        }
    }

    fn tick_sync(&mut self, ctx: &egui::Context) {
        let Some(l) = &mut self.link else { return };
        if let Ok(out) = l.rx.try_recv() {
            l.busy = false;
            let busy = self.doc.as_ref().filter(|d| d.dirty()).and_then(|d| match &d.origin {
                Origin::Library(id) => Some(id.clone()),
                Origin::File(_) => None,
            });
            match sync::apply(&mut self.lib, out.updates, busy.as_deref()) {
                Ok(done) => {
                    // The open PDF changed on the server: show the new copy.
                    let open = self.doc.as_ref().and_then(|d| match &d.origin {
                        Origin::Library(id) if !d.dirty() => Some(id.clone()),
                        _ => None,
                    });
                    if let Some(id) = open {
                        if done.changed.contains(&id) {
                            self.open_entry(&id);
                        } else if done.removed.contains(&id) {
                            self.close();
                            self.toast(false, "This PDF was deleted on another computer.");
                        }
                    }
                    if done.conflicts > 0 {
                        self.toast(false, "A PDF changed here and on the web. Both copies are kept.");
                    }
                }
                Err(e) => self.toast(false, e),
            }
            self.sync_status = match out.error {
                None => SyncStatus::Done(Instant::now()),
                Some(ApiError::Unauthorized) => SyncStatus::Failed("Sign in again in Settings.".into()),
                Some(e) => SyncStatus::Failed(e.to_string()),
            };
        }
        let Some(l) = &self.link else { return };
        if !l.busy && l.last.is_none_or(|t| t.elapsed() >= sync::EVERY) {
            self.sync_now();
        }
        ctx.request_repaint_after(Duration::from_secs(5));
    }

    pub fn viewer_url(&self) -> Option<String> {
        let a = self.account.as_ref()?;
        let d = self.doc.as_ref()?;
        let Origin::Library(id) = &d.origin else { return None };
        self.lib.get(id)?.base.as_ref()?;
        Some(crate::api::viewer_url(&a.server, id))
    }

    // ---- Frame ----

    fn drops(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if let Some(p) = dropped.into_iter().find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"))) {
            self.guard(Then::Open(Origin::File(p)));
        }
    }

    fn close_request(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.quitting && self.doc.as_ref().is_some_and(Doc::dirty) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.ask = Some(Ask::Unsaved(Then::Quit));
        }
        if self.quitting && self.doc.is_none() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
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
        if !shot.requested && shot.frames >= 30 && shot.started.elapsed() > Duration::from_millis(2500) {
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
            self.quitting = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        } else if shot.started.elapsed() > Duration::from_secs(60) {
            eprintln!("screenshot timed out");
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

fn save_png(path: &std::path::Path, img: &ColorImage) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), img.size[0] as u32, img.size[1] as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().map_err(|e| e.to_string())?;
    let bytes: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    w.write_image_data(&bytes).map_err(|e| e.to_string())
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let t = self.palette(&ctx).theme();
        if self.applied != Some(t) {
            let v = t.visuals();
            ctx.set_visuals_of(egui::Theme::Dark, v.clone());
            ctx.set_visuals_of(egui::Theme::Light, v);
            self.applied = Some(t);
        }
        crate::theme::window::title_bar(ui, &t, "PDF");
        self.poll_engine(&ctx);
        self.poll_files();
        self.poll_connect(&ctx);
        self.drops(&ctx);
        self.close_request(&ctx);
        views::keys(&ctx, self);
        views::shell(ui, &t, self);
        if self.settings_open {
            views::settings::show(&ctx, &t, self);
        }
        self.bug.show(&ctx, &t);
        views::ask(&ctx, &t, self);
        self.tick_sync(&ctx);
        self.show_toast(&ctx, &t);
        self.screenshot(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(t) = self.connect.signing_out.take() {
            let _ = t.join();
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
}
