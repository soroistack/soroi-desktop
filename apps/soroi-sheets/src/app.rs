use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage, Event, Id, Key, Modifiers, Ui, Vec2, ViewportCommand};

use crate::account::Account;
use crate::api::{Api, ApiError};
use crate::files::{self, Picked};
use crate::formats::{self, Format};
use crate::formula::Cell;
use crate::formula::address::{Area, key, parse_cell_name};
use crate::formula::refs::Axis;
use crate::formula::values::{Value, display};
use crate::model::{Change, Workbook};
use crate::sel::{self, Pos, Selection};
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
    pub select: Option<String>,
    pub book: Option<String>,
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
                "--book" => o.book = Some(value()?),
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Started with a key press: arrows end the edit.
    Type,
    /// Started with Enter, F2 or a double click: arrows move the text cursor.
    Edit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Cell,
    Bar,
}

pub struct EditState {
    pub text: String,
    pub mode: Mode,
    pub source: Source,
    /// Focus goes to the editor on the next frame, with the text cursor at the end.
    pub fresh: bool,
    /// The reference added by the last click, drag or arrow key. The next one replaces or extends it.
    pub picked: Option<sel::Picked>,
}

impl EditState {
    pub fn pick_at(&self) -> Option<usize> {
        sel::pick_at(&self.text, self.picked)
    }
}

struct UndoStep {
    tab_id: String,
    before: Vec<Change>,
    after: Vec<Change>,
}

struct Copied {
    text: String,
    origin: Pos,
    cells: Vec<Vec<Option<Cell>>>,
}

#[derive(Clone, Copy)]
pub struct Resize {
    pub col: u32,
    pub start_x: f32,
    pub start_w: f32,
    pub width: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Drag {
    /// A click that picked a reference into the formula being edited.
    Pick,
    Cells,
    Rows,
    Cols,
}

/// Where the person is in the open workbook.
pub struct SheetView {
    pub id: String,
    pub tab: usize,
    pub sel: Selection,
    pub edit: Option<EditState>,
    /// The grid's scroll offset after the last frame, and a new one to set.
    pub scroll: Vec2,
    pub set_scroll: Option<Vec2>,
    pub viewport: Vec2,
    /// Scroll the focused cell into view on the next frame.
    pub follow: bool,
    pub resize: Option<Resize>,
    pub drag: Option<Drag>,
    pub values: HashMap<u64, Value>,
    values_for: Option<(usize, u64, u64)>,
    pub title: String,
    pub renaming: Option<(usize, String)>,
    undo: Vec<UndoStep>,
    redo: Vec<UndoStep>,
    copied: Option<Copied>,
}

impl SheetView {
    fn new(wb: &Workbook) -> SheetView {
        SheetView {
            id: wb.id.clone(),
            tab: 0,
            sel: Selection::at((0, 0)),
            edit: None,
            scroll: Vec2::ZERO,
            set_scroll: Some(Vec2::ZERO),
            viewport: Vec2::new(800.0, 600.0),
            follow: false,
            resize: None,
            drag: None,
            values: HashMap::new(),
            values_for: None,
            title: wb.title.clone(),
            renaming: None,
            undo: Vec::new(),
            redo: Vec::new(),
            copied: None,
        }
    }

    pub fn area(&self) -> Area {
        self.sel.area()
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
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

/// The server's answer to turning a sheet's public link on or off.
struct Shared {
    book: String,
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

pub const CELL_EDIT: &str = "sheets-cell-edit";
pub const BAR_EDIT: &str = "sheets-bar-edit";
const SAVE_AFTER: Duration = Duration::from_millis(400);
const SYNC_AFTER_EDIT: Duration = Duration::from_secs(3);

pub struct App {
    pub books: Vec<Workbook>,
    store: Store,
    pub view: Option<SheetView>,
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
    picked_tx: Sender<Picked>,
    picked_rx: Receiver<Picked>,
    toast: Option<Toast>,
    shot: Option<Shot>,
    shared_tx: Sender<Shared>,
    shared_rx: Receiver<Shared>,
    pub sharing: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        // Screenshots start from the defaults, so they never show this machine's saved choices.
        let mut settings = if opts.screenshot.is_some() { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let demo = opts.demo;
        let store = Store::new(if demo { None } else { crate::store::default_dir() });
        let books = if demo { crate::demo::books() } else { store.load_all() };
        let account = if demo { None } else { Account::load() };
        let (tx, rx) = mpsc::channel();
        let (picked_tx, picked_rx) = mpsc::channel();
        let (shared_tx, shared_rx) = mpsc::channel();
        let mut app = App {
            books,
            store,
            view: None,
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
            picked_tx,
            picked_rx,
            toast: None,
            shared_tx,
            shared_rx,
            sharing: false,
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
            let wanted = opts.book.as_deref().and_then(|b| app.books.iter().find(|w| w.title == b || w.id == b));
            // Opens on the newest sheet, ready to type. A first start gets an empty sheet, unless
            // sync will bring the sheets from Soroi.
            if let Some(id) = wanted.or(app.books.first()).map(|w| w.id.clone()) {
                app.open(&id);
            } else if app.account.is_none() {
                app.new_book();
            }
        }
        if let (Some(v), Some(s)) = (&mut app.view, &opts.select) {
            let mut parts = s.split(':');
            if let Some(a) = parts.next().and_then(parse_cell_name) {
                let f = parts.next().and_then(parse_cell_name).unwrap_or(a);
                v.sel = Selection { anchor: a, focus: f };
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

    // ---- Workbooks ----

    pub fn book_index(&self) -> Option<usize> {
        let id = &self.view.as_ref()?.id;
        self.books.iter().position(|b| &b.id == id)
    }

    pub fn book(&self) -> Option<&Workbook> {
        self.book_index().map(|i| &self.books[i])
    }

    fn changed(&mut self, id: &str) {
        self.unsaved.insert(id.to_string());
        self.last_change = Some(Instant::now());
    }

    pub fn open(&mut self, id: &str) {
        self.commit(None);
        if let Some(wb) = self.books.iter().find(|b| b.id == id) {
            self.view = Some(SheetView::new(wb));
        }
    }

    pub fn close(&mut self) {
        self.commit(None);
        if let Some(v) = &self.view
            && let Some(i) = self.book_index()
        {
            let title = v.title.clone();
            self.books[i].rename(&title);
            let id = self.books[i].id.clone();
            self.changed(&id);
        }
        self.view = None;
    }

    pub fn new_book(&mut self) {
        let wb = Workbook::new(crate::model::DEFAULT_TITLE);
        let id = wb.id.clone();
        self.books.insert(0, wb);
        self.changed(&id);
        self.open(&id);
    }

    /// Opens an .xlsx, .ods, .csv or .tsv file as a new sheet.
    pub fn import_file(&mut self, path: &Path) {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) => {
                self.toast(false, format!("Cannot open {}: {e}", path.display()));
                return;
            }
        };
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Imported".into());
        let wb = match formats::import(&name, &bytes, Format::of_path(path)) {
            Ok(wb) => wb,
            Err(e) => {
                self.toast(false, format!("Cannot open {}: {e}", path.display()));
                return;
            }
        };
        let id = wb.id.clone();
        self.books.insert(0, wb);
        self.changed(&id);
        self.open(&id);
    }

    pub fn delete_book(&mut self, id: &str) {
        if let Some(i) = self.books.iter().position(|b| b.id == id) {
            let wb = self.books.remove(i);
            self.unsaved.remove(id);
            self.store.remove(&wb);
            self.sync_soon();
        }
        self.confirm_delete = None;
    }

    pub fn pick_file(&self, ctx: &egui::Context) {
        files::open(self.picked_tx.clone(), ctx.clone());
    }

    /// Asks where to save the open sheet as `format`. CSV and TSV save the open tab only.
    pub fn export(&self, ctx: &egui::Context, format: Format) {
        let (Some(v), Some(wb)) = (&self.view, self.book()) else { return };
        let one_tab = matches!(format, Format::Csv | Format::Tsv) && wb.tabs.len() > 1;
        let stem = if one_tab { format!("{} - {}", wb.title, wb.tabs[v.tab].name) } else { wb.title.clone() };
        let name = format!("{}.{}", stem.replace(['/', '\\'], "-"), format.ext());
        files::save(name, formats::export(wb, v.tab, format), self.picked_tx.clone(), ctx.clone());
    }

    pub fn copy_csv(&mut self, ctx: &egui::Context) {
        let (Some(v), Some(wb)) = (&self.view, self.book()) else { return };
        ctx.copy_text(wb.to_csv(v.tab));
        self.toast(true, "Tab copied as CSV");
    }

    /// The file of a sheet, saved first so it exists and holds the latest edits.
    fn book_file(&mut self, id: &str) -> Option<PathBuf> {
        self.save_due(true);
        let path = self.store.path_of(id).filter(|p| p.exists());
        if path.is_none() {
            self.toast(false, "This sheet has no file on this computer.");
        }
        path
    }

    pub fn copy_path(&mut self, ctx: &egui::Context) {
        let Some(id) = self.book().map(|b| b.id.clone()) else { return };
        let Some(path) = self.book_file(&id) else { return };
        ctx.copy_text(path.display().to_string());
        self.toast(true, "File path copied");
    }

    pub fn reveal_file(&mut self) {
        if let Some(id) = self.book().map(|b| b.id.clone()) {
            self.reveal_book(&id);
        }
    }

    pub fn reveal_book(&mut self, id: &str) {
        let Some(path) = self.book_file(id) else { return };
        if let Err(e) = files::reveal(&path) {
            self.toast(false, e);
        }
    }

    // ---- Cells ----

    pub fn cell_input(&self, row: u32, col: u32) -> String {
        let (Some(v), Some(wb)) = (&self.view, self.book()) else { return String::new() };
        wb.tabs[v.tab].cell(row, col).map(|c| c.input.clone()).unwrap_or_default()
    }

    fn cell_at(&self, pos: Pos) -> Option<Cell> {
        let (v, wb) = (self.view.as_ref()?, self.book()?);
        wb.tabs[v.tab].cell(pos.0, pos.1).cloned()
    }

    /// Writes cells of the shown tab with an undo step.
    pub fn write(&mut self, changes: &[Change]) {
        let Some(i) = self.book_index() else { return };
        let Some(v) = &mut self.view else { return };
        let before = self.books[i].set_cells(v.tab, changes);
        if before.is_empty() {
            return;
        }
        let tab_id = self.books[i].tabs[v.tab].id.clone();
        v.undo.push(UndoStep { tab_id, before, after: changes.to_vec() });
        if v.undo.len() > 200 {
            v.undo.remove(0);
        }
        v.redo.clear();
        let id = self.books[i].id.clone();
        self.changed(&id);
    }

    fn write_and_select(&mut self, changes: Vec<Change>) {
        if let (Some(first), Some(last)) = (changes.first(), changes.last())
            && changes.len() > 1
            && let Some(v) = &mut self.view
        {
            v.sel = Selection { anchor: (first.row, first.col), focus: (last.row, last.col) };
        }
        self.write(&changes);
    }

    pub fn undo(&mut self, redo: bool) {
        let Some(i) = self.book_index() else { return };
        let Some(v) = &mut self.view else { return };
        let Some(step) = (if redo { v.redo.pop() } else { v.undo.pop() }) else { return };
        let Some(tab) = self.books[i].tab_index(&step.tab_id) else { return };
        let apply = if redo { &step.after } else { &step.before };
        self.books[i].set_cells(tab, apply);
        v.tab = tab;
        if let Some(first) = apply.first() {
            v.sel = Selection::at((first.row, first.col));
            v.follow = true;
        }
        if redo { v.undo.push(step) } else { v.redo.push(step) }
        let id = self.books[i].id.clone();
        self.changed(&id);
    }

    pub fn select(&mut self, pos: Pos, extend: bool) {
        let Some(v) = &mut self.view else { return };
        let pos = sel::clamp(i64::from(pos.0), i64::from(pos.1));
        v.sel = if extend { Selection { anchor: v.sel.anchor, focus: pos } } else { Selection::at(pos) };
        v.follow = true;
    }

    pub fn start_edit(&mut self, mode: Mode, text: Option<String>, source: Source) {
        let Some(v) = &self.view else { return };
        let a = v.sel.anchor;
        let text = text.unwrap_or_else(|| self.cell_input(a.0, a.1));
        if let Some(v) = &mut self.view {
            v.edit = Some(EditState { text, mode, source, fresh: true, picked: None });
            v.follow = true;
        }
    }

    /// Ends the edit, writes the cell when its text changed, and moves the active cell.
    pub fn commit(&mut self, mv: Option<(i64, i64)>) {
        let Some(v) = &mut self.view else { return };
        if let Some(e) = v.edit.take() {
            let a = v.sel.anchor;
            let old = self.cell_at(a).unwrap_or_default();
            if old.input != e.text {
                self.write(&[Change { row: a.0, col: a.1, cell: old.with_input(e.text) }]);
            }
        }
        if let Some((dr, dc)) = mv
            && let Some(v) = &self.view
        {
            let a = v.sel.anchor;
            self.select(sel::clamp(i64::from(a.0) + dr, i64::from(a.1) + dc), false);
        }
    }

    pub fn cancel_edit(&mut self) {
        if let Some(v) = &mut self.view {
            v.edit = None;
        }
    }

    /// While a formula is typed, a click on a cell adds its address.
    /// While a formula is typed, a click on another cell adds its address. A drag or Shift makes a range.
    pub fn pick_ref(&mut self, pos: Pos, extend: bool) -> bool {
        let Some(v) = self.view.as_mut() else { return false };
        let anchor = v.sel.anchor;
        let Some(e) = v.edit.as_mut() else { return false };
        if !extend && pos == anchor {
            return false;
        }
        let Some((text, picked)) = sel::pick_cell(&e.text, e.picked, pos, extend) else { return false };
        e.text = text;
        e.picked = Some(picked);
        true
    }

    pub fn clear_area(&mut self) {
        let Some(v) = &self.view else { return };
        let changes: Vec<Change> = sel::cells_in(v.area())
            .filter_map(|p| self.cell_at(p).filter(|c| !c.input.is_empty()).map(|c| (p, c)))
            .map(|(p, c)| Change { row: p.0, col: p.1, cell: c.with_input("") })
            .collect();
        self.write(&changes);
    }

    /// The cells a format change touches. Whole rows or columns: only the cells that exist.
    fn format_targets(&self) -> Vec<Pos> {
        let Some(v) = &self.view else { return Vec::new() };
        let area = v.area();
        if (area.bottom - area.top + 1) as u64 * (area.right - area.left + 1) as u64 > 20_000 {
            self.book().map_or(Vec::new(), |wb| {
                wb.tabs[v.tab].cells.keys().map(|&k| (crate::formula::address::key_row(k), crate::formula::address::key_col(k))).filter(|&(r, c)| area.contains(r, c)).collect()
            })
        } else {
            sel::cells_in(area).collect()
        }
    }

    /// Changes the look of the selected cells and keeps their text.
    pub fn set_format(&mut self, change: impl Fn(&mut Cell)) {
        let changes: Vec<Change> = self
            .format_targets()
            .into_iter()
            .map(|p| {
                let mut cell = self.cell_at(p).unwrap_or_default();
                change(&mut cell);
                Change { row: p.0, col: p.1, cell }
            })
            .collect();
        self.write(&changes);
    }

    /// Turns bold or italic on for all selected cells, or off when all have it.
    pub fn toggle(&mut self, flag: fn(&mut Cell) -> &mut bool) {
        let on = !self.format_targets().into_iter().all(|p| self.cell_at(p).is_some_and(|mut c| *flag(&mut c)));
        self.set_format(|c| *flag(c) = on);
    }

    pub fn toggle_bold(&mut self) {
        self.toggle(|c| &mut c.bold);
    }

    pub fn toggle_italic(&mut self) {
        self.toggle(|c| &mut c.italic);
    }

    pub fn clear_format(&mut self) {
        self.set_format(|c| *c = Cell::text(c.input.clone()));
    }

    /// The look of the active cell, for the toolbar.
    pub fn active_format(&self) -> Cell {
        self.view.as_ref().and_then(|v| self.cell_at(v.sel.anchor)).unwrap_or_default()
    }

    pub fn fill(&mut self, down: bool) {
        let Some(v) = &self.view else { return };
        let changes = sel::fill(v.area(), down, |p| self.cell_at(p));
        self.write_and_select(changes);
    }

    fn copy_area(&mut self) -> Option<String> {
        let v = self.view.as_ref()?;
        let area = v.area();
        if (area.bottom - area.top + 1) as u64 * (area.right - area.left + 1) as u64 > 200_000 {
            return None;
        }
        let mut cells = Vec::new();
        let mut shown = Vec::new();
        for r in area.top..=area.bottom {
            let mut line = Vec::new();
            let mut text = Vec::new();
            for c in area.left..=area.right {
                line.push(self.cell_at((r, c)));
                text.push(v.values.get(&key(r, c)).map(display).unwrap_or_default());
            }
            cells.push(line);
            shown.push(text);
        }
        // Other apps get the shown values. A paste back into Sheets uses the formulas.
        let text = crate::csv::write(&shown, '\t');
        let origin = (area.top, area.left);
        if let Some(v) = &mut self.view {
            v.copied = Some(Copied { text: text.clone(), origin, cells });
        }
        Some(text)
    }

    fn paste(&mut self, text: &str) {
        let Some(v) = &self.view else { return };
        let own = v.copied.as_ref().filter(|c| c.text.trim_end() == text.trim_end());
        let (rows, origin) = match own {
            Some(c) => (c.cells.clone(), Some(c.origin)),
            None => (
                crate::csv::parse(text, '\t')
                    .into_iter()
                    .map(|l| l.into_iter().map(|input| Some(Cell::text(input))).collect())
                    .collect(),
                None,
            ),
        };
        let changes = sel::paste(v.area(), &rows, origin);
        if changes.len() <= 100_000 {
            self.write_and_select(changes);
        }
    }

    // ---- Structure: these clear undo, like the web app ----

    fn structural(&mut self, f: impl FnOnce(&mut Workbook, &mut SheetView)) {
        self.commit(None);
        let Some(i) = self.book_index() else { return };
        let Some(v) = &mut self.view else { return };
        f(&mut self.books[i], v);
        v.undo.clear();
        v.redo.clear();
        v.copied = None;
        let id = self.books[i].id.clone();
        self.changed(&id);
    }

    pub fn edit_lines(&mut self, axis: Axis, insert: bool) {
        self.structural(|wb, v| {
            let a = v.area();
            let (at, n) = match axis {
                Axis::Row => (a.top, i64::from(a.bottom - a.top + 1)),
                Axis::Col => (a.left, i64::from(a.right - a.left + 1)),
            };
            wb.edit_lines(v.tab, axis, at, if insert { n } else { -n.min(1000) });
        });
    }

    pub fn show_tab(&mut self, tab: usize) {
        self.commit(None);
        if let Some(v) = &mut self.view {
            v.tab = tab;
            v.sel = Selection::at((0, 0));
            v.set_scroll = Some(Vec2::ZERO);
        }
    }

    pub fn add_tab(&mut self) {
        let mut added = None;
        self.structural(|wb, _| added = wb.add_tab());
        match added {
            Some(t) => self.show_tab(t),
            None => self.toast(false, "A sheet has at most 50 tabs."),
        }
    }

    pub fn rename_tab(&mut self, tab: usize, name: &str) {
        let mut result = Ok(String::new());
        self.structural(|wb, _| result = wb.rename_tab(tab, name));
        if let Err(e) = result {
            self.toast(false, e);
        }
    }

    pub fn delete_tab(&mut self, tab: usize) {
        self.structural(|wb, v| {
            if wb.delete_tab(tab) {
                v.tab = v.tab.min(wb.tabs.len() - 1);
            }
        });
    }

    pub fn move_tab(&mut self, tab: usize, to: usize) {
        self.structural(|wb, v| {
            let id = wb.tabs[v.tab].id.clone();
            wb.move_tab(tab, to);
            v.tab = wb.tab_index(&id).unwrap_or(0);
        });
    }

    pub fn set_width(&mut self, col: u32, width: f32) {
        let Some(i) = self.book_index() else { return };
        let Some(v) = &self.view else { return };
        self.books[i].set_width(v.tab, col, width);
        let id = self.books[i].id.clone();
        self.changed(&id);
    }

    pub fn rename_book(&mut self) {
        let Some(i) = self.book_index() else { return };
        let Some(v) = &mut self.view else { return };
        self.books[i].rename(&v.title);
        v.title = self.books[i].title.clone();
        let id = self.books[i].id.clone();
        self.changed(&id);
    }

    fn refresh_values(&mut self) {
        let Some(i) = self.book_index() else { return };
        let Some(v) = &mut self.view else { return };
        let wb = &self.books[i];
        v.tab = v.tab.min(wb.tabs.len() - 1);
        let k = (v.tab, wb.rev, wb.updated);
        if v.values_for != Some(k) {
            v.values = wb.values(v.tab);
            v.values_for = Some(k);
        }
    }

    // ---- Keys ----

    fn keys(&mut self, ctx: &egui::Context) {
        if self.bug.is_open() {
            return;
        }
        if self.settings_open || self.view.is_none() {
            if self.view.is_none() && !self.settings_open {
                let new = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::N));
                if new {
                    self.new_book();
                }
                if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::O)) {
                    self.pick_file(ctx);
                }
            }
            return;
        }
        let editing = self.view.as_ref().is_some_and(|v| v.edit.is_some());
        let typing_elsewhere = ctx.memory(|m| m.focused().is_some());
        let renaming = self.view.as_ref().is_some_and(|v| v.renaming.is_some());
        if (editing || !(typing_elsewhere || renaming)) && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::T)) {
            if editing {
                self.commit(None);
            }
            self.add_tab();
            return;
        }
        if editing {
            self.edit_keys(ctx);
            return;
        }
        if typing_elsewhere || renaming {
            return;
        }
        let events = ctx.input(|i| i.events.clone());
        for ev in events {
            match ev {
                Event::Copy => {
                    if let Some(t) = self.copy_area() {
                        ctx.copy_text(t);
                    }
                }
                Event::Cut => {
                    if let Some(t) = self.copy_area() {
                        ctx.copy_text(t);
                        self.clear_area();
                    }
                }
                Event::Paste(text) => self.paste(&text),
                Event::Text(t) if !t.chars().all(char::is_control) => {
                    let cmd = ctx.input(|i| i.modifiers.command || i.modifiers.ctrl);
                    if !cmd {
                        self.start_edit(Mode::Type, Some(t), Source::Cell);
                        return;
                    }
                }
                _ => {}
            }
        }
        self.grid_keys(ctx);
    }

    fn grid_keys(&mut self, ctx: &egui::Context) {
        let press = |k: Key, m: Modifiers| press_exact(ctx, k, m);
        let Some(v) = &self.view else { return };
        let (anchor, focus) = (v.sel.anchor, v.sel.focus);
        let arrows = [(Key::ArrowUp, -1, 0), (Key::ArrowDown, 1, 0), (Key::ArrowLeft, 0, -1), (Key::ArrowRight, 0, 1)];
        for (k, dr, dc) in arrows {
            for (m, extend, jump) in [
                (Modifiers::NONE, false, false),
                (Modifiers::SHIFT, true, false),
                (Modifiers::COMMAND, false, true),
                (Modifiers::COMMAND | Modifiers::SHIFT, true, true),
            ] {
                if press(k, m) {
                    let from = if extend { focus } else { anchor };
                    let to = if jump {
                        let (lr, lc) = self.book().map_or((0, 0), |wb| wb.tabs[v.tab].extent());
                        let tab = v.tab;
                        let has = |p: Pos| self.book().is_some_and(|wb| wb.tabs[tab].cells.contains_key(&key(p.0, p.1)));
                        sel::jump(from, dr, dc, has, (lr.max(from.0), lc.max(from.1)))
                    } else {
                        sel::clamp(i64::from(from.0) + dr, i64::from(from.1) + dc)
                    };
                    self.select(to, extend);
                    return;
                }
            }
        }
        if press(Key::B, Modifiers::COMMAND) {
            self.toggle_bold();
        } else if press(Key::I, Modifiers::COMMAND) {
            self.toggle_italic();
        } else if press(Key::Z, Modifiers::COMMAND | Modifiers::SHIFT) || press(Key::Y, Modifiers::COMMAND) {
            self.undo(true);
        } else if press(Key::Z, Modifiers::COMMAND) {
            self.undo(false);
        } else if press(Key::D, Modifiers::COMMAND) {
            self.fill(true);
        } else if press(Key::R, Modifiers::COMMAND) {
            self.fill(false);
        } else if press(Key::A, Modifiers::COMMAND) {
            let last = self.book().map_or((0, 0), |wb| wb.tabs[v.tab].extent());
            if let Some(v) = &mut self.view {
                v.sel = Selection { anchor: (0, 0), focus: last };
            }
        } else if press(Key::Home, Modifiers::COMMAND) {
            self.select((0, 0), false);
        } else if press(Key::Enter, Modifiers::NONE) || press(Key::F2, Modifiers::NONE) {
            self.start_edit(Mode::Edit, None, Source::Cell);
        } else if press(Key::Tab, Modifiers::NONE) {
            self.select((anchor.0, anchor.1 + 1), false);
        } else if press(Key::Tab, Modifiers::SHIFT) {
            self.select((anchor.0, anchor.1.saturating_sub(1)), false);
        } else if press(Key::Delete, Modifiers::NONE) || press(Key::Backspace, Modifiers::NONE) {
            self.clear_area();
        } else if press(Key::Escape, Modifiers::NONE) {
            self.select(anchor, false);
        } else if press(Key::Home, Modifiers::NONE) {
            self.select((anchor.0, 0), false);
        } else if press(Key::Home, Modifiers::SHIFT) {
            self.select((focus.0, 0), true);
        } else if press(Key::PageDown, Modifiers::NONE) {
            self.select((anchor.0 + 20, anchor.1), false);
        } else if press(Key::PageUp, Modifiers::NONE) {
            self.select((anchor.0.saturating_sub(20), anchor.1), false);
        }
    }

    fn edit_keys(&mut self, ctx: &egui::Context) {
        let press = |k: Key, m: Modifiers| press_exact(ctx, k, m);
        let Some(e) = self.view.as_ref().and_then(|v| v.edit.as_ref()) else { return };
        let typing = e.mode == Mode::Type && e.source == Source::Cell;
        let arrows_commit = typing && !e.text.starts_with('=');
        // Where a formula has room for a reference, arrows point at cells. Shift makes a range.
        let arrows_pick = typing && e.pick_at().is_some();
        let live = sel::live_pick(&e.text, e.picked);
        let from = live.map_or(self.view.as_ref().map_or((0, 0), |v| v.sel.anchor), |p| p.focus);
        if press(Key::Enter, Modifiers::NONE) {
            self.finish(ctx, Some((1, 0)));
        } else if press(Key::Enter, Modifiers::SHIFT) {
            self.finish(ctx, Some((-1, 0)));
        } else if press(Key::Tab, Modifiers::NONE) {
            self.finish(ctx, Some((0, 1)));
        } else if press(Key::Tab, Modifiers::SHIFT) {
            self.finish(ctx, Some((0, -1)));
        } else if press(Key::Escape, Modifiers::NONE) {
            self.cancel_edit();
            surrender(ctx);
        } else if arrows_pick {
            for (k, dr, dc) in [(Key::ArrowUp, -1, 0), (Key::ArrowDown, 1, 0), (Key::ArrowLeft, 0, -1), (Key::ArrowRight, 0, 1)] {
                for (m, extend) in [(Modifiers::NONE, false), (Modifiers::SHIFT, live.is_some())] {
                    if press(k, m) {
                        let pos = sel::clamp(i64::from(from.0) + dr, i64::from(from.1) + dc);
                        if let Some(e) = self.view.as_mut().and_then(|v| v.edit.as_mut())
                            && let Some((text, picked)) = sel::pick_cell(&e.text, e.picked, pos, extend)
                        {
                            e.text = text;
                            e.picked = Some(picked);
                            e.fresh = true;
                        }
                        return;
                    }
                }
            }
        } else if arrows_commit {
            for (k, dr, dc) in [(Key::ArrowUp, -1, 0), (Key::ArrowDown, 1, 0), (Key::ArrowLeft, 0, -1), (Key::ArrowRight, 0, 1)] {
                if press(k, Modifiers::NONE) {
                    self.finish(ctx, Some((dr, dc)));
                    return;
                }
            }
        }
    }

    pub fn finish(&mut self, ctx: &egui::Context, mv: Option<(i64, i64)>) {
        self.commit(mv);
        surrender(ctx);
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
            if let Some(wb) = self.books.iter().find(|b| b.id == id)
                && let Err(e) = self.store.save(wb)
            {
                self.toast(false, e);
            }
        }
    }

    /// Turns the open sheet's public link on (and copies it) or off. Needs a Soroi connection and a
    /// sheet the server already has.
    pub fn share(&mut self, ctx: &egui::Context, on: bool) {
        let Some(account) = &self.account else {
            self.toast(false, "Connect to Soroi in Settings to share a sheet.");
            return;
        };
        let Some(wb) = self.book() else { return };
        if wb.sync.base.is_none() {
            self.sync_now();
            self.toast(false, "The sheet is not on Soroi yet. Try again after the sync.");
            return;
        }
        let api = Api::new(&account.server, &account.token);
        let (book, tx, ctx) = (wb.id.clone(), self.shared_tx.clone(), ctx.clone());
        self.sharing = true;
        std::thread::spawn(move || {
            let result = api.set_shared(&book, on).map_err(|e| e.to_string());
            let _ = tx.send(Shared { book, result });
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
        if let Some(wb) = self.books.iter_mut().find(|b| b.id == done.book) {
            wb.share_id = share_id.clone();
            self.unsaved.insert(done.book);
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
            && self.books.iter().any(|b| b.sync.dirty)
            && link.last.is_none_or(|l| self.last_change.is_some_and(|c| l < c + SYNC_AFTER_EDIT));
        let due = link.last.is_none_or(|l| l.elapsed() >= sync::EVERY) || edited;
        let editing = self.view.as_ref().is_some_and(|v| v.edit.is_some());
        if !link.busy && due && !editing {
            link.busy = true;
            link.last = Some(Instant::now());
            if !matches!(self.sync_status, SyncStatus::Failed(_)) {
                self.sync_status = SyncStatus::Syncing;
            }
            let _ = link.tx.send(Ask::Now(self.books.clone(), self.store.deleted()));
        }
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    fn apply_sync(&mut self, outcome: Outcome) {
        let done = sync::apply(&mut self.books, outcome.updates);
        for id in &done.changed {
            if let Some(wb) = self.books.iter().find(|b| &b.id == id)
                && let Err(e) = self.store.save(wb)
            {
                self.toast(false, e);
            }
        }
        for id in &done.removed {
            let mut gone = Workbook::new("");
            gone.id = id.clone();
            self.store.remove(&gone);
            if self.view.as_ref().is_some_and(|v| &v.id == id) {
                self.view = None;
            }
        }
        if !done.cleared_deleted.is_empty() {
            let left: Vec<String> = self.store.deleted().into_iter().filter(|d| !done.cleared_deleted.contains(d)).collect();
            self.store.set_deleted(&left);
        }
        if done.conflicts > 0 {
            self.toast(false, "A sheet changed here and on the web. Both versions are kept.");
        }
        // A pulled workbook may replace the open one: keep the title field in step.
        if let Some(v) = &mut self.view
            && done.changed.contains(&v.id)
            && let Some(wb) = self.books.iter().find(|b| b.id == v.id)
        {
            v.title = wb.title.clone();
            v.undo.clear();
            v.redo.clear();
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

    /// Sync bases belong to one server and workspace. Another one gets every workbook as new.
    fn forget_other_server(&mut self, account: &Account) {
        let who = format!("{}\n{}\n{}", account.server, account.workspace, account.email);
        let Some(dir) = crate::store::default_dir() else { return };
        let file = dir.join("synced-with");
        let before = std::fs::read_to_string(&file).unwrap_or_default();
        if before == who {
            return;
        }
        for wb in &mut self.books {
            wb.sync = crate::model::SyncState { base: None, dirty: true };
            self.unsaved.insert(wb.id.clone());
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
        self.toast(true, "Disconnected. Your sheets stay on this computer.");
    }

    // ---- Frame ----

    fn poll_files(&mut self) {
        while let Ok(p) = self.picked_rx.try_recv() {
            match p {
                Picked::Open(path) => self.import_file(&path),
                Picked::Save(path) => self.toast(true, format!("Saved {}", path.display())),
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
}

/// Consumes a key press with exactly these modifiers. egui's `consume_key` ignores an extra Shift,
/// so Tab would also take Shift+Tab.
fn press_exact(ctx: &egui::Context, key: Key, mods: Modifiers) -> bool {
    ctx.input_mut(|i| {
        let mut hit = false;
        i.events.retain(|e| {
            let is = !hit
                && matches!(e, egui::Event::Key { key: k, pressed: true, modifiers, .. } if *k == key && modifiers.matches_exact(mods));
            hit |= is;
            !is
        });
        hit
    })
}

pub fn surrender(ctx: &egui::Context) {
    ctx.memory_mut(|m| {
        m.surrender_focus(Id::unique(CELL_EDIT));
        m.surrender_focus(Id::unique(BAR_EDIT));
    });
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
        crate::theme::window::title_bar(ui, &t, "Sheets");
        self.poll_files();
        self.poll_connect(&ctx);
        self.drops(&ctx);
        self.keys(&ctx);
        self.refresh_values();
        views::shell(ui, &t, self);
        if self.settings_open {
            views::settings::show(&ctx, &t, self);
        }
        self.bug.show(&ctx, &t);
        self.refresh_values();
        self.save_due(false);
        if !self.unsaved.is_empty() {
            ctx.request_repaint_after(SAVE_AFTER);
        }
        self.tick_sync(&ctx);
        self.poll_shared(&ctx);
        self.show_toast(&ctx, &t);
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
