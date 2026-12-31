use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Id, Margin, Order, Rect, Sense, Ui, ViewportCommand, vec2};

use crate::actions::{self, Act, Outcome};
use crate::ask::Modal;
use crate::diff::Diff;
use crate::git::{self, Git};
use crate::graph::Graph;
use crate::repo::{self, Commit, Details, FileChange, Kind, Page, State};
use crate::settings::Settings;
use crate::theme::parts::{self, Icon};
use crate::theme::{self, Choice, Palette, Theme, W};
use crate::{demo, views};

/// Seconds between looks for changes that other programs made.
const POLL: f32 = 2.5;
/// Rows from the end of the loaded history where the next page is asked for.
const AHEAD: usize = 1500;
const SEARCH_DELAY: Duration = Duration::from_millis(250);

#[derive(Default)]
pub struct Options {
    pub path: Option<PathBuf>,
    pub theme: Option<Choice>,
    pub demo: bool,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Options, String> {
        let mut o = Options::default();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--theme" => {
                    let v = it.next().ok_or("--theme needs a value")?;
                    o.theme = Some(Choice::from_key(v).ok_or("unknown theme")?);
                }
                "--demo" => o.demo = true,
                s if s.starts_with("--") => return Err(format!("unknown argument {a}")),
                s if o.path.is_none() => o.path = Some(PathBuf::from(s)),
                _ => return Err("give one folder".into()),
            }
        }
        Ok(o)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LabelKind {
    /// The branch that is checked out, or "HEAD" when there is none.
    Head,
    Local,
    Remote,
    Tag,
    Stash,
}

/// A name on a commit's row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    pub kind: LabelKind,
    pub name: String,
    /// The remote branch is on the same commit, so one label shows both.
    pub synced: bool,
}

pub struct Repo {
    pub git: Git,
    pub name: String,
    pub state: State,
    pub graph: Graph,
    pub commits: Vec<Commit>,
    /// Where each commit is in `commits`.
    places: HashMap<String, usize>,
    pub labels: HashMap<String, Vec<Label>>,
    /// The first row is for uncommitted changes.
    pub wip: bool,
    /// The whole history is loaded.
    pub done: bool,
    more: Option<Sender<()>>,
    asked: bool,
    /// Counts reloads. Pages of an older load are dropped.
    load: u64,
    /// The next page starts the list over. Until then the old rows stay.
    fresh: bool,
}

impl Repo {
    fn new(git: Git) -> Repo {
        let name = git.root.file_name().map_or("/".into(), |n| n.to_string_lossy().to_string());
        Repo {
            git,
            name,
            state: State::default(),
            graph: Graph::default(),
            commits: Vec::new(),
            places: HashMap::new(),
            labels: HashMap::new(),
            wip: false,
            done: false,
            more: None,
            asked: false,
            load: 0,
            fresh: true,
        }
    }

    pub fn rows(&self) -> usize {
        self.commits.len() + self.wip as usize
    }

    /// The commit of a row. None for the uncommitted changes.
    pub fn commit_at(&self, row: usize) -> Option<&Commit> {
        self.commits.get(row.checked_sub(self.wip as usize)?)
    }

    pub fn commit(&self, sha: &str) -> Option<&Commit> {
        self.places.get(sha).map(|i| &self.commits[*i])
    }

    pub fn row_of(&self, sel: &Sel) -> Option<usize> {
        match sel {
            Sel::Wip => self.wip.then_some(0),
            Sel::Commit(sha) => self.places.get(sha).map(|i| i + self.wip as usize),
        }
    }

    fn dirty(&self) -> bool {
        !self.state.changes.is_empty() || self.state.pending.is_some()
    }

    fn lay_out(&mut self) {
        self.wip = self.dirty();
        self.graph = Graph::new(self.state.head.as_deref(), self.wip);
        for c in &self.commits {
            self.graph.push(&c.sha, &c.parents);
        }
    }

    fn take(&mut self, page: Page) {
        if std::mem::take(&mut self.fresh) {
            self.commits.clear();
            self.places.clear();
            self.lay_out();
        }
        for c in page.commits {
            self.graph.push(&c.sha, &c.parents);
            self.places.insert(c.sha.clone(), self.commits.len());
            self.commits.push(c);
        }
        self.done = page.done;
        self.asked = false;
    }

    /// Asks git for the next page, once.
    fn want_more(&mut self) {
        if !self.done
            && !self.fresh
            && !self.asked
            && let Some(more) = &self.more
        {
            self.asked = more.send(()).is_ok();
        }
    }

    fn relabel(&mut self) {
        self.labels.clear();
        let s = &self.state;
        let mut add = |sha: &str, kind, name: &str, synced| {
            self.labels.entry(sha.to_string()).or_default().push(Label { kind, name: name.into(), synced });
        };
        if let (None, Some(head)) = (&s.branch, &s.head) {
            add(head, LabelKind::Head, "HEAD", false);
        }
        let synced = |b: &repo::Branch| s.remotes.iter().any(|r| r.name == b.upstream && r.sha == b.sha);
        for b in s.current().into_iter().chain(s.locals.iter().filter(|b| Some(&b.name) != s.branch.as_ref())) {
            let kind = if Some(&b.name) == s.branch.as_ref() { LabelKind::Head } else { LabelKind::Local };
            add(&b.sha, kind, &b.name, synced(b));
        }
        for r in &s.remotes {
            if !s.locals.iter().any(|b| b.upstream == r.name && b.sha == r.sha) {
                add(&r.sha, LabelKind::Remote, &r.name, false);
            }
        }
        for t in &s.tags {
            add(&t.sha, LabelKind::Tag, &t.name, false);
        }
        for x in &s.stashes {
            add(&x.sha, LabelKind::Stash, "stash", false);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sel {
    Wip,
    Commit(String),
}

/// What the arrow keys move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Graph,
    Files,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileKey {
    Commit(FileChange),
    Work { path: String, staged: bool },
}

impl FileKey {
    pub fn path(&self) -> &str {
        match self {
            FileKey::Commit(f) => &f.path,
            FileKey::Work { path, .. } => path,
        }
    }
}

/// The file whose diff is open.
pub struct OpenFile {
    pub key: FileKey,
    pub diff: Option<Result<Diff, String>>,
    /// The stamp of the file when the diff was read. None: not read yet.
    read: Option<u64>,
    /// The hunk the keys act on.
    pub hunk: usize,
    /// Scrolls the diff to the hunk once.
    pub reveal: bool,
    /// Pages to scroll the diff by, from the keys.
    pub page: f32,
}

#[derive(Default)]
pub struct Search {
    pub query: String,
    /// The lowercase text the hits belong to.
    pub ran: String,
    due: Option<Instant>,
    /// Commits where git found the text somewhere in the whole message.
    in_message: HashSet<String>,
    /// Places in `Repo::commits`, newest first.
    pub hits: Vec<usize>,
    scanned: usize,
}

impl Search {
    pub fn on(&self) -> bool {
        !self.ran.is_empty()
    }

    pub fn is_hit(&self, i: usize) -> bool {
        self.hits.binary_search(&i).is_ok()
    }

    fn scan(&mut self, commits: &[Commit]) {
        if !self.on() {
            return;
        }
        let q = &self.ran;
        let hash = q.len() >= 4 && q.bytes().all(|b| b.is_ascii_hexdigit());
        for (i, c) in commits.iter().enumerate().skip(self.scanned) {
            let has = |s: &str| s.to_lowercase().contains(q.as_str());
            let hit = hash && c.sha.starts_with(q.as_str())
                || has(&c.subject)
                || has(&c.author)
                || has(&c.email)
                || self.in_message.contains(&c.sha);
            if hit {
                self.hits.push(i);
            }
        }
        self.scanned = commits.len();
    }

    fn start_over(&mut self) {
        self.hits.clear();
        self.scanned = 0;
    }
}

pub struct Busy {
    pub label: &'static str,
    pub can_stop: bool,
    pub cancel: Arc<AtomicBool>,
}

struct Toast {
    ok: bool,
    title: String,
    detail: String,
    at: Instant,
}

/// Answers from the threads that run git. `epoch` tells which open repository an answer is for.
enum Msg {
    State { epoch: u64, read: u64, state: Result<State, String> },
    History { epoch: u64, load: u64, page: Result<Page, String> },
    Details { epoch: u64, sha: String, details: Result<Details, String> },
    Diff { epoch: u64, key: FileKey, stamp: u64, diff: Result<Diff, String> },
    Grep { epoch: u64, query: String, found: HashSet<String> },
    Done { epoch: u64, act: Box<Act>, result: Result<Outcome, String>, state: Result<State, String> },
    Picked(Result<Option<PathBuf>, String>),
}

pub struct App {
    demo: Option<PathBuf>,
    pub settings: Settings,
    ctx: egui::Context,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    pub repo: Option<Repo>,
    epoch: u64,
    /// Counts state reads. An action makes the reads before it old.
    read: u64,
    reading: bool,
    read_at: Instant,
    was_focused: bool,
    pub busy: Option<Busy>,

    pub sel: Option<Sel>,
    pub focus: Focus,
    /// Scrolls the selected row into view once.
    pub reveal: bool,
    /// A commit to select as soon as it is loaded.
    seek: Option<String>,
    pub details: Option<(String, Result<Details, String>)>,
    details_busy: bool,
    pub open: Option<OpenFile>,
    /// The place of the open file in its list. The next file takes it over when this one leaves.
    file_at: usize,
    diff_busy: bool,

    pub message: String,
    pub focus_message: bool,
    pub search: Search,
    pub focus_search: bool,
    /// Sidebar sections that are folded: branches, remotes, tags, stashes.
    pub folded: [bool; 4],
    /// The branch list is in the place of the graph. Only in a narrow window.
    pub refs_open: bool,

    pub modal: Option<Modal>,
    pub theme_menu: bool,
    pub theme_button: Rect,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub bug: soroi_desktop_report::BugDialog,
    toast: Option<Toast>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        let mut settings = if opts.demo { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let (tx, rx) = mpsc::channel();
        let mut app = App {
            demo: None,
            settings,
            ctx: cc.egui_ctx.clone(),
            tx,
            rx,
            repo: None,
            epoch: 0,
            read: 0,
            reading: false,
            read_at: Instant::now(),
            was_focused: true,
            busy: None,
            sel: None,
            focus: Focus::Graph,
            reveal: false,
            seek: None,
            details: None,
            details_busy: false,
            open: None,
            file_at: 0,
            diff_busy: false,
            message: String::new(),
            focus_message: false,
            search: Search::default(),
            focus_search: false,
            folded: [false; 4],
            refs_open: false,
            modal: None,
            theme_menu: false,
            theme_button: Rect::NOTHING,
            system_palette: theme::detect_system(),
            applied: None,
            bug: Default::default(),
            toast: None,
        };
        if opts.demo {
            let dir = demo::folder();
            let made = demo::make(&dir);
            app.demo = Some(dir);
            match made {
                Ok(repo) => app.open_repo(&repo),
                Err(e) => app.modal = Some(Modal::Error { title: "Cannot make the demo".into(), text: e }),
            }
        } else if let Some(p) = opts.path {
            app.open_repo(&std::path::absolute(&p).unwrap_or(p));
        } else {
            app.open_first();
        }
        app
    }

    /// The repository of the folder the app was started in, else the one opened last.
    fn open_first(&mut self) {
        // A launcher starts apps in the home folder. That says nothing, also when it is a dotfiles repository.
        let here = std::env::current_dir().ok().filter(|d| Some(d) != dirs::home_dir().as_ref());
        let found = here.and_then(|d| git::open(&d).ok()).map(|g| g.root);
        let last = self.settings.recent.first().filter(|p| p.is_dir()).cloned();
        if let Some(p) = found.or(last) {
            self.open_repo(&p);
        }
    }

    pub fn open_repo(&mut self, path: &Path) {
        let git = match git::open(path) {
            Ok(g) => g,
            Err(e) => return self.toast(false, "Cannot open it", &e),
        };
        self.settings.opened(&git.root);
        self.save();
        self.epoch += 1;
        self.ctx.send_viewport_cmd(ViewportCommand::Title(match git.root.file_name() {
            Some(n) => format!("{} \u{b7} Bough", n.to_string_lossy()),
            None => "Bough".into(),
        }));
        self.repo = Some(Repo::new(git));
        self.sel = None;
        self.focus = Focus::Graph;
        self.seek = None;
        self.details = None;
        self.open = None;
        self.message.clear();
        self.search = Search::default();
        self.modal = None;
        (self.reading, self.details_busy, self.diff_busy) = (false, false, false);
        self.read_state();
    }

    fn save(&self) {
        if self.demo.is_none() {
            self.settings.save();
        }
    }

    pub fn pick_folder(&mut self) {
        self.thread(|| Msg::Picked(crate::pick::folder()));
    }

    fn thread(&self, f: impl FnOnce() -> Msg + Send + 'static) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(f());
            ctx.request_repaint();
        });
    }

    // Reading

    fn read_state(&mut self) {
        let Some(r) = &self.repo else { return };
        if self.reading {
            return;
        }
        self.reading = true;
        self.read_at = Instant::now();
        let (git, epoch, read) = (r.git.clone(), self.epoch, self.read);
        self.thread(move || Msg::State { epoch, read, state: repo::state(&git) });
    }

    /// Looks for changes from other programs while the window has the focus.
    fn poll(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|i| i.focused);
        let back = focused && !std::mem::replace(&mut self.was_focused, focused);
        if !focused || self.busy.is_some() {
            return;
        }
        if back || self.read_at.elapsed().as_secs_f32() > POLL {
            self.read_state();
        }
        ctx.request_repaint_after(Duration::from_secs_f32(POLL));
    }

    fn apply(&mut self, s: State) {
        let Some(r) = &mut self.repo else { return };
        if r.more.is_none() {
            // Long lists start folded, so the short ones stay in reach.
            self.folded = [false, s.remotes.len() > 30, s.tags.len() > 20, false];
        }
        let reload = r.more.is_none() || !r.state.same_history(&s);
        r.state = s;
        r.relabel();
        if reload {
            r.load += 1;
            r.fresh = true;
            let (tx, ctx, epoch, load) = (self.tx.clone(), self.ctx.clone(), self.epoch, r.load);
            r.more = Some(repo::history(&r.git, &r.state, r.commits.len(), move |page| {
                let _ = tx.send(Msg::History { epoch, load, page });
                ctx.request_repaint();
            }));
        } else if r.dirty() != r.wip {
            r.lay_out();
        }
        if self.sel == Some(Sel::Wip) && !r.dirty() {
            self.sel = None;
            self.seek = r.state.head.clone();
        }
        self.keep_file();
    }

    /// Moves on to the next file when the open one left its list.
    fn keep_file(&mut self) {
        let Some(FileKey::Work { path, staged }) = self.open.as_ref().map(|o| &o.key) else { return };
        let files = self.files();
        if files.contains(&FileKey::Work { path: path.clone(), staged: *staged }) {
            return;
        }
        let same_side = |k: &&FileKey| matches!(k, FileKey::Work { staged: s, .. } if s == staged);
        let next = files.get(self.file_at).filter(same_side).or_else(|| files.iter().rfind(same_side)).cloned();
        match next {
            Some(k) => self.open_file(k),
            None => self.open = None,
        }
    }

    fn take_messages(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::State { epoch, read, state } if epoch == self.epoch => {
                    self.reading = false;
                    match state {
                        Ok(s) if read == self.read => self.apply(s),
                        Ok(_) => {}
                        Err(e) => self.toast(false, "Cannot read the repository", &e),
                    }
                }
                Msg::History { epoch, load, page } if epoch == self.epoch => self.take_page(load, page),
                Msg::Details { epoch, sha, details } if epoch == self.epoch => {
                    self.details_busy = false;
                    self.details = Some((sha, details));
                }
                Msg::Diff { epoch, key, stamp, diff } if epoch == self.epoch => {
                    self.diff_busy = false;
                    if let Some(o) = self.open.as_mut().filter(|o| o.key == key) {
                        o.read = Some(stamp);
                        let hunks = diff.as_ref().map_or(0, |d| d.hunks.len());
                        o.hunk = o.hunk.min(hunks.saturating_sub(1));
                        o.diff = Some(diff);
                    }
                }
                Msg::Grep { epoch, query, found } if epoch == self.epoch && query == self.search.ran => {
                    self.search.in_message = found;
                    self.search.start_over();
                }
                Msg::Done { epoch, act, result, state } if epoch == self.epoch => self.finish(&act, result, state),
                Msg::Picked(Ok(Some(p))) => self.open_repo(&p),
                Msg::Picked(Err(e)) => self.toast(false, "No folder dialog", &e),
                _ => {}
            }
        }
    }

    fn take_page(&mut self, load: u64, page: Result<Page, String>) {
        let Some(r) = self.repo.as_mut().filter(|r| r.load == load) else { return };
        match page {
            Ok(p) => {
                if r.fresh {
                    self.search.start_over();
                }
                r.take(p);
            }
            Err(e) => return self.toast(false, "Cannot read the history", &e),
        }
        if self.sel.is_none() && self.seek.is_none() {
            if r.wip {
                self.sel = Some(Sel::Wip);
            } else {
                self.seek = r.state.head.clone();
            }
        }
    }

    /// Starts the reads the screen needs next. One of each kind runs at a time.
    fn pump(&mut self, ctx: &egui::Context) {
        let Some(r) = &mut self.repo else { return };
        self.search.scan(&r.commits);
        if self.search.on() {
            r.want_more();
        }
        if !r.fresh
            && let Some(sha) = &self.seek
        {
            if r.places.contains_key(sha) {
                self.sel = self.seek.take().map(Sel::Commit);
                self.reveal = true;
            } else if r.done {
                self.seek = None;
            } else {
                r.want_more();
            }
        }
        if let Some(due) = self.search.due {
            let left = due.saturating_duration_since(Instant::now());
            if left.is_zero() {
                self.run_search();
            } else {
                ctx.request_repaint_after(left);
            }
        }
        self.read_details();
        self.read_diff();
    }

    fn read_details(&mut self) {
        let (Some(r), Some(Sel::Commit(sha))) = (&self.repo, &self.sel) else { return };
        if self.details_busy || self.details.as_ref().is_some_and(|d| d.0 == *sha) {
            return;
        }
        let Some(c) = r.commit(sha) else { return };
        let untracked = r.state.stashes.iter().find(|x| x.sha == *sha).and_then(|x| x.untracked.clone());
        let (git, epoch, sha, parent) = (r.git.clone(), self.epoch, sha.clone(), c.parents.first().cloned());
        self.details_busy = true;
        self.thread(move || {
            let details = repo::details(&git, &sha, parent.as_deref(), untracked.as_deref());
            Msg::Details { epoch, sha, details }
        });
    }

    fn read_diff(&mut self) {
        let (Some(r), Some(o)) = (&self.repo, &self.open) else { return };
        if self.diff_busy {
            return;
        }
        let (git, epoch, key) = (r.git.clone(), self.epoch, o.key.clone());
        match &o.key {
            FileKey::Commit(f) => {
                if o.read.is_some() {
                    return;
                }
                let f = f.clone();
                self.diff_busy = true;
                self.thread(move || Msg::Diff { epoch, key, stamp: 0, diff: repo::commit_diff(&git, &f) });
            }
            FileKey::Work { path, staged } => {
                let Some(c) = r.state.changes.iter().find(|c| c.path == *path) else { return };
                if o.read == Some(c.stamp) {
                    return;
                }
                let (c, staged) = (c.clone(), *staged);
                self.diff_busy = true;
                self.thread(move || Msg::Diff { epoch, key, stamp: c.stamp, diff: repo::work_diff(&git, &c, staged) });
            }
        }
    }

    // Selection

    pub fn select(&mut self, sel: Sel) {
        if self.sel.as_ref() != Some(&sel) {
            self.open = None;
        }
        self.sel = Some(sel);
        self.seek = None;
        self.focus = Focus::Graph;
    }

    /// Selects a commit and scrolls to it, also when it is not loaded yet.
    pub fn go_to(&mut self, sha: &str) {
        self.select(Sel::Commit(sha.into()));
        self.seek = Some(sha.into());
    }

    pub fn selected_commit(&self) -> Option<&Commit> {
        match (&self.repo, &self.sel) {
            (Some(r), Some(Sel::Commit(sha))) => r.commit(sha),
            _ => None,
        }
    }

    pub fn move_row(&mut self, step: isize) {
        let Some(r) = self.repo.as_ref().filter(|r| r.rows() > 0) else { return };
        let last = r.rows() as isize - 1;
        let row = match self.sel.as_ref().and_then(|s| r.row_of(s)) {
            Some(i) => (i as isize).saturating_add(step).clamp(0, last) as usize,
            None => 0,
        };
        let sel = r.commit_at(row).map_or(Sel::Wip, |c| Sel::Commit(c.sha.clone()));
        self.select(sel);
        self.reveal = true;
    }

    /// The uncommitted files in the order the lists show them: conflicts, changed, staged.
    pub fn work_files(&self) -> [Vec<(&repo::Change, Kind)>; 3] {
        let Some(r) = &self.repo else { return Default::default() };
        let c = &r.state.changes;
        let unstaged = || c.iter().filter_map(|c| c.unstaged.map(|k| (c, k)));
        [
            unstaged().filter(|f| f.1 == Kind::Conflict).collect(),
            unstaged().filter(|f| f.1 != Kind::Conflict).collect(),
            c.iter().filter_map(|c| c.staged.map(|k| (c, k))).collect(),
        ]
    }

    /// The files of the right panel, top to bottom.
    pub fn files(&self) -> Vec<FileKey> {
        match &self.sel {
            Some(Sel::Commit(sha)) => match &self.details {
                Some((s, Ok(d))) if s == sha => d.files.iter().cloned().map(FileKey::Commit).collect(),
                _ => Vec::new(),
            },
            Some(Sel::Wip) => {
                let lists = self.work_files();
                let key = |(i, list): (usize, &Vec<(&repo::Change, Kind)>)| {
                    let keys = list.iter().map(|f| FileKey::Work { path: f.0.path.clone(), staged: i == 2 });
                    keys.collect::<Vec<_>>()
                };
                lists.iter().enumerate().flat_map(key).collect()
            }
            None => Vec::new(),
        }
    }

    pub fn open_file(&mut self, key: FileKey) {
        self.focus = Focus::Files;
        if self.open.as_ref().is_some_and(|o| o.key == key) {
            return;
        }
        self.file_at = self.files().iter().position(|k| *k == key).unwrap_or(0);
        self.open = Some(OpenFile { key, diff: None, read: None, hunk: 0, reveal: false, page: 0.0 });
    }

    pub fn move_file(&mut self, step: isize) {
        let files = self.files();
        if files.is_empty() {
            return;
        }
        let at = self.open.as_ref().and_then(|o| files.iter().position(|k| *k == o.key));
        let next = at.map_or(0, |i| (i as isize).saturating_add(step).clamp(0, files.len() as isize - 1) as usize);
        self.open_file(files[next].clone());
        self.reveal = true;
    }

    /// Selects the next or previous hunk. Past the last one it goes on to the next file.
    pub fn move_hunk(&mut self, step: isize) {
        let Some(o) = &mut self.open else { return };
        let Some(Ok(d)) = &o.diff else { return };
        let next = o.hunk as isize + step;
        if next < 0 || next >= d.hunks.len() as isize {
            return self.move_file(step);
        }
        o.hunk = next as usize;
        o.reveal = true;
    }

    // Search

    /// Runs the query a moment after the last key press.
    pub fn query_changed(&mut self) {
        self.search.due = Some(Instant::now() + SEARCH_DELAY);
    }

    fn run_search(&mut self) {
        self.search.due = None;
        let q = self.search.query.trim().to_lowercase();
        if q == self.search.ran {
            return;
        }
        let s = &mut self.search;
        s.ran = q.clone();
        s.in_message.clear();
        s.start_over();
        let Some(r) = self.repo.as_ref().filter(|_| q.len() >= 2) else { return };
        let (git, state, epoch) = (r.git.clone(), r.state.clone(), self.epoch);
        self.thread(move || {
            let found = repo::grep(&git, &state, &q).unwrap_or_default();
            Msg::Grep { epoch, query: q, found }
        });
    }

    pub fn clear_search(&mut self) {
        self.search = Search::default();
    }

    /// Goes to the next hit below the selected row, or above it, and starts over at the end.
    pub fn next_hit(&mut self, down: bool) {
        self.run_search();
        let Some(r) = &self.repo else { return };
        self.search.scan(&r.commits);
        let hits = &self.search.hits;
        let at = self.selected_commit().and_then(|c| r.places.get(&c.sha));
        let next = match at {
            None => hits.first(),
            Some(i) if down => hits.iter().find(|h| *h > i).or(hits.first()),
            Some(i) => hits.iter().rfind(|h| *h < i).or(hits.last()),
        };
        if let Some(i) = next {
            let sha = r.commits[*i].sha.clone();
            self.go_to(&sha);
        }
    }

    // Changing

    pub fn run(&mut self, act: Act) {
        let Some(r) = &self.repo else { return };
        if self.busy.is_some() {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.busy = Some(Busy { label: act.doing(), can_stop: act.can_stop(), cancel: cancel.clone() });
        let (git, state, epoch) = (r.git.clone(), r.state.clone(), self.epoch);
        self.thread(move || {
            let result = actions::run(&git, &state, &act, &cancel);
            Msg::Done { epoch, act: Box::new(act), result, state: repo::state(&git) }
        });
    }

    pub fn stop(&mut self) {
        if let Some(b) = self.busy.as_ref().filter(|b| b.can_stop) {
            b.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn finish(&mut self, act: &Act, result: Result<Outcome, String>, state: Result<State, String>) {
        self.busy = None;
        self.read += 1;
        self.read_at = Instant::now();
        let state = match state {
            Ok(s) => s,
            Err(e) => return self.toast(false, "Cannot read the repository", &e),
        };
        let stopped_before = self.repo.as_ref().is_some_and(|r| r.state.pending.is_some());
        let conflicts = state.changes.iter().filter(|c| c.unstaged == Some(Kind::Conflict)).count();
        let pending = state.pending.is_some();
        let head = state.head.clone();
        let moved = self.repo.as_ref().is_some_and(|r| r.state.head != head);
        self.apply(state);
        match result {
            Ok(Outcome::Done(text)) => {
                if matches!(act, Act::Commit(_)) {
                    self.message.clear();
                    self.ctx.memory_mut(|m| m.surrender_focus(egui::Id::unique(crate::keys::MESSAGE_ID)));
                }
                let stays = matches!(act, Act::Commit(_)) && self.repo.as_ref().is_some_and(Repo::dirty);
                if moved
                    && !stays
                    && let Some(h) = head
                {
                    self.go_to(&h);
                }
                if !text.is_empty() {
                    self.toast(true, &text, "");
                }
            }
            Ok(Outcome::Diverged) => self.ask_diverged(),
            Err(e) if e == "Stopped" => self.toast(false, "Stopped", ""),
            // The work is not lost: git waits for the person to solve the conflicts.
            Err(_) if conflicts > 0 && (!stopped_before || matches!(act, Act::Continue(_))) => {
                self.select(Sel::Wip);
                self.reveal = true;
                let n = crate::format::count(conflicts, "file");
                let next = if pending { "Fix and stage them, then press Continue" } else { "Fix and stage them" };
                self.toast(false, &format!("Conflicts in {n}"), next);
            }
            Err(e) if matches!(act, Act::Push { .. }) && e.contains("[rejected]") => self.ask_behind(),
            Err(e)
                if ["would be overwritten", "unstaged changes", "uncommitted changes"]
                    .iter()
                    .any(|s| e.contains(s)) =>
            {
                self.ask_in_the_way(act.doing(), &e);
            }
            Err(text) => self.modal = Some(Modal::Error { title: format!("{} failed", act.doing()), text }),
        }
    }

    /// Stages or unstages the open file.
    pub fn toggle_file(&mut self, path: &str, staged: bool) {
        if staged {
            let orig = self.repo.as_ref().and_then(|r| r.state.changes.iter().find(|c| c.path == path));
            let mut paths = vec![path.to_string()];
            paths.extend(orig.and_then(|c| c.orig.clone()));
            self.run(Act::Unstage(paths));
        } else {
            self.stage(vec![path.to_string()]);
        }
    }

    /// Everything in one list. Files in conflict stay, because staging one says it is solved.
    pub fn toggle_all(&mut self, staged: bool) {
        let list = &self.work_files()[if staged { 2 } else { 1 }];
        let paths = list.iter().flat_map(|(c, _)| [Some(c.path.clone()), c.orig.clone().filter(|_| staged)]);
        let paths: Vec<String> = paths.flatten().collect();
        if !paths.is_empty() {
            self.run(if staged { Act::Unstage(paths) } else { Act::Stage(paths) });
        }
    }

    pub fn toggle_hunk(&mut self, i: usize) {
        let Some(OpenFile { key: FileKey::Work { path, staged }, diff: Some(Ok(d)), read, .. }) = &self.open else {
            return;
        };
        let change = self.repo.as_ref().and_then(|r| r.state.changes.iter().find(|c| c.path == *path));
        // An old diff would stage lines that are not there any more.
        if !can_split(d, change, *staged) || change.map(|c| c.stamp) != *read || i >= d.hunks.len() {
            return;
        }
        self.run(Act::Hunk { patch: d.patch(i, *staged), undo: *staged });
    }

    pub fn commit(&mut self) {
        let [conflicts, _, staged] = self.work_files();
        let (conflicts, staged) = (conflicts.len(), staged.len());
        if conflicts > 0 {
            self.toast(false, "There are conflicts", "Fix and stage those files first");
        } else if staged == 0 {
            self.toast(false, "Nothing is staged", "Stage the files or hunks to commit");
        } else if self.message.trim().is_empty() {
            self.focus_message = true;
        } else {
            self.run(Act::Commit(self.message.clone()));
        }
    }

    // Look

    pub fn toast(&mut self, ok: bool, title: &str, detail: &str) {
        self.toast = Some(Toast { ok, title: title.into(), detail: detail.into(), at: Instant::now() });
    }

    pub fn system_palette(&self, ctx: &egui::Context) -> Palette {
        self.system_palette.unwrap_or_else(|| match ctx.system_theme() {
            Some(egui::Theme::Light) => Palette::RosePineDawn,
            _ => Palette::RosePine,
        })
    }

    pub fn system_detected(&self) -> bool {
        self.system_palette.is_some()
    }

    pub fn set_theme(&mut self, c: Choice) {
        self.settings.theme = c;
        self.save();
    }

    pub fn set_crash_reports(&mut self, on: bool) {
        self.settings.crash_reports = on;
        self.save();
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
        egui::Area::new(Id::unique("toast"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -44.0 + 8.0 * (1.0 - enter)))
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_opacity(alpha);
                parts::float_frame(t).inner_margin(Margin { left: 14, right: 16, top: 10, bottom: 10 }).show(
                    ui,
                    |ui| {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                            let (ic, c) = if toast.ok { (Icon::Check, t.foam) } else { (Icon::X, t.love) };
                            parts::icon(ui.painter(), r.center(), ic, 15.0, c);
                            let title = egui::RichText::new(&toast.title).font(theme::font(W::SemiBold, 13.0));
                            ui.label(title.color(t.text));
                            if !toast.detail.is_empty() {
                                let d = egui::RichText::new(&toast.detail).font(theme::font(W::Medium, 12.0));
                                ui.label(d.color(t.subtle));
                            }
                        });
                    },
                );
            });
    }

    /// The rows near the end of the loaded history are on screen.
    pub fn near_end(&mut self, last_row: usize) {
        if let Some(r) = &mut self.repo
            && last_row + AHEAD > r.rows()
        {
            r.want_more();
        }
    }
}

/// Only a plain change of a file has hunks to stage one by one. A new, moved or deleted file goes whole.
pub fn can_split(d: &Diff, change: Option<&repo::Change>, staged: bool) -> bool {
    let kind = change.and_then(|c| if staged { c.staged } else { c.unstaged });
    d.splits && kind == Some(Kind::Modified)
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let palette = match self.settings.theme {
            Choice::Fixed(p) => p,
            Choice::System => self.system_palette(&ctx),
        };
        let t = palette.theme();
        if self.applied != Some(t) {
            let v = t.visuals();
            ctx.set_visuals_of(egui::Theme::Dark, v.clone());
            ctx.set_visuals_of(egui::Theme::Light, v);
            self.applied = Some(t);
        }
        crate::theme::window::title_bar(ui, &t, "Bough");
        self.take_messages();
        self.poll(&ctx);
        let dropped = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()));
        if let Some(p) = dropped.filter(|p| !p.as_os_str().is_empty()) {
            self.open_repo(&p);
        }
        self.keys(&ctx);
        self.pump(&ctx);
        egui::Frame::NONE.fill(t.base).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            views::show(ui, &t, self);
        });
        views::modal::show(&ctx, &t, self);
        if self.theme_menu {
            views::theme_menu::show(&ctx, &t, self);
        }
        self.bug.show(&ctx, &t);
        self.show_toast(&ctx, &t);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(dir) = &self.demo {
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
}
