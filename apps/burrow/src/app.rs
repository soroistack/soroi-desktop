use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, ColorImage, CornerRadius, CursorIcon, Event, Frame, Id, Key, Margin, Modifiers, Order,
    PointerButton, Rect, Sense, Stroke, StrokeKind, Ui, ViewportCommand, pos2, vec2,
};

use crate::fs::archive;
use crate::fs::ops::{self, JobKind, JobMsg};
use crate::fs::trash::{self, Trash, Trashed};
use crate::fs::{self, Entry, SortKey, Tab};
use crate::clipboard;
use crate::date;
use crate::format;
use crate::net::{self, Net};
use crate::remote;
use crate::pick::{self, Pick, request::Request};
use crate::places::{self, Places};
use crate::search::text::Line;
use crate::search::{Ask, Engine, Place, Reading, Scope, Status};
use crate::preview::Previewer;
use crate::thumbs::Thumbs;
use crate::settings::Settings;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{self, Choice, Palette, Theme, W};
use crate::views;

pub const SEARCH_ID: &str = "burrow-search";
pub const FIND_ID: &str = "burrow-find";
pub const PATH_ID: &str = "burrow-path";
pub const RENAME_ID: &str = "burrow-rename";

const MENU_W: f32 = 356.0;

#[derive(Default)]
pub struct Options {
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    pub path: Option<PathBuf>,
    pub select: Option<String>,
    pub filter: Option<String>,
    pub tab: Option<Tab>,
    pub hidden: bool,
    pub theme_menu: bool,
    /// Opens the "Connect to server" dialog at start, for screenshots.
    pub connect: bool,
    pub demo: bool,
    pub search: Option<String>,
    pub scope: Option<Scope>,
    pub inside: bool,
    pub pick: Option<Request>,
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
                "--select" => o.select = Some(value()?),
                "--filter" => o.filter = Some(value()?),
                "--tab" => o.tab = Some(Tab::from_key(&value()?).ok_or("unknown tab")?),
                "--search" => o.search = Some(value()?),
                "--scope" => o.scope = Some(Scope::from_key(&value()?).ok_or("unknown scope")?),
                "--inside" => o.inside = true,
                crate::portal::PICK => o.pick = Some(pick::read_request(&value()?)?),
                "--hidden" => o.hidden = true,
                "--theme-menu" => o.theme_menu = true,
                "--connect" => o.connect = true,
                "--demo" => o.demo = true,
                s if s.starts_with("--") => return Err(format!("unknown argument {a}")),
                s => o.path = Some(PathBuf::from(s)),
            }
        }
        Ok(o)
    }
}

struct Toast {
    ok: bool,
    title: String,
    detail: String,
    at: Instant,
}

struct Shot {
    path: PathBuf,
    frames: usize,
    requested: bool,
    image: Arc<Mutex<Option<Arc<ColorImage>>>>,
    started: Instant,
}

/// The open folder and its entries.
pub struct Listing {
    pub entries: Vec<Entry>,
    pub error: Option<String>,
    pub loading: bool,
    seq: u64,
    rx: Option<Receiver<fs::Msg>>,
    stamp: Option<(i64, i64)>,
    checked: Instant,
}

/// Selected names in the open folder. The cursor is the row the arrow keys move. The anchor starts Shift ranges.
#[derive(Default)]
pub struct Sel {
    pub names: BTreeSet<String>,
    pub cursor: Option<String>,
    pub anchor: Option<String>,
}

impl Sel {
    pub fn only(&mut self, name: &str) {
        self.names.clear();
        self.names.insert(name.to_string());
        self.cursor = Some(name.to_string());
        self.anchor = Some(name.to_string());
    }

    pub fn clear(&mut self) {
        self.names.clear();
        self.cursor = None;
        self.anchor = None;
    }
}

pub struct Table {
    pub rows: Vec<usize>,
    pub dirty: bool,
    pub scroll_to_cursor: bool,
    pub offset: f32,
    pub view_h: f32,
    pub focus_search: bool,
    /// Items per row: 1 in the list, more in the grid. Arrow keys step by it.
    pub cols: usize,
    /// Height of one list row or one grid row.
    pub line_h: f32,
}

#[derive(Clone, Copy)]
pub struct Counted {
    /// By name.
    pub shown: usize,
    pub total: usize,
    /// Files with the text in them.
    pub texts: usize,
    pub reading: Option<Reading>,
    pub took: Duration,
}

/// The open search. Its results take the place of the folder's entries.
pub struct Search {
    pub text: String,
    pub scope: Scope,
    /// Searches the text in the files too. Off for each new search, because it reads the disk.
    pub inside: bool,
    /// The matching line by `Entry::name`.
    pub lines: HashMap<String, Line>,
    /// Puts the keyboard focus in the field on the next frame.
    pub focus: bool,
    pub answer: Option<Counted>,
    seq: u64,
    /// The text that the shown results are for.
    shown_for: u64,
}

pub struct Rename {
    pub old: String,
    pub text: String,
    /// True on the first frame, to focus the field and select the name without its extension.
    pub fresh: bool,
}

pub struct Clip {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
    text: String,
}

pub struct Job {
    pub kind: JobKind,
    pub count: usize,
    rx: Receiver<JobMsg>,
    pub done: u64,
    pub total: u64,
    pub name: String,
    clears_clip: bool,
    /// The archive name, or how many, for the toast when an archive job ends.
    pub what: String,
    /// Set by the Stop button. Only archive jobs look at it.
    stop: Arc<AtomicBool>,
    /// Where an extract job puts the files and whether in a new folder, to start again after a password.
    extract: Option<(PathBuf, bool)>,
}

impl Job {
    pub fn stoppable(&self) -> bool {
        matches!(self.kind, JobKind::Extract | JobKind::Compress)
    }
}

/// A locked archive waits for its password. `wrong` says the last one did not fit.
pub struct PasswordAsk {
    pub archives: Vec<PathBuf>,
    pub dest: PathBuf,
    pub own_folder: bool,
    pub wrong: bool,
    pub text: String,
}

pub enum Confirm {
    DeleteForever(Vec<PathBuf>),
    EmptyTrash,
    /// Save over this file.
    Replace(PathBuf),
}

pub struct App {
    pub dir: PathBuf,
    pub home: PathBuf,
    pub trash: Trash,
    pub listing: Listing,
    pub sel: Sel,
    pub table: Table,
    pub filter: String,
    pub tab: Tab,
    pub settings: Settings,
    pub places: Places,
    places_at: Instant,
    /// Phones and network shares.
    pub net: Net,
    pub back: Vec<PathBuf>,
    pub fwd: Vec<PathBuf>,
    pub path_edit: Option<String>,
    pub rename: Option<Rename>,
    pub clip: Option<Clip>,
    pub job: Option<Job>,
    pub confirm: Option<Confirm>,
    /// Archives that wait for the user to open the folder to extract them into.
    pub extract_to: Option<Vec<PathBuf>>,
    pub password: Option<PasswordAsk>,
    last_trash: Vec<Trashed>,
    /// What the cleanup of Downloads moved, and its first error.
    cleaning: Option<Receiver<(Vec<Trashed>, Option<String>)>>,
    select_after: Vec<String>,
    rename_after: Option<String>,
    typeahead: (String, Instant),
    pub preview: Previewer,
    /// Made when the grid shows first.
    pub thumbs: Option<Thumbs>,
    pub search: Option<Search>,
    /// Keeps the index while Burrow runs. It starts with the first search.
    engine: Option<Engine>,
    last_scope: Scope,
    pub demo: bool,
    /// Set while this window picks files for another app.
    pub pick: Option<Pick>,
    /// The answer of the clipboard helper.
    clip_rx: Option<Receiver<Result<(), String>>>,
    paste_key: PasteKey,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub theme_menu: bool,
    /// The folder where the person opened the folded sidebar of a narrow window. Another folder closes it.
    pub side_open: Option<PathBuf>,
    pub bug: soroi_desktop_report::BugDialog,
    pub theme_button: Rect,
    /// Tab arrives through `raw_input_hook`, before egui can use it to move the keyboard focus.
    tab_pressed: bool,
    /// Tab while the path field has focus completes the path instead.
    pub path_tab: bool,
    toast: Option<Toast>,
    shot: Option<Shot>,
    title: String,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        // Screenshots start from the defaults, so they never show this machine's saved choices.
        let mut settings = if opts.screenshot.is_some() { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        if opts.hidden {
            settings.hidden = true;
        }
        let (home, trash, places) = if opts.demo {
            match crate::demo::build() {
                Ok((home, trash_root)) => {
                    let trash = Trash { root: trash_root, finder: false };
                    let places = places::demo(&home, &trash.files());
                    (home, trash, places)
                }
                Err(e) => {
                    eprintln!("burrow: cannot build the demo folder: {e}");
                    std::process::exit(1);
                }
            }
        } else {
            let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
            let trash = Trash::home().unwrap_or(Trash { root: home.join(".local/share/Trash"), finder: false });
            let places = places::load(&home, &trash.files(), settings.places.as_deref());
            (home, trash, places)
        };
        let cwd = std::env::current_dir().unwrap_or_else(|_| home.clone());
        let mut places = places;
        if opts.pick.is_some() {
            places.places.retain(|p| p.icon != Icon::Trash);
        }
        let pick = opts.pick.map(|r| {
            let parent = pick::parent::attach(cc, &r.parent);
            Pick::new(r, parent)
        });
        let picked_dir = pick.as_ref().and_then(|p| pick::start_dir(&p.req));
        let start = match opts.path.as_ref().or(picked_dir.as_ref()) {
            Some(p) => fs::expand(&p.to_string_lossy(), &home, if opts.demo { &home } else { &cwd }),
            None => home.clone(),
        };
        // A file argument opens its folder with the file selected.
        let (dir, select) = if start.is_file() {
            (start.parent().map_or(home.clone(), Path::to_path_buf), start.file_name().map(|n| n.to_string_lossy().into_owned()))
        } else {
            (start, None)
        };
        let shot = opts.screenshot.map(|path| Shot { path, frames: 0, requested: false, image: Arc::new(Mutex::new(None)), started: Instant::now() });
        let mut app = App {
            dir: dir.clone(),
            home,
            trash,
            listing: Listing { entries: Vec::new(), error: None, loading: false, seq: 0, rx: None, stamp: None, checked: Instant::now() },
            sel: Sel::default(),
            table: Table { rows: Vec::new(), dirty: true, scroll_to_cursor: false, offset: 0.0, view_h: 0.0, focus_search: false, cols: 1, line_h: views::files::ROW_H },
            filter: opts.filter.unwrap_or_default(),
            tab: opts.tab.unwrap_or(Tab::All),
            settings,
            places,
            places_at: Instant::now(),
            net: Net::new(opts.demo, opts.connect),
            back: Vec::new(),
            fwd: Vec::new(),
            path_edit: None,
            rename: None,
            clip: None,
            job: None,
            confirm: None,
            extract_to: None,
            password: None,
            last_trash: Vec::new(),
            cleaning: None,
            select_after: opts.select.or(select).into_iter().collect(),
            rename_after: None,
            typeahead: (String::new(), Instant::now()),
            preview: Previewer::default(),
            thumbs: None,
            search: None,
            engine: None,
            last_scope: opts.scope.unwrap_or(Scope::Everywhere),
            demo: opts.demo,
            pick,
            clip_rx: None,
            paste_key: PasteKey::default(),
            system_palette: theme::detect_system(),
            applied: None,
            theme_menu: opts.theme_menu,
            side_open: None,
            bug: Default::default(),
            theme_button: Rect::NOTHING,
            tab_pressed: false,
            path_tab: false,
            toast: None,
            shot,
            title: String::new(),
        };
        app.load(&cc.egui_ctx);
        app.clean_downloads(&cc.egui_ctx);
        if let Some(q) = opts.search {
            app.open_search(&cc.egui_ctx);
            if let Some(s) = &mut app.search {
                s.text = q;
                s.inside = opts.inside;
            }
            app.ask_search();
        }
        app
    }

    pub fn palette(&self, ctx: &egui::Context) -> Palette {
        match self.settings.theme {
            Choice::Fixed(p) => p,
            Choice::System => self.system_palette.unwrap_or_else(|| fallback(ctx)),
        }
    }

    fn system_palette(&self, ctx: &egui::Context) -> Palette {
        self.system_palette.unwrap_or_else(|| fallback(ctx))
    }

    pub fn change(&mut self, f: impl FnOnce(&mut Settings)) {
        f(&mut self.settings);
        if self.shot.is_none() {
            self.settings.save();
        }
        self.table.dirty = true;
    }

    /// The saved Places, or the defaults when the person never changed them. The demo uses its made-up list.
    pub fn place_paths(&self) -> Vec<PathBuf> {
        if self.demo {
            return self.places.places.iter().map(|p| p.path.clone()).collect();
        }
        self.settings.places.clone().unwrap_or_else(|| places::defaults(&self.home, &self.trash.files()))
    }

    /// Shows and saves new Places. None goes back to the defaults. The demo never saves, so its paths stay out of the settings.
    pub fn set_places(&mut self, paths: Option<Vec<PathBuf>>) {
        let paths = if self.demo { Some(paths.unwrap_or_else(|| self.place_paths())) } else { paths };
        // Rows that stay keep their icon, so the demo folders keep theirs too.
        let old = std::mem::take(&mut self.places.places);
        self.places.places = places::list(&self.home, &self.trash.files(), paths.as_deref())
            .into_iter()
            .map(|p| old.iter().find(|o| o.path == p.path).cloned().unwrap_or(p))
            .collect();
        if self.pick.is_some() {
            self.places.places.retain(|p| p.icon != Icon::Trash);
        }
        if !self.demo {
            self.change(|s| s.places = paths);
        }
    }

    pub fn add_place(&mut self, path: PathBuf) {
        let mut paths = self.place_paths();
        if !paths.contains(&path) {
            paths.push(path);
        }
        self.set_places(Some(paths));
    }

    pub fn remove_place(&mut self, path: &Path) {
        let mut paths = self.place_paths();
        paths.retain(|p| p != path);
        self.set_places(Some(paths));
    }

    /// Moves a place in front of `before`, or to the end when `before` is None.
    pub fn move_place(&mut self, from: &Path, before: Option<&Path>) {
        let mut paths = self.place_paths();
        let Some(i) = paths.iter().position(|p| p == from) else { return };
        let moved = paths.remove(i);
        let at = before.and_then(|b| paths.iter().position(|p| p == b)).unwrap_or(paths.len());
        paths.insert(at, moved);
        self.set_places(Some(paths));
    }

    pub fn sort_by(&mut self, key: SortKey) {
        self.change(|s| {
            if s.sort == key {
                s.desc = !s.desc;
            } else {
                s.sort = key;
                s.desc = key.default_desc();
            }
        });
    }

    pub fn set_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.table.dirty = true;
        self.table.offset = 0.0;
        self.ask_search();
    }

    pub fn in_trash(&self) -> bool {
        self.search.is_none() && self.trash.contains(&self.dir)
    }

    // ---- Navigation ----

    /// Opens `dir`. Going up selects the folder you came from.
    pub fn go(&mut self, ctx: &egui::Context, dir: PathBuf, history: bool) {
        let dir = fs::normalize(&dir);
        if dir == self.dir {
            self.close_search(ctx);
            return;
        }
        if history {
            self.back.push(self.dir.clone());
            self.fwd.clear();
        }
        let from = std::mem::replace(&mut self.dir, dir);
        self.search = None;
        self.quiet_search();
        self.sel.clear();
        self.select_after = from.strip_prefix(&self.dir).ok().and_then(|r| r.components().next()).map(|c| c.as_os_str().to_string_lossy().into_owned()).into_iter().collect();
        self.filter.clear();
        self.rename = None;
        self.path_edit = None;
        self.table.offset = 0.0;
        // Rows index into the entries, so both go together.
        self.listing.entries.clear();
        self.table.rows.clear();
        self.table.dirty = true;
        self.load(ctx);
    }

    pub fn up(&mut self, ctx: &egui::Context) {
        if let Some(p) = self.dir.parent().map(Path::to_path_buf) {
            self.go(ctx, p, true);
        }
    }

    pub fn go_back(&mut self, ctx: &egui::Context) {
        if self.search.is_some() {
            self.close_search(ctx);
            return;
        }
        if let Some(p) = self.back.pop() {
            self.fwd.push(self.dir.clone());
            self.go(ctx, p, false);
        }
    }

    pub fn go_forward(&mut self, ctx: &egui::Context) {
        if let Some(p) = self.fwd.pop() {
            self.back.push(self.dir.clone());
            self.go(ctx, p, false);
        }
    }

    fn load(&mut self, ctx: &egui::Context) {
        self.listing.seq += 1;
        self.listing.loading = true;
        self.listing.rx = Some(fs::spawn_list(ctx.clone(), self.dir.clone(), self.listing.seq));
        self.listing.stamp = fs::stamp(&self.dir);
        self.listing.checked = Instant::now();
    }

    pub fn reload(&mut self, ctx: &egui::Context) {
        if self.search.is_none() {
            self.load(ctx);
            return;
        }
        if let Some(e) = &mut self.engine {
            e.update();
        }
        self.ask_search();
    }

    // ---- Search ----

    pub fn open_search(&mut self, ctx: &egui::Context) {
        if let Some(s) = &mut self.search {
            s.focus = true;
            return;
        }
        let place = if self.demo { Place::only(&self.home) } else { Place::system(&self.home) };
        self.engine.get_or_insert_with(|| Engine::start(ctx, place)).update();
        self.search = Some(Search { text: String::new(), scope: self.last_scope, inside: false, lines: HashMap::new(), focus: true, answer: None, seq: 0, shown_for: 0 });
        // A folder listing that comes late must not replace the results.
        self.listing.seq += 1;
        self.listing.rx = None;
        self.listing.loading = false;
        self.listing.error = None;
        self.clear_rows();
        self.rename = None;
        self.path_edit = None;
        self.tab = Tab::All;
    }

    fn clear_rows(&mut self) {
        self.sel.clear();
        self.listing.entries.clear();
        self.table.rows.clear();
        self.table.offset = 0.0;
    }

    pub fn close_search(&mut self, ctx: &egui::Context) {
        if self.search.take().is_none() {
            return;
        }
        self.quiet_search();
        ctx.memory_mut(|m| m.surrender_focus(Id::unique(FIND_ID)));
        self.clear_rows();
        self.load(ctx);
    }

    fn quiet_search(&self) {
        if let Some(e) = &self.engine {
            e.quiet();
        }
    }

    /// The picker searches only for the kind that the app accepts, so the best matches can be picked.
    fn search_kind(&self) -> Tab {
        match &self.pick {
            Some(p) if self.tab == Tab::All => p.kind(),
            _ => self.tab,
        }
    }

    pub fn ask_search(&mut self) {
        let kind = self.search_kind();
        let (Some(s), Some(e)) = (&mut self.search, &self.engine) else { return };
        s.seq = e.ask(Ask { text: s.text.clone(), scope: s.scope, here: self.dir.clone(), kind, inside: s.inside });
    }

    pub fn set_scope(&mut self, scope: Scope) {
        self.last_scope = scope;
        if let Some(s) = &mut self.search {
            s.scope = scope;
        }
        self.ask_search();
    }

    pub fn set_inside(&mut self, on: bool) {
        if let Some(s) = &mut self.search {
            s.inside = on;
            s.focus = true;
        }
        self.ask_search();
    }

    pub fn search_status(&self) -> Status {
        self.engine.as_ref().map(Engine::status).unwrap_or_default()
    }

    /// Opens the folder of the result under the cursor and selects the result in it.
    pub fn show_in_folder(&mut self, ctx: &egui::Context) {
        let Some(e) = self.cursor_entry().cloned() else { return };
        let Some(dir) = e.path.parent().map(Path::to_path_buf) else { return };
        if e.hidden() && !self.settings.hidden {
            self.change(|s| s.hidden = true);
        }
        self.tab = Tab::All;
        self.go(ctx, dir, true);
        self.select_after = vec![e.base().to_string()];
    }

    fn poll_search(&mut self, ctx: &egui::Context) {
        let (Some(s), Some(e)) = (&mut self.search, &self.engine) else { return };
        let st = e.status();
        if st.building || st.refreshing {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let Some(a) = e.poll() else { return };
        if a.seq != s.seq {
            return;
        }
        let new_text = s.shown_for != a.seq;
        s.shown_for = a.seq;
        s.answer = (!s.text.trim().is_empty()).then_some(Counted { shown: a.named, total: a.total, texts: a.lines.len(), reading: a.reading, took: a.took });
        s.lines = a.lines;
        let had_none = self.listing.entries.is_empty();
        self.listing.entries = a.entries;
        if let Some(p) = &self.pick {
            self.listing.entries.retain(|e| p.shows(e));
            if let Some(c) = &mut s.answer {
                c.shown = self.listing.entries.len();
                c.total = c.shown;
            }
        }
        self.table.rows = (0..self.listing.entries.len()).collect();
        self.table.dirty = false;
        let keep = !self.select_after.is_empty();
        if keep {
            self.apply_select_after();
        }
        let here: BTreeSet<&String> = self.listing.entries.iter().map(|e| &e.name).collect();
        self.sel.names.retain(|n| here.contains(n));
        // Text matches come in parts. A selection that was cleared stays so when more come.
        let lost = match &self.sel.cursor {
            Some(c) => !here.contains(c),
            None => had_none,
        };
        if (new_text && !keep) || lost {
            self.sel.clear();
            if let Some(first) = self.listing.entries.first().map(|e| e.name.clone()) {
                self.sel.only(&first);
            }
            self.table.scroll_to_cursor = true;
        }
    }

    // ---- Selection ----

    pub fn entry(&self, name: &str) -> Option<&Entry> {
        self.listing.entries.iter().find(|e| e.name == name)
    }

    pub fn cursor_entry(&self) -> Option<&Entry> {
        self.entry(self.sel.cursor.as_deref()?)
    }

    /// Selected entries in row order.
    pub fn selected(&self) -> Vec<&Entry> {
        self.table.rows.iter().filter_map(|&i| self.listing.entries.get(i)).filter(|e| self.sel.names.contains(&e.name)).collect()
    }

    fn row_names(&self) -> Vec<String> {
        self.table.rows.iter().filter_map(|&i| self.listing.entries.get(i)).map(|e| e.name.clone()).collect()
    }

    /// A click on a row. Ctrl adds or removes it, Shift selects the range from the anchor.
    pub fn click(&mut self, name: &str, mods: Modifiers) {
        let one = self.pick.as_ref().is_some_and(|p| !p.many());
        let mods = if one { Modifiers::NONE } else { mods };
        if mods.shift {
            self.select_range(name);
        } else if mods.command {
            if !self.sel.names.remove(name) {
                self.sel.names.insert(name.to_string());
            }
            self.sel.cursor = Some(name.to_string());
            self.sel.anchor = Some(name.to_string());
        } else {
            self.sel.only(name);
        }
        self.pick_clicked();
    }

    fn select_range(&mut self, to: &str) {
        let names = self.row_names();
        let a = self.sel.anchor.as_deref().and_then(|n| names.iter().position(|x| x == n));
        let b = names.iter().position(|x| x == to);
        if let (Some(a), Some(b)) = (a, b) {
            self.sel.names = names[a.min(b)..=a.max(b)].iter().cloned().collect();
        } else {
            self.sel.only(to);
        }
        self.sel.cursor = Some(to.to_string());
    }

    fn move_cursor(&mut self, step: isize, extend: bool) {
        let names = self.row_names();
        if names.is_empty() {
            return;
        }
        let cur = self.sel.cursor.as_deref().and_then(|n| names.iter().position(|x| x == n));
        let next = match cur {
            None if step < 0 => names.len() - 1,
            None => 0,
            Some(i) => (i as isize).saturating_add(step).clamp(0, names.len() as isize - 1) as usize,
        };
        let name = names[next].clone();
        if extend && self.pick.as_ref().is_none_or(Pick::many) {
            if self.sel.anchor.is_none() {
                self.sel.anchor = self.sel.cursor.clone().or(Some(name.clone()));
            }
            self.select_range(&name);
        } else {
            self.sel.only(&name);
        }
        self.pick_clicked();
        self.table.scroll_to_cursor = true;
    }

    pub fn select_all(&mut self) {
        if self.pick.as_ref().is_some_and(|p| !p.many()) {
            return;
        }
        self.sel.names = self.row_names().into_iter().collect();
    }

    /// Typing a name jumps to the first row that starts with it. A pause of a second starts a new word.
    fn type_ahead(&mut self, s: &str) {
        if self.typeahead.1.elapsed() > Duration::from_secs(1) {
            self.typeahead.0.clear();
        }
        self.typeahead.0.push_str(&s.to_lowercase());
        self.typeahead.1 = Instant::now();
        let want = self.typeahead.0.clone();
        if let Some(n) = self.row_names().into_iter().find(|n| n.to_lowercase().starts_with(&want)) {
            self.sel.only(&n);
            self.table.scroll_to_cursor = true;
        }
    }

    // ---- Actions ----

    /// Opens folders here and files in their default app.
    pub fn open_selected(&mut self, ctx: &egui::Context) {
        let picked: Vec<Entry> = self.selected().into_iter().cloned().collect();
        let picked = if picked.is_empty() { self.cursor_entry().cloned().into_iter().collect() } else { picked };
        if let [e] = picked.as_slice()
            && e.dir
        {
            self.go(ctx, e.path.clone(), true);
            return;
        }
        if self.picking() {
            match picked.as_slice() {
                [e] => self.pick_open(ctx, &e.clone()),
                _ => self.pick_accept(ctx),
            }
            return;
        }
        if self.shot.is_some() {
            return;
        }
        for e in picked.iter().filter(|e| !e.dir).take(12) {
            if let Err(err) = ops::open(&e.path) {
                self.toast(false, "Cannot open the file", &err);
            }
        }
    }

    pub fn open_path(&mut self, ctx: &egui::Context, e: &Entry) {
        if self.picking() {
            self.pick_open(ctx, e);
        } else if e.dir {
            self.go(ctx, e.path.clone(), true);
        } else if self.shot.is_none()
            && let Err(err) = ops::open(&e.path)
        {
            self.toast(false, "Cannot open the file", &err);
        }
    }

    pub fn start_rename(&mut self) {
        if self.in_trash() {
            return;
        }
        if self.search.is_some() {
            self.toast(false, "Cannot rename in the search", "Ctrl+Enter shows it in its folder");
            return;
        }
        let Some(e) = self.cursor_entry() else { return };
        let old = e.name.clone();
        self.sel.only(&old);
        self.rename = Some(Rename { text: old.clone(), old, fresh: true });
    }

    pub fn commit_rename(&mut self, ctx: &egui::Context) {
        let Some(r) = self.rename.take() else { return };
        if r.text.trim() == r.old {
            return;
        }
        match ops::rename(&self.dir, &r.old, &r.text) {
            Ok(to) => {
                self.select_after = vec![ops::name_of(&to)];
                self.reload(ctx);
            }
            Err(e) => {
                self.toast(false, "Cannot rename", &e);
                self.rename = Some(Rename { fresh: false, ..r });
            }
        }
    }

    pub fn new_folder(&mut self, ctx: &egui::Context) {
        if self.in_trash() || self.search.is_some() {
            return;
        }
        match ops::new_folder(&self.dir) {
            Ok(p) => {
                let name = ops::name_of(&p);
                self.select_after = vec![name.clone()];
                self.rename_after = Some(name);
                // A filter or a tab could hide the new folder.
                self.filter.clear();
                self.tab = Tab::All;
                self.reload(ctx);
            }
            Err(e) => self.toast(false, "Cannot make a folder", &e),
        }
    }

    pub fn trash_selected(&mut self, ctx: &egui::Context) {
        if self.picking() {
            return;
        }
        let paths: Vec<PathBuf> = self.selected().iter().map(|e| e.path.clone()).collect();
        if paths.is_empty() {
            return;
        }
        if self.in_trash() {
            self.confirm = Some(Confirm::DeleteForever(paths));
            return;
        }
        self.select_after = self.next_after_selection().into_iter().collect();
        // Soroi Files keeps its own trash on the server.
        if let Some(root) = self.net.soroi_mount()
            && let Some(rels) = paths.iter().map(|p| p.strip_prefix(&root).ok().map(Path::to_path_buf)).collect::<Option<Vec<_>>>()
        {
            self.net.trash_soroi(ctx, rels);
            return;
        }
        let mut done = Vec::new();
        let mut failed = None;
        for p in &paths {
            match self.trash.put(p) {
                Ok(t) => done.push(t),
                Err(e) => {
                    failed = Some(format!("{}: {e}", ops::name_of(p)));
                    break;
                }
            }
        }
        if let Some(e) = failed {
            self.toast(false, "Cannot move to the trash", &e);
        } else {
            let what = if done.len() == 1 { ops::name_of(&done[0].from) } else { format::count(done.len(), "item", "items") };
            let undo = if done.iter().all(|t| t.stored.is_some()) { "Ctrl+Z puts it back" } else { "" };
            self.toast(true, &format!("Moved {what} to the trash"), undo);
        }
        self.last_trash = done;
        self.reload(ctx);
    }

    /// The row after the last selected one, or before the first. It takes the selection when the selected rows go away.
    fn next_after_selection(&self) -> Option<String> {
        let names = self.row_names();
        let last = names.iter().rposition(|n| self.sel.names.contains(n))?;
        let first = names.iter().position(|n| self.sel.names.contains(n))?;
        names[last + 1..].first().or_else(|| first.checked_sub(1).map(|i| &names[i])).cloned()
    }

    pub fn undo_trash(&mut self, ctx: &egui::Context) {
        let items = std::mem::take(&mut self.last_trash);
        if items.is_empty() {
            return;
        }
        let mut back = Vec::new();
        for t in &items {
            let Some(stored) = &t.stored else { continue };
            match self.trash.restore(stored) {
                Ok(to) => back.push(to),
                Err(e) => self.toast(false, "Cannot put it back", &e),
            }
        }
        if !back.is_empty() {
            self.select_after = back.iter().filter(|p| p.parent() == Some(self.dir.as_path())).map(|p| ops::name_of(p)).collect();
            self.toast(true, "Put back", &format::count(back.len(), "item", "items"));
            self.reload(ctx);
        }
    }

    /// None when user-dirs.dirs names the home folder as Downloads, which means there is no such folder.
    fn downloads(&self) -> Option<PathBuf> {
        let dir = if self.demo { Some(self.home.join("Downloads")) } else { dirs::download_dir() };
        dir.filter(|d| !self.home.starts_with(d))
    }

    /// Moves old downloads to the trash on a thread, when Settings has it on. The result arrives in `poll`.
    fn clean_downloads(&mut self, ctx: &egui::Context) {
        if !self.settings.clean_downloads || self.picking() || self.cleaning.is_some() {
            return;
        }
        let Some(dir) = self.downloads() else { return };
        let (tx, rx) = std::sync::mpsc::channel();
        let (bin, ctx) = (self.trash.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(bin.put_old(&dir, date::now()));
            ctx.request_repaint();
        });
        self.cleaning = Some(rx);
    }

    pub fn restore_selected(&mut self, ctx: &egui::Context) {
        let names: Vec<String> = self.selected().iter().map(|e| e.name.clone()).collect();
        let mut last = None;
        for n in &names {
            match self.trash.restore(n) {
                Ok(to) => last = Some(to),
                Err(e) => {
                    self.toast(false, &format!("Cannot restore {n}"), &e);
                    self.reload(ctx);
                    return;
                }
            }
        }
        if let Some(to) = last {
            let where_ = to.parent().map(|p| fs::tilde(p, &self.home)).unwrap_or_default();
            let what = if names.len() == 1 { names[0].clone() } else { format::count(names.len(), "item", "items") };
            self.toast(true, &format!("Restored {what}"), &format!("to {where_}"));
        }
        self.reload(ctx);
    }

    /// Puts the selected files on the clipboard. A single image can also be pasted as an image.
    pub fn copy(&mut self, ctx: &egui::Context, cut: bool) {
        let paths: Vec<PathBuf> = self.selected().iter().map(|e| e.path.clone()).collect();
        if paths.is_empty() || (cut && (self.in_trash() || self.picking())) {
            return;
        }
        let image = !cut && paths.len() == 1 && clipboard::image_mime(&paths[0]).is_some();
        let text = paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n");
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            self.clip_rx = Some(clipboard::offer(ctx, &paths, cut));
        } else {
            copy_fallback(ctx, &paths, cut, &text);
        }
        let what = if paths.len() == 1 { ops::name_of(&paths[0]) } else { format::count(paths.len(), "item", "items") };
        let title = if cut { format!("Cut {what}") } else { format!("Copied {what}") };
        self.toast(true, &title, if image { "Paste it as an image or as a file" } else { "Paste with Ctrl+V in another folder or app" });
        self.clip = Some(Clip { paths, cut, text });
    }

    /// Pastes the copied items. Files that another app put on the clipboard, or text that lists existing paths, work too.
    pub fn paste(&mut self, ctx: &egui::Context, text: Option<&str>) {
        if self.in_trash() || self.job.is_some() || self.search.is_some() || self.picking() {
            return;
        }
        if let Some(f) = clipboard::files() {
            // A cut of our own also clears the faded rows, so it goes the same way as before.
            let cut = match &self.clip {
                Some(c) if c.paths == f.paths => c.cut,
                _ => f.cut,
            };
            self.start_job(ctx, if cut { JobKind::Move } else { JobKind::Copy }, f.paths, cut);
            return;
        }
        // Paths copied as text after our own copy win. Other text, or a clipboard we could not write, leaves our copy.
        let text_paths = text.and_then(|t| fs::clipboard_paths(t, &self.home));
        let (paths, cut) = match (&self.clip, text_paths) {
            (Some(c), Some(p)) if text.map(str::trim) != Some(c.text.trim()) => (p, false),
            (Some(c), _) => (c.paths.clone(), c.cut),
            (None, Some(p)) => (p, false),
            (None, None) => {
                self.toast(false, "Nothing to paste", "Copy files with Ctrl+C first");
                return;
            }
        };
        self.start_job(ctx, if cut { JobKind::Move } else { JobKind::Copy }, paths, cut);
    }

    /// Files dropped on the window are copied here.
    fn dropped(&mut self, ctx: &egui::Context) {
        let paths: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        // The picker opens the folder of a dropped file and selects it.
        if self.picking() {
            if let Some(p) = paths.first() {
                let dir = if p.is_dir() { Some(p.as_path()) } else { p.parent() };
                if let Some(dir) = dir {
                    self.go(ctx, dir.to_path_buf(), true);
                    self.select_after = if p.is_dir() { Vec::new() } else { vec![ops::name_of(p)] };
                    self.table.dirty = true;
                }
            }
            return;
        }
        if !paths.is_empty() && !self.in_trash() && self.job.is_none() && self.search.is_none() {
            self.start_job(ctx, JobKind::Copy, paths, false);
        }
    }

    fn start_job(&mut self, ctx: &egui::Context, kind: JobKind, paths: Vec<PathBuf>, clears_clip: bool) {
        let count = paths.len();
        let rx = match kind {
            JobKind::Delete => ops::spawn_delete(ctx.clone(), paths),
            _ => ops::spawn_paste(ctx.clone(), paths, self.dir.clone(), kind == JobKind::Move),
        };
        let stop = Arc::default();
        self.job = Some(Job { kind, count, rx, done: 0, total: 0, name: String::new(), clears_clip, what: String::new(), stop, extract: None });
    }

    /// The selected archives Burrow can open.
    pub fn selected_archives(&self) -> Vec<PathBuf> {
        self.selected().iter().filter(|e| !e.dir && archive::is_archive(&e.name)).map(|e| e.path.clone()).collect()
    }

    fn can_change_here(&self) -> bool {
        !self.in_trash() && self.job.is_none() && self.search.is_none() && !self.picking()
    }

    /// Starts extracting `paths` into `dest`. `password` is for the first archive.
    pub fn start_extract(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>, dest: PathBuf, own_folder: bool, password: Option<String>) {
        let stop: Arc<AtomicBool> = Arc::default();
        let (count, what) = (paths.len(), Self::archives_label(&paths));
        let rx = archive::spawn_extract(ctx.clone(), stop.clone(), paths, dest.clone(), own_folder, password);
        let extract = Some((dest, own_folder));
        self.job = Some(Job { kind: JobKind::Extract, count, rx, done: 0, total: 0, name: String::new(), clears_clip: false, what, stop, extract });
    }

    pub fn stop_job(&mut self) {
        if let Some(j) = &self.job {
            j.stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    fn archives_label(paths: &[PathBuf]) -> String {
        if paths.len() == 1 { ops::name_of(&paths[0]) } else { format::count(paths.len(), "archive", "archives") }
    }

    /// Extracts the selected archives into this folder. `own_folder` keeps even a single top item in a new folder.
    pub fn extract_selected(&mut self, ctx: &egui::Context, own_folder: bool) {
        let paths = self.selected_archives();
        if paths.is_empty() || !self.can_change_here() {
            return;
        }
        self.start_extract(ctx, paths, self.dir.clone(), own_folder, None);
    }

    /// Starts "Extract to": the user opens a folder, then the bar at the bottom extracts there.
    pub fn ask_extract_to(&mut self) {
        let paths = self.selected_archives();
        if !paths.is_empty() && !self.picking() {
            self.extract_to = Some(paths);
        }
    }

    pub fn extract_to_here(&mut self, ctx: &egui::Context) {
        if !self.can_change_here() {
            let why = if self.in_trash() { "Not into the trash" } else { "Open a folder first" };
            self.toast(false, "Cannot extract here", why);
            return;
        }
        let Some(paths) = self.extract_to.take() else { return };
        self.start_extract(ctx, paths, self.dir.clone(), false, None);
    }

    /// Packs the selected items into a new zip file in this folder.
    pub fn compress_selected(&mut self, ctx: &egui::Context) {
        let paths: Vec<PathBuf> = self.selected().iter().map(|e| e.path.clone()).collect();
        if paths.is_empty() || !self.can_change_here() {
            return;
        }
        let (count, what) = (paths.len(), archive::zip_name(&paths));
        let stop: Arc<AtomicBool> = Arc::default();
        let rx = archive::spawn_compress(ctx.clone(), stop.clone(), paths);
        self.job = Some(Job { kind: JobKind::Compress, count, rx, done: 0, total: 0, name: String::new(), clears_clip: false, what, stop, extract: None });
    }

    /// Opens the selected images in Pinhole's optimize dialog.
    pub fn optimize_selected(&mut self) {
        let paths: Vec<PathBuf> = self.selected().iter().filter(|e| !e.dir && ops::convertible(&e.name)).map(|e| e.path.clone()).collect();
        if paths.is_empty() || self.shot.is_some() {
            return;
        }
        let Some(bin) = ops::pinhole() else {
            self.toast(false, "Pinhole is not installed", "Install soroi-pinhole to optimize images.");
            return;
        };
        if let Err(e) = ops::optimize_images(&bin, &paths) {
            self.toast(false, "Cannot open Pinhole", &e);
        }
    }

    pub fn copy_path(&mut self, ctx: &egui::Context) {
        let paths: Vec<String> = self.selected().iter().map(|e| e.path.display().to_string()).collect();
        if paths.is_empty() && self.search.is_some() {
            return;
        }
        let text = if paths.is_empty() { self.dir.display().to_string() } else { paths.join("\n") };
        ctx.copy_text(text.clone());
        self.toast(true, "Copied the path", text.lines().next().unwrap_or_default());
    }

    pub fn terminal_here(&mut self) {
        if self.shot.is_some() || self.picking() {
            return;
        }
        // In the search it opens where the result is.
        let found = self.search.as_ref().and(self.cursor_entry()).and_then(|e| if e.dir { Some(e.path.clone()) } else { e.path.parent().map(Path::to_path_buf) });
        if let Err(e) = ops::open_terminal(&found.unwrap_or_else(|| self.dir.clone())) {
            self.toast(false, "Cannot open a terminal", &e);
        }
    }

    pub fn ask_empty_trash(&mut self) {
        self.confirm = Some(Confirm::EmptyTrash);
    }

    pub fn ask_delete(&mut self) {
        if self.picking() {
            return;
        }
        let paths: Vec<PathBuf> = self.selected().iter().map(|e| e.path.clone()).collect();
        if !paths.is_empty() {
            self.confirm = Some(Confirm::DeleteForever(paths));
        }
    }

    pub fn toggle_hidden(&mut self) {
        self.change(|s| s.hidden = !s.hidden);
    }

    pub fn toggle_grid(&mut self) {
        self.change(|s| s.grid = !s.grid);
        self.table.scroll_to_cursor = true;
    }

    /// Handles finished mounts and refreshes of phones and shares.
    fn poll_net(&mut self, ctx: &egui::Context) {
        for ev in self.net.poll(ctx) {
            match ev {
                net::Event::Mounted { uri, kind, path } => {
                    if kind == remote::Kind::Share {
                        self.settings.servers.retain(|s| !remote::same_uri(s, &uri));
                        self.settings.servers.insert(0, uri);
                        self.settings.servers.truncate(12);
                        self.settings.save();
                    }
                    self.net.dialog = None;
                    self.go(ctx, path, true);
                }
                net::Event::NeedsLogin { uri } => {
                    let d = self.net.dialog.get_or_insert_with(net::Connect::default);
                    if d.user.is_empty() {
                        d.user = remote::user_of(&uri).or_else(|| std::env::var("USER").ok()).unwrap_or_default();
                    }
                    d.address = uri;
                    d.needs_login = true;
                    d.error = None;
                    d.focus = true;
                }
                net::Event::Failed(error) => match &mut self.net.dialog {
                    Some(d) => d.error = Some(error.text()),
                    None => self.toast(false, "Cannot connect", &error.text()),
                },
                net::Event::Unmounted { path } => {
                    if let Some(p) = path
                        && self.dir.starts_with(&p)
                    {
                        let home = self.home.clone();
                        self.go(ctx, home, true);
                    }
                    self.toast(true, "Disconnected", "");
                }
                net::Event::UnmountFailed(e) => self.toast(false, "Cannot disconnect", &e),
                net::Event::SignedIn => {
                    let who = self.net.soroi.as_ref().map(|a| format!("{} in {}", a.email, a.workspace)).unwrap_or_default();
                    self.toast(true, "Connected to Soroi Files", &who);
                    if self.net.available {
                        self.net.mount_soroi(ctx);
                    }
                }
                net::Event::SignInFailed(e) => self.toast(false, "Cannot connect to Soroi Files", &e),
                net::Event::NotSignedOut => self.toast(false, "Soroi Files is still signed in", crate::soroi::signin::NOT_SIGNED_OUT),
                net::Event::SoroiTrashed { done, error } => {
                    match error {
                        Some(e) => self.toast(false, "Cannot move to the Soroi Files trash", &e),
                        None => self.toast(true, &format!("Moved {} to the Soroi Files trash", format::count(done, "item", "items")), "Restore it in Soroi Files"),
                    }
                    self.reload(ctx);
                }
            }
        }
    }

    /// Mounts a phone or share from the sidebar, or opens it when it is mounted.
    pub fn open_remote(&mut self, ctx: &egui::Context, r: &remote::Remote) {
        match &r.path {
            Some(p) => self.go(ctx, p.clone(), true),
            None if r.kind == remote::Kind::Soroi => self.net.mount_soroi(ctx),
            None => self.net.mount(ctx, r.uri.clone(), None),
        }
    }

    pub fn toast(&mut self, ok: bool, title: &str, detail: &str) {
        self.toast = Some(Toast { ok, title: title.into(), detail: detail.into(), at: Instant::now() });
    }

    // ---- Frame loop ----

    fn poll(&mut self, ctx: &egui::Context) {
        // Some desktops let no helper set the clipboard. Then this window does.
        if let Some(Ok(r)) = self.clip_rx.as_ref().map(Receiver::try_recv) {
            self.clip_rx = None;
            if let (Err(e), Some(c)) = (r, &self.clip) {
                eprintln!("burrow: clipboard helper: {e}");
                copy_fallback(ctx, &c.paths, c.cut, &c.text);
            }
        }
        if let Some(Ok((done, failed))) = self.cleaning.as_ref().map(Receiver::try_recv) {
            self.cleaning = None;
            if let Some(e) = failed {
                self.toast(false, "Cannot clean up all of Downloads", &e);
            } else if !done.is_empty() {
                let undo = if done.iter().all(|t| t.stored.is_some()) { "Ctrl+Z puts them back" } else { "" };
                self.toast(true, &format!("Moved {} to the trash", format::count(done.len(), "old download", "old downloads")), undo);
            }
            if !done.is_empty() {
                self.last_trash = done;
                self.reload(ctx);
            }
        }
        self.pick_frame(ctx);
        let mut msgs = Vec::new();
        let mut hung_up = false;
        if let Some(rx) = &self.listing.rx {
            loop {
                match rx.try_recv() {
                    Ok(m) => msgs.push(m),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        hung_up = true;
                        break;
                    }
                }
            }
        }
        for m in msgs {
            match m {
                fs::Msg::Listed { seq, result } if seq == self.listing.seq => {
                    // Counts from the last listing stay until the new ones come, so the Size column does not blink.
                    let old: Vec<(String, Option<usize>)> = self.listing.entries.iter().map(|e| (e.name.clone(), e.items)).collect();
                    match result {
                        Ok(mut v) => {
                            for e in v.iter_mut().filter(|e| e.dir) {
                                e.items = old.iter().find(|(n, _)| *n == e.name).and_then(|(_, c)| *c);
                            }
                            self.listing.entries = v;
                            self.listing.error = None;
                        }
                        Err(e) => {
                            self.listing.entries.clear();
                            self.listing.error = Some(e);
                        }
                    }
                    self.listing.loading = false;
                    self.table.dirty = true;
                }
                fs::Msg::Counts { seq, counts } if seq == self.listing.seq => {
                    for (i, c) in counts {
                        if let Some(e) = self.listing.entries.get_mut(i) {
                            e.items = c;
                        }
                    }
                    if self.settings.sort == SortKey::Size {
                        self.table.dirty = true;
                    }
                }
                _ => {}
            }
        }
        // The thread sends the entries, then the folder counts. It hangs up when both are sent.
        if hung_up {
            self.listing.rx = None;
            self.listing.loading = false;
        }

        let mut finished = None;
        let mut locked = None;
        if let Some(job) = &mut self.job {
            while let Ok(m) = job.rx.try_recv() {
                match m {
                    JobMsg::Progress { done, total, name } => {
                        job.done = done;
                        job.total = total;
                        job.name = name;
                    }
                    JobMsg::Done(r) => finished = Some(r),
                    JobMsg::Password { rest, wrong } => locked = Some((rest, wrong)),
                }
            }
        }
        if let Some(r) = finished {
            let job = self.job.take().expect("job is running");
            let asked = locked.is_some();
            if let (Some((archives, wrong)), Some((dest, own_folder))) = (locked, job.extract.clone()) {
                self.password = Some(PasswordAsk { archives, dest, own_folder, wrong, text: String::new() });
            }
            match r {
                // The archives before a locked one are done. The toast waits for the rest.
                Ok(_) if asked => {}
                Ok(made) => {
                    let what = format::count(job.count, "item", "items");
                    let title = match job.kind {
                        JobKind::Copy => format!("Copied {what}"),
                        JobKind::Move => format!("Moved {what}"),
                        JobKind::Delete => format!("Deleted {what} for good"),
                        JobKind::Extract => format!("Extracted {}", job.what),
                        JobKind::Compress => format!("Made {}", made.first().map(|p| ops::name_of(p)).unwrap_or(job.what.clone())),
                    };
                    let detail = match (job.kind, made.as_slice()) {
                        (JobKind::Extract, [one]) if one.parent() == Some(self.dir.as_path()) => format!("Made {}", ops::name_of(one)),
                        (JobKind::Extract, [one]) => format!("Made {}", fs::tilde(one, &self.home)),
                        _ => fs::tilde(&self.dir, &self.home),
                    };
                    self.toast(true, &title, &detail);
                    let here: Vec<String> = made.iter().filter(|p| p.parent() == Some(self.dir.as_path())).map(|p| ops::name_of(p)).collect();
                    if !here.is_empty() {
                        self.select_after = here;
                    }
                    if job.clears_clip {
                        self.clip = None;
                    }
                }
                Err(e) => self.toast(false, &format!("{} stopped", job.kind.verb()), &e),
            }
            self.reload(ctx);
        }

        // Changes made by other programs show up within a second.
        if self.search.is_none() && !self.listing.loading && self.listing.checked.elapsed() > Duration::from_secs(1) {
            self.listing.checked = Instant::now();
            if fs::stamp(&self.dir) != self.listing.stamp {
                self.reload(ctx);
            }
        }
        if !self.demo && self.places_at.elapsed() > Duration::from_secs(10) {
            self.places_at = Instant::now();
            self.places.drives = places::drives();
        }
        self.poll_net(ctx);

        self.poll_search(ctx);
        if self.search.is_none() && self.table.dirty && !self.listing.loading {
            self.table.rows = fs::rows(&self.listing.entries, self.tab, &self.filter, self.settings.hidden, self.settings.sort, self.settings.desc);
            if let Some(p) = &self.pick {
                self.table.rows.retain(|&i| self.listing.entries.get(i).is_some_and(|e| p.shows(e)));
            }
            self.table.dirty = false;
            self.apply_select_after();
            let visible: BTreeSet<String> = self.row_names().into_iter().collect();
            self.sel.names.retain(|n| visible.contains(n));
            if self.sel.cursor.as_ref().is_some_and(|c| !visible.contains(c)) {
                self.sel.cursor = self.sel.names.iter().next().cloned();
            }
        }

        let cursor = if self.sel.names.len() == 1 { self.cursor_entry().cloned() } else { None };
        let line = cursor.as_ref().and_then(|e| self.search.as_ref()?.lines.get(&e.name)).map(|l| l.number);
        self.preview.want(ctx, cursor.as_ref(), line);
        self.preview.poll(ctx);

        let title = match &self.pick {
            Some(p) => p.title().to_string(),
            None => format!("{} · Burrow", views::dir_label(self)),
        };
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        if self.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    fn apply_select_after(&mut self) {
        if self.select_after.is_empty() {
            return;
        }
        let want = std::mem::take(&mut self.select_after);
        let names = self.row_names();
        // `--select` and type-to-find take a part of a name. Picked names match whole.
        let found: Vec<String> = want
            .iter()
            .filter_map(|w| names.iter().find(|n| *n == w).or_else(|| names.iter().find(|n| n.contains(w.as_str()))).cloned())
            .collect();
        if let Some(first) = found.first() {
            self.sel.only(first);
            self.sel.names.extend(found.iter().cloned());
            self.table.scroll_to_cursor = true;
        }
        if let Some(r) = self.rename_after.take()
            && found.contains(&r)
        {
            self.start_rename();
        }
    }

    fn row_h(&self) -> f32 {
        if self.search.as_ref().is_some_and(|s| s.inside) { views::search::TALL_ROW_H } else { views::files::ROW_H }
    }

    pub fn typing(ctx: &egui::Context) -> bool {
        ctx.memory(|m| m.focused().is_some())
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.bug.is_open() {
            return;
        }
        if self.confirm.is_some() || self.net.dialog.is_some() || self.password.is_some() {
            return;
        }
        let find = Id::unique(FIND_ID);
        let in_find = self.search.is_some() && ctx.memory(|m| m.has_focus(find));
        let tab = std::mem::take(&mut self.tab_pressed);
        let paste_key = std::mem::take(&mut self.paste_key.fired);
        if self.pick_name_keys(ctx, tab) {
            return;
        }
        if tab && in_find {
            let at = self.search.as_ref().map_or(0, |s| Scope::ALL.iter().position(|x| *x == s.scope).unwrap_or(0));
            self.set_scope(Scope::ALL[(at + 1) % Scope::ALL.len()]);
        }
        if tab && !Self::typing(ctx) {
            let i = Tab::ALL.iter().position(|t| *t == self.tab).unwrap_or(0);
            self.set_tab(Tab::ALL[(i + 1) % Tab::ALL.len()]);
        }
        let press = |k: Key, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        let (back, fwd) = ctx.input(|i| (i.pointer.button_pressed(PointerButton::Extra1), i.pointer.button_pressed(PointerButton::Extra2)));
        if back {
            self.go_back(ctx);
        }
        if fwd {
            self.go_forward(ctx);
        }
        if press(Key::F5, Modifiers::NONE) || press(Key::R, Modifiers::COMMAND) {
            self.reload(ctx);
        }
        if press(Key::L, Modifiers::COMMAND) {
            self.close_search(ctx);
            self.path_edit = Some(fs::tilde(&self.dir, &self.home) + "/");
        }
        // Before Ctrl+F, which would match with Shift held too.
        if press(Key::F, Modifiers::COMMAND | Modifiers::SHIFT) {
            let on = self.search.as_ref().is_none_or(|s| !s.inside);
            self.open_search(ctx);
            self.set_inside(on);
        }
        if press(Key::F, Modifiers::COMMAND) {
            self.open_search(ctx);
        }
        if press(Key::H, Modifiers::COMMAND) {
            self.toggle_hidden();
        }
        if self.search.is_none() && press(Key::G, Modifiers::COMMAND) {
            self.toggle_grid();
        }
        if self.side_open.is_some() && press(Key::Escape, Modifiers::NONE) {
            self.side_open = None;
        }
        let search = Id::unique(SEARCH_ID);
        if ctx.memory(|m| m.has_focus(search)) {
            if press(Key::Escape, Modifiers::NONE) {
                self.filter.clear();
                self.table.dirty = true;
                ctx.memory_mut(|m| m.surrender_focus(search));
            }
            if press(Key::Enter, Modifiers::NONE) || press(Key::ArrowDown, Modifiers::NONE) {
                ctx.memory_mut(|m| m.surrender_focus(search));
                if self.sel.cursor.is_none() {
                    self.move_cursor(1, false);
                }
            }
        }
        // The field keeps the focus while these keys work on the results.
        if in_find {
            if press(Key::Escape, Modifiers::NONE) {
                self.close_search(ctx);
                return;
            }
            if press(Key::Enter, Modifiers::COMMAND) {
                self.show_in_folder(ctx);
            }
            if press(Key::Enter, Modifiers::NONE) {
                self.open_selected(ctx);
            }
            if press(Key::C, Modifiers::COMMAND | Modifiers::SHIFT) {
                self.copy_path(ctx);
            }
            // Ctrl+C copies the marked search text, or the result when no text is marked.
            let marked = egui::TextEdit::load_state(ctx, find).and_then(|s| s.cursor.char_range()).is_some_and(|r| !r.is_empty());
            if !marked && ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Copy))) {
                ctx.input_mut(|i| i.events.retain(|e| !matches!(e, Event::Copy)));
                self.copy(ctx, false);
            }
            let page = ((self.table.view_h / self.row_h()) as isize - 1).max(1);
            for (k, step) in [(Key::ArrowDown, 1), (Key::ArrowUp, -1), (Key::PageDown, page), (Key::PageUp, -page)] {
                if press(k, Modifiers::NONE) {
                    self.move_cursor(step, false);
                }
                if press(k, Modifiers::SHIFT) {
                    self.move_cursor(step, true);
                }
            }
        }
        if Self::typing(ctx) {
            return;
        }
        let events: Vec<Event> = ctx.input(|i| i.events.clone());
        for e in &events {
            match e {
                Event::Copy => self.copy(ctx, false),
                Event::Cut => self.copy(ctx, true),
                Event::Paste(text) => self.paste(ctx, Some(text)),
                Event::PasteImage(_) => self.paste(ctx, None),
                Event::Text(s) if self.search.is_some() => {
                    if let Some(q) = &mut self.search {
                        q.focus = true;
                        if s != "/" {
                            q.text.push_str(s);
                        }
                    }
                    self.ask_search();
                }
                Event::Text(s) if s != "/" && !s.trim().is_empty() => self.type_ahead(s),
                _ => {}
            }
        }
        if paste_key {
            self.paste(ctx, None);
        }
        self.dropped(ctx);

        if press(Key::Escape, Modifiers::NONE) {
            if self.theme_menu {
                self.theme_menu = false;
            } else if self.search.is_some() {
                self.close_search(ctx);
            } else if !self.filter.is_empty() {
                self.filter.clear();
                self.table.dirty = true;
            } else if self.picking() {
                self.pick_cancel(ctx);
            } else if self.extract_to.is_some() {
                self.extract_to = None;
            } else {
                self.sel.clear();
            }
        }
        if press(Key::Slash, Modifiers::NONE) && self.search.is_none() {
            self.table.focus_search = true;
        }
        if self.search.is_some() && press(Key::Enter, Modifiers::COMMAND) {
            self.show_in_folder(ctx);
        }
        if self.picking() && press(Key::Enter, Modifiers::COMMAND) {
            self.pick_accept(ctx);
        }
        if self.extract_to.is_some() && self.search.is_none() && press(Key::Enter, Modifiers::COMMAND) {
            self.extract_to_here(ctx);
        }
        if press(Key::Enter, Modifiers::NONE) {
            self.open_selected(ctx);
        }
        if press(Key::Backspace, Modifiers::NONE) || press(Key::ArrowUp, Modifiers::ALT) {
            self.up(ctx);
        }
        if press(Key::ArrowLeft, Modifiers::ALT) {
            self.go_back(ctx);
        }
        if press(Key::ArrowRight, Modifiers::ALT) {
            self.go_forward(ctx);
        }
        if press(Key::Home, Modifiers::ALT) {
            self.go(ctx, self.home.clone(), true);
        }
        if press(Key::F2, Modifiers::NONE) {
            self.start_rename();
        }
        if press(Key::Delete, Modifiers::SHIFT) {
            self.ask_delete();
        }
        if press(Key::Delete, Modifiers::NONE) {
            self.trash_selected(ctx);
        }
        if !self.picking() && press(Key::Z, Modifiers::COMMAND) {
            self.undo_trash(ctx);
        }
        if press(Key::A, Modifiers::COMMAND) {
            self.select_all();
        }
        if press(Key::N, Modifiers::COMMAND | Modifiers::SHIFT) {
            self.new_folder(ctx);
        }
        if press(Key::C, Modifiers::COMMAND | Modifiers::SHIFT) {
            self.copy_path(ctx);
        }
        if press(Key::F4, Modifiers::NONE) {
            self.terminal_here();
        }
        let (cols, line_h) = if self.search.is_none() { (self.table.cols.max(1) as isize, self.table.line_h) } else { (1, self.row_h()) };
        let page = ((self.table.view_h / line_h) as isize - 1).max(1) * cols;
        // Left and Right step through the grid. The list has one column, so they do nothing there.
        let side = if cols > 1 { 1 } else { 0 };
        for (k, step) in [
            (Key::ArrowDown, cols),
            (Key::ArrowUp, -cols),
            (Key::ArrowRight, side),
            (Key::ArrowLeft, -side),
            (Key::PageDown, page),
            (Key::PageUp, -page),
            (Key::Home, isize::MIN / 2),
            (Key::End, isize::MAX / 2),
        ] {
            if step == 0 {
                continue;
            }
            if press(k, Modifiers::NONE) {
                self.move_cursor(step, false);
            }
            if press(k, Modifiers::SHIFT) {
                self.move_cursor(step, true);
            }
        }
    }

    // ---- Overlays ----

    fn theme_popup(&mut self, ctx: &egui::Context, t: &Theme) {
        let anchor = self.theme_button;
        if anchor == Rect::NOTHING {
            return;
        }
        let system = self.system_palette(ctx);
        let detected = self.system_palette.is_some();
        let current = self.settings.theme;
        let mut pick = None;
        let mut crash = self.settings.crash_reports;
        let mut reports = soroi_desktop_report::Rows::default();
        let mut soroi_act = None;
        let mut clean = self.settings.clean_downloads;
        let mut clean_toggled = false;
        let has_downloads = self.downloads().is_some();
        let area = egui::Area::new(Id::unique("theme-menu"))
            .order(Order::Foreground)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(pos2(anchor.right(), anchor.bottom() + 8.0))
            .show(ctx, |ui| {
                parts::float_frame(t).inner_margin(Margin::same(6)).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let p = ui.painter().clone();
                    let (head, _) = ui.allocate_exact_size(vec2(MENU_W, 30.0), Sense::hover());
                    parts::text(&p, head.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, "Theme", W::SemiBold, 13.0, t.text);
                    let note = if detected {
                        format!("{}, from GTK", system.label())
                    } else {
                        format!("{} for {} mode", system.label(), if system.theme().dark { "dark" } else { "light" })
                    };
                    if theme_row(ui, t, &system.theme(), "System", &note, current == Choice::System).clicked() {
                        pick = Some(Choice::System);
                    }
                    let (sep, _) = ui.allocate_exact_size(vec2(MENU_W, 9.0), Sense::hover());
                    p.hline(sep.x_range().shrink(8.0), sep.center().y, Stroke::new(1.0, t.hl_med));
                    for palette in Palette::ALL {
                        let note = if palette.theme().dark { "Dark" } else { "Light" };
                        if theme_row(ui, t, &palette.theme(), palette.label(), note, current == Choice::Fixed(palette)).clicked() {
                            pick = Some(Choice::Fixed(palette));
                        }
                    }
                    // Soroi Files mounts through GVfs, which is Linux only.
                    if cfg!(target_os = "linux") {
                        let (sep, _) = ui.allocate_exact_size(vec2(MENU_W, 9.0), Sense::hover());
                        p.hline(sep.x_range().shrink(8.0), sep.center().y, Stroke::new(1.0, t.hl_med));
                        soroi_act = views::soroi::settings_row(ui, t, &self.net, MENU_W);
                    }
                    let (sep, _) = ui.allocate_exact_size(vec2(MENU_W, 9.0), Sense::hover());
                    p.hline(sep.x_range().shrink(8.0), sep.center().y, Stroke::new(1.0, t.hl_med));
                    if has_downloads {
                        let note = format!("Unchanged items in Downloads go to trash after {} days", trash::OLD_DAYS);
                        clean_toggled = soroi_desktop_report::switch_row(ui, t, &mut clean, "Clean up Downloads folder", &note, MENU_W);
                    }
                    reports = soroi_desktop_report::rows(ui, t, &mut crash, MENU_W);
                });
            });
        if let Some(c) = pick {
            self.change(|s| s.theme = c);
        }
        if reports.toggled {
            self.change(|s| s.crash_reports = crash);
        }
        if clean_toggled {
            // The demo never saves this, so a try there cannot clean the real folder later.
            if self.demo {
                self.settings.clean_downloads = clean;
            } else {
                self.change(|s| s.clean_downloads = clean);
            }
            self.clean_downloads(ctx);
        }
        match soroi_act {
            Some(views::soroi::Act::Connect) => {
                let server = self.settings.files_server.clone();
                if let Err(e) = self.net.sign_in(ctx, &server) {
                    self.toast(false, "Cannot connect to Soroi Files", &e);
                }
            }
            Some(views::soroi::Act::Cancel) => self.net.cancel_sign_in(),
            Some(views::soroi::Act::Disconnect) => {
                self.net.sign_out(ctx);
                self.toast(true, "Disconnected Soroi Files", "This computer forgot its sign-in");
            }
            None => {}
        }
        if reports.report {
            self.bug.open();
            self.theme_menu = false;
        }
        let clicked_outside = ctx.input(|i| i.pointer.any_click())
            && ctx.input(|i| i.pointer.interact_pos()).is_some_and(|pos| !area.response.rect.contains(pos) && !anchor.contains(pos));
        if clicked_outside {
            self.theme_menu = false;
        }
    }

    fn show_confirm(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(c) = &self.confirm else { return };
        let (title, body, action) = match c {
            Confirm::DeleteForever(paths) => {
                let what = if paths.len() == 1 { format!("\u{201c}{}\u{201d}", ops::name_of(&paths[0])) } else { format::count(paths.len(), "item", "items") };
                (format!("Delete {what} for good?"), "This skips the trash. You cannot undo it.".to_string(), "Delete for good")
            }
            Confirm::EmptyTrash => {
                let n = std::fs::read_dir(self.trash.files()).map_or(0, Iterator::count);
                ("Empty the trash?".to_string(), format!("This deletes {} for good. You cannot undo it.", format::count(n, "item", "items")), "Empty trash")
            }
            Confirm::Replace(to) => {
                let (title, body) = pick::replace_text(to, &self.home);
                (title, body, "Replace")
            }
        };
        let icon = if matches!(c, Confirm::Replace(_)) { Icon::Check } else { Icon::Trash };
        let mut run = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        let mut cancel = false;
        let modal = egui::Modal::new(Id::unique("confirm"))
            .backdrop_color(t.shade(110))
            .frame(parts::float_frame(t).fill(t.surface).corner_radius(12).inner_margin(Margin::same(20)).shadow(t.shadow()))
            .show(ctx, |ui| {
                ui.set_width(theme::layout::dialog_width(ctx, 420.0));
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.label(egui::RichText::new(title).font(theme::font(W::SemiBold, 16.0)).color(t.text));
                ui.label(egui::RichText::new(body).font(theme::font(W::Regular, 13.0)).color(t.subtle));
                ui.add_space(12.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if parts::button(ui, t, action, Btn::Danger, Some(icon), Some("Enter")).clicked() {
                        run = true;
                    }
                    if parts::button(ui, t, "Cancel", Btn::Ghost, None, Some("Esc")).clicked() {
                        cancel = true;
                    }
                });
            });
        if modal.should_close() {
            cancel = true;
        }
        if run {
            match self.confirm.take() {
                Some(Confirm::DeleteForever(paths)) => {
                    self.select_after = self.next_after_selection().into_iter().collect();
                    self.start_job(ctx, JobKind::Delete, paths, false);
                }
                Some(Confirm::EmptyTrash) => {
                    match self.trash.empty() {
                        Ok(n) => self.toast(true, "Emptied the trash", &format!("Deleted {}", format::count(n, "item", "items"))),
                        Err(e) => self.toast(false, "Cannot empty the trash", &e),
                    }
                    self.reload(ctx);
                }
                Some(Confirm::Replace(to)) => self.pick_done(ctx, &[to]),
                None => {}
            }
        } else if cancel {
            self.confirm = None;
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
        if age < 0.12 || age > life - 0.3 {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        let enter = 1.0 - (1.0 - (age / 0.12).clamp(0.0, 1.0)).powi(3);
        let alpha = ((life - age) / 0.3).clamp(0.0, 1.0) * enter;
        let lift = 8.0 * (1.0 - enter);
        egui::Area::new(Id::unique("toast"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0 + lift))
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_opacity(alpha);
                ui.set_max_width(ctx.content_rect().width() - 24.0);
                parts::float_frame(t).inner_margin(Margin { left: 14, right: 16, top: 10, bottom: 10 }).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let p = ui.painter().clone();
                        let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                        let (ic, c) = if toast.ok { (Icon::Check, t.foam) } else { (Icon::X, t.love) };
                        parts::icon(&p, r.center(), ic, 15.0, c);
                        ui.label(egui::RichText::new(&toast.title).font(theme::font(W::SemiBold, 13.0)).color(t.text));
                        if !toast.detail.is_empty() {
                            ui.add(egui::Label::new(egui::RichText::new(&toast.detail).font(theme::font(W::Medium, 12.0)).color(t.subtle)).truncate());
                        }
                    });
                });
            });
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        let found = match (&self.search, &self.engine) {
            (Some(s), Some(e)) => e.ready() && s.shown_for == s.seq && s.answer.is_none_or(|a| a.reading.is_none_or(|r| r.over)),
            _ => true,
        };
        let ready = found && !self.listing.loading && !matches!(self.preview.current, Some(crate::preview::Preview::Loading));
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        if ready {
            shot.frames += 1;
        }
        if !shot.requested && shot.frames >= 8 {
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
}

impl eframe::App for App {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.net.finish_sign_out();
        // A running archive job would leave its hidden work folder. Stop it and wait a moment for its clean-up.
        if let Some(job) = self.job.as_ref().filter(|j| j.stoppable()) {
            job.stop.store(true, std::sync::atomic::Ordering::Relaxed);
            let until = Instant::now() + Duration::from_secs(3);
            while let Some(left) = until.checked_duration_since(Instant::now()) {
                match job.rx.recv_timeout(left) {
                    Ok(JobMsg::Done(_)) | Err(_) => break,
                    Ok(_) => {}
                }
            }
        }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        let in_path = ctx.memory(|m| m.has_focus(Id::unique(PATH_ID)));
        self.paste_key.watch(&raw_input.events, ctx.input(|i| i.modifiers.command));
        raw_input.events.retain(|e| match e {
            Event::Key { key: Key::Tab, pressed, modifiers, .. } if modifiers.is_none() => {
                if *pressed && in_path {
                    self.path_tab = true;
                } else if *pressed {
                    self.tab_pressed = true;
                }
                false
            }
            _ => true,
        });
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let t = self.palette(&ctx).theme();
        if self.applied != Some(t) {
            let v = t.visuals();
            ctx.set_visuals_of(egui::Theme::Dark, v.clone());
            ctx.set_visuals_of(egui::Theme::Light, v);
            self.applied = Some(t);
        }
        crate::theme::window::title_bar(ui, &t, "Burrow");
        self.poll(&ctx);
        self.keys(&ctx);

        let narrow = ui.available_width() < views::NARROW;
        Frame::NONE.fill(t.base).inner_margin(if narrow { Margin::same(12) } else { Margin { left: 20, right: 20, top: 16, bottom: 18 } }).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            views::show(ui, &t, self, narrow);
        });
        if self.theme_menu {
            self.theme_popup(&ctx, &t);
        }
        self.bug.show(&ctx, &t);
        self.show_confirm(&ctx, &t);
        views::connect::show(&ctx, &t, self);
        views::password::show(&ctx, &t, self);
        self.show_toast(&ctx, &t);
        self.screenshot(&ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
}

/// Sees Ctrl+V with no text and no image on the clipboard. egui sends no event for it, only the release of V.
#[derive(Default)]
struct PasteKey {
    down: bool,
    ctrl: Option<Instant>,
    fired: bool,
}

impl PasteKey {
    fn watch(&mut self, events: &[Event], ctrl: bool) {
        if ctrl {
            self.ctrl = Some(Instant::now());
        }
        for e in events {
            match e {
                Event::Paste(_) | Event::PasteImage(_) => self.down = true,
                Event::Key { key: Key::V, pressed: true, .. } => self.down = true,
                Event::Key { key: Key::V, pressed: false, modifiers, .. } => {
                    let seen = std::mem::take(&mut self.down);
                    let ctrl = modifiers.command || self.ctrl.is_some_and(|t| t.elapsed() < Duration::from_secs(1));
                    self.fired |= !seen && ctrl;
                }
                _ => {}
            }
        }
    }
}

/// The clipboard without a helper: the pixels of a single image, or the paths as text.
fn copy_fallback(ctx: &egui::Context, paths: &[PathBuf], cut: bool, text: &str) {
    let image = match paths {
        [one] if !cut && clipboard::image_mime(one).is_some() => std::fs::read(one).ok().and_then(|b| clipboard::decode(&b)),
        _ => None,
    };
    match image {
        Some(img) => {
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            ctx.copy_image(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()));
        }
        None => ctx.copy_text(text.to_string()),
    }
}

/// The palette when the desktop names no known theme: Rosé Pine in dark mode, Dawn in light mode.
fn fallback(ctx: &egui::Context) -> Palette {
    match ctx.system_theme() {
        Some(egui::Theme::Light) => Palette::RosePineDawn,
        _ => Palette::RosePine,
    }
}

fn theme_row(ui: &mut Ui, t: &Theme, swatch: &Theme, label: &str, note: &str, on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(MENU_W, 40.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    if on {
        p.rect_filled(rect, CornerRadius::same(6), Theme::tint(t.iris, 0.12));
    } else if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(6), t.hl_med.gamma_multiply(0.7));
    }
    let chip = Rect::from_min_size(pos2(rect.min.x + 10.0, rect.center().y - 11.0), vec2(40.0, 22.0));
    p.rect(chip, CornerRadius::same(6), swatch.base, Stroke::new(1.0, t.hl_med), StrokeKind::Inside);
    for (i, c) in [swatch.iris, swatch.foam, swatch.love].into_iter().enumerate() {
        p.circle_filled(pos2(chip.min.x + 10.0 + i as f32 * 10.0, chip.center().y), 3.5, c);
    }
    let x = chip.max.x + 12.0;
    let name_c = if on { t.iris } else { t.text };
    let r = parts::text(p, pos2(x, rect.center().y), Align2::LEFT_CENTER, label, W::SemiBold, 13.0, name_c);
    parts::text(p, pos2(r.max.x + 8.0, rect.center().y + 0.5), Align2::LEFT_CENTER, note, W::Medium, 11.0, t.muted);
    if on {
        parts::icon(p, pos2(rect.max.x - 16.0, rect.center().y), Icon::Check, 14.0, t.iris);
    }
    resp
}

fn save_png(path: &Path, img: &ColorImage) -> Result<(), String> {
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
