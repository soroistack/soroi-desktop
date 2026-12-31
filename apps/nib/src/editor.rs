//! The state of the editor and the way keys, jobs and server messages change it.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{SendError, Sender};
use std::time::{Duration, Instant};

use eframe::egui;
use soroi_desktop_theme::Palette;

use crate::buffer::{BufId, Buffer, Role};
use crate::color::Theme;
use crate::command::{CmdLine, Confirm};
use crate::complete::{Completion, Snippet};
use crate::diffview::DiffView;
use crate::git;
use crate::insert::Insert;
use crate::key::{Code, Input, Key};
use crate::keymap::{self, Parsed};
use crate::lsp::Lsp;
use crate::picker::Picker;
use crate::register::Registers;
use crate::search::Pattern;
use crate::settings::Settings;
use crate::syntax::{self, Syntax};
use crate::text::{Edit, Pos, pos};
use crate::tree::Tree;
use crate::window::{Node, Tab, WinId, Window};

/// Work that comes back from a thread.
pub type Job = Box<dyn FnOnce(&mut Editor) + Send>;
type Flash = (BufId, Vec<(Pos, Pos)>, Instant);

pub enum Msg {
    Job(Job),
    Lsp(usize, serde_json::Value),
    LspGone(usize),
}

/// Sends messages to the editor and wakes the window for them.
#[derive(Clone)]
pub struct Tx {
    pub to: Sender<Msg>,
    pub window: egui::Context,
}

impl Tx {
    pub fn send(&self, m: Msg) -> Result<(), SendError<Msg>> {
        self.to.send(m)?;
        self.window.request_repaint();
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Normal,
    Insert,
    Replace,
    /// `v`, `V` or `b` for a block.
    Visual(char),
    Command,
    Pick,
    /// The keys go to the program in the window.
    Terminal,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Info,
    Warn,
    Error,
}

/// What `.` repeats.
#[derive(Clone, Default, Debug)]
pub struct Dot {
    pub inputs: Vec<Input>,
    /// The selection it worked on: the kind, the lines below the first and the columns.
    pub visual: Option<(char, usize, usize)>,
}

/// A box over the text: documentation, diagnostics or blame.
pub struct Float {
    pub title: String,
    pub lines: Vec<(String, crate::color::Style)>,
    /// Markdown gets colours from its own grammar.
    pub markdown: bool,
    pub top: usize,
}

pub struct Editor {
    /// The columns and rows for the windows.
    pub size: (usize, usize),
    pub tx: Tx,
    pub settings: Settings,
    pub theme: Theme,
    pub cwd: PathBuf,
    pub repo: Option<git::Repo>,
    pub bufs: BTreeMap<BufId, Buffer>,
    next_buf: BufId,
    pub wins: HashMap<WinId, Window>,
    pub next_win: WinId,
    pub tabs: Vec<Tab>,
    pub tab: usize,
    pub last_tab: usize,
    pub mode: Mode,
    pub anchor: Pos,
    /// The file the selection is in.
    selected_in: Option<BufId>,
    /// `$` in a block selection: every line to its end.
    pub block_end: bool,
    /// The width of the block that `.` works on again.
    pub block_width: Option<usize>,
    pub pending: Vec<Key>,
    pub pending_since: Instant,
    pub regs: Registers,
    pub search: Option<Pattern>,
    pub search_fwd: bool,
    pub search_offset: Option<crate::search::Offset>,
    pub highlight: bool,
    pub last_find: Option<(char, bool, bool)>,
    pub last_sub: Option<(String, String, String)>,
    pub dot: Dot,
    pub capture: Option<Dot>,
    pub replaying: usize,
    pub recording: Option<(char, Vec<Input>)>,
    pub macros: HashMap<char, Vec<Input>>,
    pub last_macro: Option<char>,
    pub insert: Option<Insert>,
    pub cmdline: Option<CmdLine>,
    pub confirm: Option<Confirm>,
    pub history: HashMap<char, Vec<String>>,
    pub picker: Option<Picker>,
    pub last_picker: Option<Picker>,
    pub completion: Option<Completion>,
    pub complete_token: u64,
    pub snippet: Option<Snippet>,
    pub float: Option<Float>,
    pub message: Option<(String, Level)>,
    pub messages: Vec<(String, Level)>,
    /// Short notes in the corner: the text and when it goes away.
    pub notes: Vec<(String, Instant)>,
    /// A flash over yanked text.
    pub flash: Option<Flash>,
    pub lsp: Lsp,
    pub tree: Tree,
    pub why: crate::why::Why,
    pub review: crate::review::Review,
    pub review_left: Option<crate::diffview::Left>,
    /// How many files git sees as changed.
    pub changed: usize,
    /// Blame text after the cursor line: the place it belongs to and the text.
    pub blame: Option<((BufId, usize, u64), String)>,
    pub blame_asked: Option<(BufId, usize, u64)>,
    pub idle_since: Instant,
    pub focused: bool,
    pub clock: u64,
    pub recent: Vec<PathBuf>,
    pub list: Vec<ListItem>,
    pub list_at: usize,
    /// The commit of each line in the git graph.
    pub graph: Vec<String>,
    /// The matches of the search in the file, for the status line.
    pub counted: Option<((BufId, u64, String), Vec<Pos>)>,
    pub dirty: bool,
    pub quit: bool,
    pub feedback: bool,
    /// A program in a terminal may stop when Nib closes.
    pub sure: bool,
    pub preview: Option<crate::preview::Preview>,
    pub terms: HashMap<BufId, crate::shell::Terminal>,
    /// The terminal whose buffer holds a copy of its text, for normal mode.
    pub term_copy: Option<BufId>,
    /// Where the mouse button went down in a terminal.
    pub term_press: Option<(usize, usize)>,
    pub last_check: Instant,
    pub drag: bool,
    /// The last click, to see a double one.
    pub clicked: Option<(Pos, Instant)>,
    /// The session of this folder is saved at the end.
    pub keep: bool,
}

/// A place in the quickfix list.
#[derive(Clone, Debug)]
pub struct ListItem {
    pub path: PathBuf,
    pub at: Pos,
    pub text: String,
    pub severity: u8,
}

impl Editor {
    pub fn new(size: (usize, usize), settings: Settings, cwd: PathBuf, tx: Tx) -> Editor {
        let now = Instant::now();
        let mut ed = Editor {
            size,
            tx,
            theme: Theme::of(settings.palette()),
            settings,
            cwd,
            repo: None,
            bufs: BTreeMap::new(),
            next_buf: 1,
            wins: HashMap::new(),
            next_win: 1,
            tabs: Vec::new(),
            tab: 0,
            last_tab: 0,
            mode: Mode::Normal,
            anchor: Pos::default(),
            selected_in: None,
            block_end: false,
            block_width: None,
            pending: Vec::new(),
            pending_since: now,
            regs: Registers::default(),
            search: None,
            search_fwd: true,
            search_offset: None,
            highlight: false,
            last_find: None,
            last_sub: None,
            dot: Dot::default(),
            capture: None,
            replaying: 0,
            recording: None,
            macros: HashMap::new(),
            last_macro: None,
            insert: None,
            cmdline: None,
            confirm: None,
            history: HashMap::new(),
            picker: None,
            last_picker: None,
            completion: None,
            complete_token: 0,
            snippet: None,
            float: None,
            message: None,
            messages: Vec::new(),
            notes: Vec::new(),
            flash: None,
            lsp: Lsp::default(),
            tree: Tree::default(),
            why: Default::default(),
            review: Default::default(),
            review_left: None,
            changed: 0,
            blame: None,
            blame_asked: None,
            idle_since: now,
            focused: true,
            clock: 0,
            recent: Vec::new(),
            list: Vec::new(),
            list_at: 0,
            graph: Vec::new(),
            counted: None,
            dirty: true,
            quit: false,
            feedback: false,
            sure: false,
            preview: None,
            terms: HashMap::new(),
            term_copy: None,
            term_press: None,
            last_check: now,
            drag: false,
            clicked: None,
            keep: false,
        };
        let buf = ed.add_buffer(|id| Buffer::new(id, Role::File, "", ""));
        let win = ed.add_window(buf);
        ed.tabs.push(Tab::new(Node::Leaf(win), win));
        ed.layout();
        ed
    }

    // ---- buffers and windows

    pub fn add_buffer(&mut self, make: impl FnOnce(BufId) -> Buffer) -> BufId {
        let id = self.next_buf;
        self.next_buf += 1;
        self.bufs.insert(id, make(id));
        id
    }

    pub fn win_id(&self) -> WinId {
        self.tabs[self.tab].focus
    }

    pub fn win(&self) -> &Window {
        &self.wins[&self.win_id()]
    }

    pub fn win_mut(&mut self) -> &mut Window {
        let id = self.win_id();
        self.wins.get_mut(&id).expect("the focused window exists")
    }

    pub fn buf_id(&self) -> BufId {
        self.win().buf
    }

    pub fn buf(&self) -> &Buffer {
        &self.bufs[&self.buf_id()]
    }

    pub fn buf_mut(&mut self) -> &mut Buffer {
        let id = self.buf_id();
        self.bufs.get_mut(&id).expect("the shown buffer exists")
    }

    pub fn cur(&self) -> Pos {
        self.win().cur
    }

    pub fn line(&self) -> &str {
        self.buf().text.line(self.cur().line)
    }

    /// Moves the cursor and forgets the column that `j` and `k` keep.
    pub fn set_cur(&mut self, p: Pos) {
        let width = self.buf().width_of_tab();
        let line = self.buf().text.line(p.line);
        let want = crate::text::to_vis(line, p.col, width);
        let w = self.win_mut();
        w.cur = p;
        w.want = want;
    }

    /// Finds an open buffer by its file.
    pub fn find_buffer(&self, path: &Path) -> Option<BufId> {
        self.bufs.values().find(|b| b.is_file() && b.path.as_deref() == Some(path)).map(|b| b.id)
    }

    pub fn full_path(&self, p: &Path) -> PathBuf {
        let p = crate::settings::home(&p.to_string_lossy());
        let p = if p.is_absolute() { p } else { self.cwd.join(p) };
        let mut out = PathBuf::new();
        for c in p.components() {
            match c {
                std::path::Component::ParentDir => drop(out.pop()),
                std::path::Component::CurDir => {}
                c => out.push(c),
            }
        }
        out
    }

    /// The path as people read it: from the working folder, or from home.
    pub fn short_path(&self, p: &Path) -> String {
        match p.strip_prefix(&self.cwd) {
            Ok(r) if !r.as_os_str().is_empty() => r.display().to_string(),
            _ => crate::settings::tilde(p),
        }
    }

    /// Loads a file without showing it.
    pub fn load(&mut self, path: &Path) -> Option<BufId> {
        let path = self.full_path(path);
        if let Some(id) = self.find_buffer(&path) {
            return Some(id);
        }
        if path.is_dir() {
            self.error(format!("{} is a folder", self.short_path(&path)));
            return None;
        }
        let id = self.next_buf;
        match Buffer::open(id, &path) {
            Ok(b) => {
                self.next_buf += 1;
                self.bufs.insert(id, b);
                self.start_syntax(id);
                self.refresh_base(id);
                let n = self.bufs[&id].conflicts().len();
                if n > 0 {
                    self.say(format!("Merge conflicts: {n}. ]x goes to the next, Space c solves one"));
                }
                Some(id)
            }
            Err(e) => {
                self.error(format!("{}: {e}", self.short_path(&path)));
                None
            }
        }
    }

    /// Opens a file in the current window, or in the last window that holds files.
    pub fn open(&mut self, path: &Path) -> bool {
        let Some(id) = self.load(path) else { return false };
        self.focus_file_window();
        self.show(id);
        true
    }

    /// Shows a buffer in the current window.
    pub fn show(&mut self, id: BufId) {
        let old = self.buf_id();
        self.clock += 1;
        let clock = self.clock;
        if let Some(b) = self.bufs.get_mut(&id) {
            b.used = clock;
        }
        if old == id {
            return;
        }
        self.leave_buffer(old);
        let last = self.buf().text.clamp(self.cur());
        self.buf_mut().marks.insert('"', last);
        let file = self.buf().is_file() && (self.buf().path.is_some() || self.buf().modified());
        let at = self.bufs.get(&id).and_then(|b| b.marks.get(&'"').copied()).unwrap_or_default();
        let at = self.bufs.get(&id).map_or(at, |b| b.text.clamp(at));
        let wrap = self.settings.wrap && !self.bufs.get(&id).is_some_and(|b| b.text.has_long_lines());
        let new_file = self.bufs.get(&id).is_some_and(|b| b.is_file());
        let w = self.win_mut();
        if new_file && w.side.is_none() {
            w.wrap = wrap;
        }
        if file {
            w.alt = Some(old);
        }
        w.buf = id;
        w.inline = None;
        self.set_cur(at);
        self.center();
        self.drop_empty(old);
        if let Some(p) = self.bufs.get(&id).filter(|b| b.is_file()).and_then(|b| b.path.clone()) {
            self.recent.retain(|r| *r != p);
            self.recent.insert(0, p);
            self.recent.truncate(200);
        }
        if self.bufs.get_mut(&id).is_some_and(|b| std::mem::take(&mut b.asleep)) {
            self.refresh_base(id);
        }
        self.start_syntax(id);
        self.lsp_open(id);
        self.tree_follow();
    }

    /// Forgets an unnamed empty buffer that no window shows.
    pub fn drop_empty(&mut self, id: BufId) {
        let shown = self.wins.values().any(|w| w.buf == id);
        let empty = self.bufs.get(&id).is_some_and(|b| b.is_file() && b.path.is_none() && !b.modified());
        let panel = self.bufs.get(&id).is_some_and(|b| !b.is_file());
        if !shown && (empty || panel) && !self.runs(id) {
            self.bufs.remove(&id);
            for w in self.wins.values_mut() {
                w.alt = w.alt.filter(|a| *a != id);
                w.jumps.retain(|j| j.0 != id);
                w.jump_at = w.jump_at.min(w.jumps.len());
            }
        }
    }

    /// The buffer holds a terminal that goes on without a window.
    pub fn runs(&self, id: BufId) -> bool {
        self.terms.get(&id).is_some_and(|t| !t.done)
    }

    pub fn close_buffer(&mut self, id: BufId, force: bool) -> bool {
        if !force && self.terms.get(&id).is_some_and(|t| t.busy().is_some()) {
            self.error("A program runs in this terminal".into());
            return false;
        }
        if !force && self.bufs.get(&id).is_some_and(|b| b.modified()) {
            self.error("The file has unsaved changes".into());
            return false;
        }
        let last = || self.bufs.values().filter(|b| b.is_file() && b.id != id).max_by_key(|b| b.used).map(|b| b.id);
        let next = self.next_file(id, true).filter(|n| *n != id).or_else(last);
        let shown: Vec<WinId> = self.wins.values().filter(|w| w.buf == id).map(|w| w.id).collect();
        let next = match next {
            _ if shown.is_empty() => 0,
            Some(n) => n,
            None => self.add_buffer(|id| Buffer::new(id, Role::File, "", "")),
        };
        for w in shown {
            let alt = self.wins[&w].alt.filter(|a| *a != id && self.bufs.contains_key(a));
            let at = self.bufs[&alt.unwrap_or(next)].marks.get(&'"').copied().unwrap_or_default();
            if let Some(w) = self.wins.get_mut(&w) {
                w.buf = alt.unwrap_or(next);
                w.cur = at;
                w.top = at.line;
            }
        }
        self.lsp_close(id);
        self.bufs.remove(&id);
        for w in self.wins.values_mut() {
            w.alt = w.alt.filter(|a| *a != id);
            w.jumps.retain(|j| j.0 != id);
            w.jump_at = w.jump_at.min(w.jumps.len());
        }
        let now = self.buf_id();
        self.start_syntax(now);
        self.lsp_open(now);
        true
    }

    /// The next or the previous file in the order they were opened.
    pub fn next_file(&self, id: BufId, fwd: bool) -> Option<BufId> {
        let ids: Vec<BufId> = self.bufs.values().filter(|b| b.is_file()).map(|b| b.id).collect();
        let i = ids.iter().position(|b| *b == id)?;
        Some(ids[(i + if fwd { 1 } else { ids.len() - 1 }) % ids.len()])
    }

    // ---- text

    /// Changes the text of a buffer and keeps every window in place.
    pub fn edit(&mut self, id: BufId, a: Pos, b: Pos, new: &str) -> Pos {
        if a == b && new.is_empty() {
            return a;
        }
        let Some(buf) = self.bufs.get_mut(&id) else { return a };
        let e = buf.replace(a, b, new);
        self.moved(id, &e);
        e.new_end
    }

    /// Closes the undo step. Keys that a macro or `.` plays stay in one step.
    pub fn commit(&mut self) {
        if self.replaying == 0 {
            self.buf_mut().commit();
        }
    }

    /// Moves the cursors of the other windows that show the buffer.
    pub fn moved(&mut self, id: BufId, e: &Edit) {
        let me = self.win_id();
        for w in self.wins.values_mut().filter(|w| w.buf == id) {
            if w.id != me {
                w.cur = w.cur.shift(e.start, e.old_end, e.new_end);
                w.top = pos(w.top, 0).shift(e.start, e.old_end, e.new_end).line;
            }
            for j in w.jumps.iter_mut().filter(|j| j.0 == id) {
                j.1 = j.1.shift(e.start, e.old_end, e.new_end);
            }
        }
        // Text typed at the start belongs to the insert.
        if let Some(i) = self.insert.as_mut().filter(|i| e.start < i.start) {
            i.start = i.start.shift(e.start, e.old_end, e.new_end);
        }
        if let Some((_, places)) = self.snippet.as_mut().filter(|s| s.buf == id).map(|s| (0, &mut s.stops)) {
            for (a, b) in places.iter_mut().flatten() {
                // Text typed at the end of a stop belongs to it.
                let end = *b;
                *a = if e.start == *a { *a } else { a.shift(e.start, e.old_end, e.new_end) };
                *b = if e.start == end && e.old.is_empty() {
                    e.new_end
                } else {
                    end.shift(e.start, e.old_end, e.new_end)
                };
            }
        }
    }

    pub fn editable(&mut self) -> bool {
        if self.buf().readonly {
            self.warn("This text is read-only".into());
            return false;
        }
        true
    }

    pub fn start_syntax(&mut self, id: BufId) {
        let Some(b) = self.bufs.get_mut(&id) else { return };
        if b.syntax.is_some() {
            return;
        }
        if b.text.has_long_lines() {
            return;
        }
        let names = syntax::needed(b.kind);
        let Some(first) = names.first() else { return };
        if syntax::ready(first).is_some() {
            b.syntax = Syntax::new(b.kind, &b.text);
            b.stale = false;
            return;
        }
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            for (i, n) in names.into_iter().enumerate() {
                syntax::load(n);
                if i == 0 {
                    let _ = tx.send(Msg::Job(Box::new(move |ed| ed.start_syntax(id))));
                }
            }
        });
    }

    /// Runs `work` on a thread. What it gives runs on the editor.
    pub fn spawn(&self, work: impl FnOnce() -> Job + Send + 'static) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let job = work();
            let _ = tx.send(Msg::Job(job));
        });
    }

    /// Reads the version in the git index, for the signs next to the lines.
    pub fn refresh_base(&mut self, id: BufId) {
        let Some(path) = self.bufs.get(&id).filter(|b| b.is_file()).and_then(|b| b.path.clone()) else { return };
        if self.bufs[&id].blame.is_some() {
            self.blame_file(id);
        }
        self.spawn(move || {
            let base = git::show(&path, "").map(|s| std::sync::Arc::new(git::to_lines(&s)));
            Box::new(move |ed| {
                if let Some(b) = ed.bufs.get_mut(&id) {
                    b.base = base;
                    b.hunks_version = 0;
                    ed.dirty = true;
                }
            })
        });
    }

    pub fn refresh_repo(&mut self) {
        let cwd = self.cwd.clone();
        self.spawn(move || {
            let r = git::repo(&cwd);
            let changed = r.as_ref().map_or(0, |r| git::status(&r.root).len());
            Box::new(move |ed| {
                ed.changed = changed;
                if ed.repo != r {
                    ed.repo = r;
                    ed.dirty = true;
                }
                if let Some(root) = ed.repo.as_ref().map(|r| r.root.clone()) {
                    ed.load_review(&root);
                }
                ed.load_why();
                ed.tree_status();
            })
        });
    }

    // ---- files

    pub fn save(&mut self, id: BufId, force: bool) -> bool {
        self.write(id, force) && {
            self.format_after_save(id);
            true
        }
    }

    /// Writes the file. The caller formats.
    pub fn write(&mut self, id: BufId, force: bool) -> bool {
        let Some(b) = self.bufs.get_mut(&id) else { return false };
        if !b.is_file() {
            return true;
        }
        if b.path.is_none() {
            self.error("This text has no file yet".into());
            return false;
        }
        if b.readonly && !force {
            self.error("The file is read-only".into());
            return false;
        }
        if !force && b.disk_changed() {
            b.conflict = true;
            self.error("The file changed on disk. Ctrl+S asks which one to keep".into());
            return false;
        }
        let result = b.save();
        match result {
            Ok(()) => {
                self.lsp_saved(id);
                self.refresh_base(id);
                self.refresh_repo();
                self.refresh_diff();
                if self.buf().path.as_deref() == Some(&crate::settings::config_file()) {
                    self.reload_settings();
                }
                true
            }
            Err(e) => {
                self.error(format!("Cannot write the file: {e}"));
                false
            }
        }
    }

    /// Takes the colours of the desktop again.
    pub fn follow_theme(&mut self) {
        let s = self.settings.clone();
        self.spawn(move || {
            let p = s.palette();
            Box::new(move |ed| ed.use_palette(p))
        });
    }

    fn use_palette(&mut self, p: Palette) {
        let new = Theme::of(p);
        if new.ui != self.theme.ui {
            self.theme = new;
            self.fill_tree();
            self.fill_files();
        }
    }

    /// Nothing is open yet, so the window shows what to do first.
    pub fn is_fresh(&self) -> bool {
        let quiet = !matches!(self.mode, Mode::Insert | Mode::Replace) && self.capture.is_none();
        self.buf().is_blank() && quiet && self.tabs[self.tab].windows().len() == 1
    }

    pub fn title(&self) -> String {
        let folder = self.cwd.file_name().map_or_else(|| "/".into(), |n| n.to_string_lossy());
        match self.diff() {
            Some(d) => format!("{} in {folder}", d.name()),
            None if self.is_fresh() => folder.into_owned(),
            None => format!("{} in {folder}", self.buf().name()),
        }
    }

    pub fn reload_settings(&mut self) {
        let (s, bad) = Settings::load();
        self.use_palette(s.palette());
        self.settings = s;
        soroi_desktop_report::set_enabled(self.settings.crash_reports);
        for w in self.wins.values_mut() {
            w.wrap = self.settings.wrap;
        }
        if let Some(b) = bad.first() {
            self.error(b.clone());
        }
    }

    pub fn autosave(&mut self, id: BufId) {
        let on = self.settings.autosave;
        let ok = self.bufs.get(&id).is_some_and(|b| {
            b.modified() && !b.readonly && !b.conflict && b.path.as_deref().is_some_and(|p| p.is_file())
        });
        if on && ok {
            // A formatter would move the text while it is typed.
            match self.insert {
                Some(_) => self.write(id, false),
                None => self.save(id, false),
            };
        }
    }

    fn leave_buffer(&mut self, id: BufId) {
        self.autosave(id);
    }

    /// Reads files again that changed on disk, like after a git checkout or an agent's edit.
    pub fn check_disk(&mut self) {
        let changed: Vec<BufId> =
            self.bufs.values().filter(|b| b.is_file() && !b.conflict && b.disk_changed()).map(|b| b.id).collect();
        for id in changed {
            let Some(b) = self.bufs.get_mut(&id) else { continue };
            if b.modified() {
                b.conflict = true;
                let name = b.name();
                self.warn(format!("{name} changed on disk, and you changed it too. Ctrl+S asks which one to keep"));
            } else {
                self.reload(id);
            }
            self.dirty = true;
        }
    }

    pub fn reload(&mut self, id: BufId) {
        let Some(b) = self.bufs.get_mut(&id) else { return };
        if self.insert.is_some() && self.wins[&self.tabs[self.tab].focus].buf == id {
            return;
        }
        match b.reload() {
            Ok(edits) => {
                self.all_moved(id, &edits);
                self.refresh_base(id);
            }
            Err(e) => self.error(format!("Cannot read the file: {e}")),
        }
    }

    /// Gives a buffer a new text and keeps every cursor on its line.
    pub fn set_text(&mut self, id: BufId, lines: &[String]) {
        let Some(b) = self.bufs.get_mut(&id) else { return };
        let edits = b.become_text(lines);
        self.all_moved(id, &edits);
    }

    fn all_moved(&mut self, id: BufId, edits: &[Edit]) {
        let me = self.win_id();
        for e in edits {
            self.moved(id, e);
            if let Some(w) = self.wins.get_mut(&me).filter(|w| w.buf == id) {
                w.cur = w.cur.shift(e.start, e.old_end, e.new_end);
            }
        }
        self.fix_cursors();
    }

    /// Puts every cursor on a place that exists.
    pub fn fix_cursors(&mut self) {
        let id = self.buf_id();
        match self.mode {
            // A selection ends when another file comes to its window.
            Mode::Visual(_) if self.selected_in.is_some_and(|b| b != id) => self.mode = Mode::Normal,
            Mode::Visual(_) => {
                self.selected_in = Some(id);
                self.anchor = self.buf().text.clamp(self.anchor);
            }
            _ => {}
        }
        if matches!(self.mode, Mode::Normal | Mode::Insert | Mode::Replace) {
            self.selected_in = None;
        }
        let inserting = matches!(self.mode, Mode::Insert | Mode::Replace);
        let me = self.win_id();
        for w in self.wins.values_mut() {
            let Some(b) = self.bufs.get(&w.buf) else { continue };
            w.cur = b.text.clamp(w.cur);
            let s = b.text.line(w.cur.line);
            if !(inserting && w.id == me)
                && w.cur.col >= s.len()
                && !(matches!(self.mode, Mode::Visual(_)) && w.id == me)
            {
                w.cur.col = crate::text::last_col(s);
            }
            w.top = w.top.min(b.text.last());
        }
    }

    // ---- messages

    pub fn say(&mut self, s: impl Into<String>) {
        self.tell(s.into(), Level::Info);
    }
    pub fn warn(&mut self, s: String) {
        self.tell(s, Level::Warn);
    }
    pub fn error(&mut self, s: String) {
        self.tell(s, Level::Error);
    }
    fn tell(&mut self, s: String, l: Level) {
        self.messages.push((s.clone(), l));
        if self.messages.len() > 500 {
            self.messages.remove(0);
        }
        self.message = Some((s, l));
        self.dirty = true;
    }

    // ---- input

    pub fn key(&mut self, k: Key) {
        self.input(Input::Key(k));
    }

    pub fn input(&mut self, i: Input) {
        self.dirty = true;
        self.idle_since = Instant::now();
        if self.replaying == 0
            && let Some((_, keys)) = &mut self.recording
        {
            keys.push(i.clone());
        }
        if let Some(c) = &mut self.capture {
            c.inputs.push(i.clone());
        }
        if self.confirm.is_some() {
            if let Input::Key(k) = i {
                self.confirm_key(k);
            }
            return;
        }
        let was = self.mode;
        match (was, i) {
            (Mode::Command, i) => self.command_input(i),
            (Mode::Pick, i) => self.picker_input(i),
            (Mode::Terminal, i) => self.terminal_input(i),
            (Mode::Insert | Mode::Replace, i) => self.insert_input(i),
            (_, Input::Key(k)) => self.normal_key(k),
            (_, Input::Text(t)) => self.paste_text(&t),
            (_, Input::Erase(_)) => {}
        }
        if self.mode == Mode::Normal && self.pending.is_empty() {
            if let Some(c) = self.capture.take() {
                self.dot = c;
            }
            let id = self.buf_id();
            if let Some(b) = self.bufs.get_mut(&id)
                && self.replaying == 0
            {
                b.commit();
            }
            if !matches!(was, Mode::Insert | Mode::Replace) {
                self.end_once();
            }
        }
        if self.cmdline.is_none() && self.picker.is_none() {
            self.fix_cursors();
        }
        self.scroll_to_cursor();
    }

    /// Replaces what the last key put into the dot and the macro, for an accepted completion.
    pub fn rewrite_input(&mut self, with: Vec<Input>) {
        if let Some(c) = &mut self.capture {
            c.inputs.pop();
            c.inputs.extend(with.clone());
        }
        self.rewrite_typed(&with);
        if self.replaying == 0
            && let Some((_, keys)) = &mut self.recording
        {
            keys.pop();
            keys.extend(with);
        }
    }

    /// Starts to collect the keys of a change, so `.` can repeat it.
    pub fn capture_dot(&mut self, keys: &[Key], visual: Option<(char, usize, usize)>) {
        if self.capture.is_none() {
            self.capture = Some(Dot { inputs: keys.iter().map(|k| Input::Key(*k)).collect(), visual });
        }
    }

    pub fn drop_capture(&mut self) {
        self.capture = None;
    }

    fn normal_key(&mut self, k: Key) {
        self.message = None;
        if self.float.is_some() && self.pending.is_empty() && self.float_key(k) {
            return;
        }
        if self.pending.is_empty() && self.panel_key(k) {
            return;
        }
        if self.pending.is_empty()
            && k == Key::ch('q')
            && let Some((r, mut keys)) = self.recording.take()
        {
            keys.pop();
            self.macros.insert(r, keys);
            return;
        }
        if k == Key::ESC && !self.pending.is_empty() {
            self.pending.clear();
            return;
        }
        if self.pending.is_empty() {
            self.pending_since = Instant::now();
        }
        self.pending.push(k);
        let mode = if matches!(self.mode, Mode::Visual(_)) { 'v' } else { 'n' };
        match self.own_map(mode) {
            Some(true) => return,
            Some(false) => {}
            None => return,
        }
        match keymap::parse(&self.pending, mode) {
            Parsed::More(_) => {}
            Parsed::Bad => self.pending.clear(),
            Parsed::Cmd(c) => {
                let keys = std::mem::take(&mut self.pending);
                self.execute(c, &keys);
            }
        }
    }

    /// Looks for a key from the settings. `Some(true)` when one ran, `None` when one can still match.
    fn own_map(&mut self, mode: char) -> Option<bool> {
        let hit = self.settings.maps.iter().find(|m| m.0 == mode && m.1 == self.pending).map(|m| m.2.clone());
        if let Some(to) = hit {
            self.pending.clear();
            // The keys run without own maps, so a map can use the key it replaces.
            let maps = std::mem::take(&mut self.settings.maps);
            for k in to {
                self.input(Input::Key(k));
            }
            self.settings.maps = maps;
            return Some(true);
        }
        let more = self.settings.maps.iter().any(|m| m.0 == mode && m.1.starts_with(&self.pending));
        if more && !matches!(keymap::parse(&self.pending, mode), Parsed::Cmd(_)) { None } else { Some(false) }
    }

    /// Runs keys as if they were typed.
    pub fn feed(&mut self, inputs: &[Input]) {
        if self.replaying > 20 {
            self.error("The macro calls itself too often".into());
            return;
        }
        self.replaying += 1;
        for i in inputs {
            self.input(i.clone());
        }
        self.replaying -= 1;
    }

    /// Keys in a documentation box. Gives true when the key was for the box.
    fn float_key(&mut self, k: Key) -> bool {
        let Some(f) = &mut self.float else { return false };
        let step = match k {
            k if k.is_ctrl('f') || k.is_ctrl('d') => 4,
            k if k.is_ctrl('b') || k.is_ctrl('u') => -4,
            Key { code: Code::Char('K'), .. } => return true,
            k => {
                self.float = None;
                return k == Key::ESC || k == Key::ch('q');
            }
        };
        f.top = f.top.saturating_add_signed(step).min(f.lines.len().saturating_sub(1));
        true
    }

    // ---- time

    /// How long the loop may sleep before something is due.
    pub fn wait(&self) -> Duration {
        let mut d = Duration::from_millis(1000);
        let mut due = |at: Instant| d = d.min(at.saturating_duration_since(Instant::now()));
        if !self.pending.is_empty() {
            due(self.pending_since + Duration::from_millis(crate::ui::KEY_HELP_MS));
        }
        if let Some((_, _, t)) = &self.flash {
            due(*t);
        }
        for (_, t) in &self.notes {
            due(*t);
        }
        if self.blame_due() {
            due(self.idle_since + Duration::from_millis(400));
        }
        if let Some(t) = self.escape_due() {
            due(t);
        }
        if self.lsp.busy() {
            due(Instant::now() + Duration::from_millis(100));
        }
        d.max(Duration::from_millis(5))
    }

    fn blame_due(&self) -> bool {
        let b = self.buf();
        let here = (b.id, self.cur().line, b.version);
        self.settings.blame && b.base.is_some() && self.mode == Mode::Normal && self.blame_asked != Some(here)
    }

    /// Work that waits for time to pass.
    pub fn tick(&mut self) {
        let now = Instant::now();
        self.send_escapes();
        if !self.pending.is_empty() && now >= self.pending_since + Duration::from_millis(crate::ui::KEY_HELP_MS) {
            self.dirty = true;
        }
        if self.flash.as_ref().is_some_and(|f| now >= f.2) {
            self.flash = None;
            self.dirty = true;
        }
        let n = self.notes.len();
        self.notes.retain(|x| now < x.1);
        self.dirty |= n != self.notes.len() || self.lsp.busy();
        if self.blame_due() && now >= self.idle_since + Duration::from_millis(400) {
            self.ask_blame();
            self.lsp_highlight();
        }
        if now >= self.last_check + Duration::from_millis(1000) {
            self.last_check = now;
            self.check_disk();
            self.check_tree();
            self.drop_answered();
            if self.diff().is_some() {
                self.load_why();
                self.watch_diff();
            }
        }
    }

    /// Brings highlights, git signs and language servers up to date before a draw.
    pub fn settle(&mut self) {
        self.settle_terminals();
        self.fix_cursors();
        let shown: Vec<BufId> = self.wins.values().map(|w| w.buf).collect();
        for id in shown {
            let Some(b) = self.bufs.get_mut(&id) else { continue };
            if b.stale
                && let Some(s) = &mut b.syntax
            {
                s.reparse(&b.text);
                b.stale = false;
            }
            if b.hunks_version != b.version {
                b.hunks_version = b.version;
                b.hunks = match &b.base {
                    Some(base) => git::diff(base, &b.text.lines),
                    None => Vec::new(),
                };
            }
        }
        self.settle_diff();
        self.settle_preview();
        self.lsp_flush();
    }

    pub fn diff(&self) -> Option<&DiffView> {
        self.tabs[self.tab].diff.as_ref()
    }
}

impl Buffer {
    /// The columns of a tab character on the screen.
    pub fn width_of_tab(&self) -> usize {
        if self.tabs { self.width } else { 4.min(self.width.max(2)) }
    }
}
