use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Key as K, Margin, Modifiers, Ui};
use soroi_desktop_terminal::CodeEditor;

use crate::accounts::{self, Account};
use crate::claude::{self, Answer, Run, Spec};
use crate::cleanup;
use crate::model::{Column, Kind, Look, Need, Open, Outcome, Step, Task};
use crate::settings::{CLEANUP_DAYS, EFFORTS, MODELS, MODES, Settings};
use crate::store::{self, Board, Usage};
use crate::theme::{self, Choice, Palette, Theme};
use crate::ticket::{Issue, State};
use crate::{demo, format, views};

#[derive(Default)]
pub struct Options {
    pub theme: Option<Choice>,
    pub demo: bool,
    /// Opens this task's view, for screenshots.
    pub open: Option<u64>,
    pub new: bool,
    /// Starts with the limit resets open, for screenshots.
    pub resets: bool,
    /// Starts on the Stats screen, for screenshots.
    pub stats: bool,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Options, String> {
        let mut o = Options::default();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            let mut value = || it.next().cloned().ok_or(format!("{a} needs a value"));
            match a.as_str() {
                "--theme" => o.theme = Some(Choice::from_key(&value()?).ok_or("unknown theme")?),
                "--open" => o.open = Some(value()?.parse().map_err(|_| "--open needs a task number")?),
                "--new" => o.new = true,
                "--resets" => o.resets = true,
                "--stats" => o.stats = true,
                "--demo" => o.demo = true,
                _ => return Err(format!("unknown argument {a}")),
            }
        }
        Ok(o)
    }
}

/// The task numbers of an inbox file from `--archive` or `--done`, and true for done.
fn close_request(v: &serde_json::Value) -> Option<(Vec<u64>, bool)> {
    let ids = |k: &str| v.get(k)?.as_array().map(|a| a.iter().filter_map(serde_json::Value::as_u64).collect());
    ids("archive").map(|i| (i, false)).or_else(|| ids("done").map(|i| (i, true)))
}

/// A page key in the chat or on the board.
#[derive(Clone, Copy)]
pub enum Page {
    Up,
    Down,
    Top,
    End,
}

/// PgUp and PgDn step half a page. With Ctrl they go to the top and the end.
fn page_key(ctx: &egui::Context) -> Option<Page> {
    [
        (K::PageUp, Modifiers::NONE, Page::Up),
        (K::PageDown, Modifiers::NONE, Page::Down),
        (K::PageUp, Modifiers::COMMAND, Page::Top),
        (K::PageDown, Modifiers::COMMAND, Page::End),
    ]
    .into_iter()
    .find(|(k, m, _)| take(ctx, *k, *m))
    .map(|(_, _, p)| p)
}

impl Page {
    /// The new scroll offset, from the old offset, the view height and the content height.
    /// A step is half a page, like in the chat, so the line you read stays in view.
    pub fn offset(self, (offset, view, content): (f32, f32, f32)) -> f32 {
        let page = (view / 2.0).max(60.0);
        let to = match self {
            Page::Up => offset - page,
            Page::Down => offset + page,
            Page::Top => 0.0,
            Page::End => content,
        };
        to.clamp(0.0, (content - view).max(0.0))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Board,
    Task(u64),
    Stats,
}

pub struct NewForm {
    pub prompt: String,
    /// The account name. Tab steps through the accounts.
    pub account: String,
    pub error: Option<String>,
    pub focus: bool,
    /// Images pasted into the prompt, in paste order. `[Image #N]` in the prompt names one.
    pub images: Vec<std::path::PathBuf>,
}

/// The `/` picker's rows. `note` says why there are none yet.
pub struct SkillMenu {
    pub skills: Vec<crate::skills::Skill>,
    pub note: Option<String>,
    pub selected: usize,
}

/// The search field above the board while it is open.
pub struct SearchForm {
    pub query: String,
    /// The hits for `found_for`, by task.
    hits: HashMap<u64, crate::search::Hit>,
    /// The query and the number of tasks at the last search.
    found_for: (String, usize),
    /// The card selected before the search, to go back to.
    was: Option<u64>,
}

#[derive(Default)]
pub struct FindForm {
    pub query: String,
    pub found_for: String,
    pub at: usize,
    pub count: usize,
    pub step: isize,
    pub from: f32,
    pub focus: bool,
}

pub struct Rename {
    pub id: u64,
    pub title: String,
    pub focus: bool,
}

/// The settings view while it is open. Its rows are the `*_ROW` constants.
pub struct SettingsForm {
    pub folder: String,
    pub account: String,
    /// Your names for the logins, by login name.
    pub names: BTreeMap<String, String>,
    pub mode: String,
    pub model: String,
    pub effort: String,
    pub claude: String,
    pub cleanup_days: u32,
    pub close_tickets: bool,
    pub theme: Choice,
    pub crash_reports: bool,
    pub row: usize,
    /// Puts the cursor in the row's field on the next frame.
    pub focus: bool,
    pub error: Option<String>,
}

/// The limit resets view while it is open. The resets come from `App::resets`.
pub struct ResetsForm {
    /// The login, as an index in `App::accounts`.
    pub row: usize,
    /// Per login: what Claude Code keeps in `.claude.json`. Read when the view opens.
    pub cached: Vec<crate::resets::Cached>,
    pub message: Option<String>,
}

/// The Stats screen's data. Token reading runs on its own thread and keeps what it read.
#[derive(Default)]
pub struct StatsView {
    pub range: Option<crate::stats::Range>,
    pub records: Vec<crate::history::Record>,
    pub rows: Vec<crate::tokens::Row>,
    sessions: Vec<crate::tokens::Session>,
    /// True until the first read of Claude Code's logs ends.
    pub reading: bool,
    /// When the last read started. None: never.
    at: Option<Instant>,
    busy: bool,
    /// None until the first read loads the saved counts.
    scanner: std::sync::Arc<std::sync::Mutex<Option<crate::tokens::Scanner>>>,
    rx: Option<Receiver<(Vec<crate::tokens::Row>, Vec<crate::tokens::Session>)>>,
}

impl StatsView {
    pub fn range(&self) -> crate::stats::Range {
        self.range.unwrap_or(crate::stats::Range::Week)
    }
}

/// The sub-agents of one task while their view is open.
pub struct AgentsForm {
    pub task: u64,
    /// The selected agent, as an index in `Task::agents`.
    pub row: usize,
}

pub enum Editor {
    Nib,
    Default(CodeEditor),
}

impl Editor {
    fn look(&self, worktree: std::path::PathBuf) -> Option<Look> {
        let base = crate::sweep::diff_base(&worktree)?;
        let name = format!("Code changes in {}", format::folder_name(&worktree));
        let (kind, open) = match self {
            Editor::Nib => ("Diff in Nib".into(), Open::Window(format!("nib --review {base}"), worktree)),
            Editor::Default(app) => {
                let line = app.command(&crate::resets::quote(&worktree.to_string_lossy()));
                let open = if app.terminal { Open::Terminal(line) } else { Open::Window(line, worktree) };
                (format!("Folder in {}", app.name), open)
            }
        };
        Some(Look { name, kind, detail: String::new(), open })
    }
}

pub struct LooksForm {
    pub task: u64,
    pub looks: Vec<Look>,
    pub row: usize,
}

/// The MCP servers view while it is open. The servers come from `App::mcp`.
pub struct McpForm {
    pub row: usize,
    pub query: Option<String>,
    /// The "add a server" line while you type it.
    pub adding: Option<String>,
    /// The server Del asked about. A second Del on it removes it.
    pub confirm_remove: Option<String>,
    pub message: Option<crate::mcp::Note>,
    pub focus: bool,
    /// Scrolls the list to the selected row on the next frame.
    pub scroll: bool,
    /// A server to select once the list has it, like the one you just added.
    pub select: Option<String>,
}

pub const FOLDER_ROW: usize = 0;
pub const ACCOUNT_ROW: usize = 1;
pub const NAME_ROW: usize = 2;
pub const MODE_ROW: usize = 3;
pub const MODEL_ROW: usize = 4;
pub const EFFORT_ROW: usize = 5;
pub const PROGRAM_ROW: usize = 6;
pub const CLEANUP_ROW: usize = 7;
pub const TICKETS_ROW: usize = 8;
pub const THEME_ROW: usize = 9;
pub const CRASH_ROW: usize = 10;
pub const SETTINGS_ROWS: usize = 11;
/// A stop that Claude Code does not answer with a result in this time ends the process.
const STOP_WAIT: Duration = Duration::from_secs(5);
/// Claude Code's own words when it resumes a cut-off turn.
const RESUME: &str = "Continue from where you left off.";
const RESUMED: &str = "Resumed";

/// Rows picked with Left and Right. The others are text fields.
pub fn is_picker(row: usize) -> bool {
    !matches!(row, FOLDER_ROW | NAME_ROW | PROGRAM_ROW)
}

/// The value after `cur` in `list`, `d` steps on, wrapping. A value not in the list goes to the first.
fn step<T: Clone + PartialEq>(list: &[T], cur: &T, d: isize) -> T {
    let n = list.len() as isize;
    let i = list.iter().position(|x| x == cur).map_or(0, |i| (i as isize + d).rem_euclid(n));
    list[i as usize].clone()
}

pub fn themes() -> Vec<Choice> {
    std::iter::once(Choice::System).chain(Palette::ALL.map(Choice::Fixed)).collect()
}

pub struct App {
    pub board: Board,
    runs: HashMap<u64, Run>,
    tx: Sender<(u64, claude::Event)>,
    rx: Receiver<(u64, claude::Event)>,
    pub settings: Settings,
    pub selected: Option<u64>,
    pub screen: Screen,
    pub new: Option<NewForm>,
    pub rename: Option<Rename>,
    pub search: Option<SearchForm>,
    pub find: Option<FindForm>,
    pub settings_form: Option<SettingsForm>,
    pub bug: soroi_desktop_report::BugDialog,
    pub mcp_form: Option<McpForm>,
    pub resets_form: Option<ResetsForm>,
    pub stats: StatsView,
    pub agents_form: Option<AgentsForm>,
    pub looks_form: Option<LooksForm>,
    pub editor: Option<Editor>,
    /// The Claude Code process that lists the MCP servers. It stays after the view closes only
    /// while a sign-in waits for the browser.
    pub mcp: Option<crate::mcp::Manager>,
    /// Unsent replies per task.
    pub drafts: HashMap<u64, String>,
    /// Skill lists for the `/` picker, per login and folder.
    pub skills: crate::skills::Catalog,
    /// The picker's selected row and the word it was picked for. A new word selects the first row.
    pub skill_pick: (usize, String),
    /// The text Esc closed the picker on. It stays closed until the text changes.
    skill_hidden: Option<String>,
    /// The picker was on screen in the last frame. egui drops the cursor on Esc before the keys run,
    /// so Esc can only find the picker this way.
    pub skill_shown: bool,
    pub focus_reply: bool,
    /// A permission question came in for the open task: leave the reply box so y, a and d work.
    blur_reply: bool,
    /// The Claude Code logins, found at start and when Settings are saved.
    pub accounts: Vec<Account>,
    home: std::path::PathBuf,
    /// Tasks whose login said it is over its limit during this turn.
    limited: HashSet<u64>,
    /// The transcript's scroll position, view height and content height, from the last frame.
    pub log_view: (f32, f32, f32),
    /// How many columns the board shows side by side: 4, or fewer in a narrow window.
    pub per_row: usize,
    /// A scroll position for the transcript to jump to on the next frame.
    pub log_scroll: Option<f32>,
    /// A PgUp or PgDn on the board, for the next frame. It scrolls the selected card's column.
    pub board_page: Option<Page>,
    /// Each board scroll area's position, view height and content height, from the last frame.
    pub board_views: HashMap<&'static str, (f32, f32, f32)>,
    /// The live graph in the Done column.
    pub graph: crate::graph::Graph,
    /// The demo's last made-up step, so its graph moves.
    demo_beat: u64,
    /// The transcript follows new text, because you are at its end.
    pub log_follow: bool,
    /// Which sent message the reply box shows while you go through them with Up and Down.
    history_at: Option<(u64, usize)>,
    /// The card last selected in each column, so Left and Right go back to it.
    last_in: HashMap<Column, u64>,
    /// The selected card, its column and the cards next to it there, nearest below first.
    /// When the card moves to another column, Left and Right go back to its neighbor.
    sel_at: Option<(u64, Column, Vec<u64>)>,
    /// The column Up or Down left past its end, while no card is selected. The next one goes to its other end.
    left: Option<Column>,
    /// Background wait commands per card. Claude goes on by itself when they end.
    waits: HashMap<u64, std::collections::HashSet<String>>,
    /// The status of a turn that ended to wait, until Claude goes on.
    waited: HashMap<u64, String>,
    /// Messages for a run that no longer takes them. They start a new run once the old one ends,
    /// so two Claude Code processes never work on one session.
    queued: HashMap<u64, Vec<String>>,
    /// Messages Claude Code has queued but not taken in yet, by uuid, oldest first. Up can still edit them.
    waiting: HashMap<u64, Vec<(String, String)>>,
    /// Uuids of waiting messages that Up asked Claude Code to drop.
    pulling: HashSet<String>,
    /// Images pasted into a task's reply box, in paste order. `[Image #N]` in the draft names one.
    pasted: HashMap<u64, Vec<std::path::PathBuf>>,
    /// When the inbox folder was last read.
    inbox_at: Option<Instant>,
    /// When Done was last checked for cards to clean up.
    sweep_at: Option<Instant>,
    /// The card Dispatch cleans up now, and the result when it ends.
    sweeping: Option<u64>,
    sweep_rx: Receiver<(u64, crate::sweep::Report)>,
    sweep_tx: Sender<(u64, crate::sweep::Report)>,
    /// Claude's reply after it set a done card's issue to Done.
    ticket_rx: Receiver<(u64, Issue)>,
    ticket_tx: Sender<(u64, Issue)>,
    /// Done cards whose issue Dispatch sets to Done now.
    closing: HashSet<u64>,
    /// When each chat's worktrees were last read from its transcript.
    worktrees_at: HashMap<u64, Instant>,
    worktrees_rx: Receiver<(u64, Vec<String>)>,
    worktrees_tx: Sender<(u64, Vec<String>)>,
    /// Preview pictures by file path. None: the file is not a PNG Dispatch can show.
    previews: HashMap<String, Option<egui::TextureHandle>>,
    /// Usage numbers from `/usage` checks, by login name.
    usage_rx: Receiver<(String, Usage)>,
    usage_tx: Sender<(String, Usage)>,
    /// When the last `/usage` check started. None: never.
    usage_at: Option<Instant>,
    /// The limit resets each login holds, by login name. Read with the usage checks.
    pub resets: HashMap<String, crate::resets::Resets>,
    resets_rx: Receiver<(String, crate::resets::Resets)>,
    resets_tx: Sender<(String, crate::resets::Resets)>,
    /// The newer Claude Code version on its release channel. None: up to date or not known.
    pub claude_update: Option<String>,
    /// True while `claude update` runs.
    pub updating: bool,
    update_rx: Receiver<Update>,
    update_tx: Sender<Update>,
    /// Logins that wait for you to sign in again in the browser.
    pub signing_in: HashSet<String>,
    /// When the last update check started. None: never.
    update_at: Option<Instant>,
    pub demo: bool,
    pub toast: Option<(String, Instant)>,
    pub scroll_to_selected: bool,
    /// Tasks the user stopped, with the time of the interrupt or the last kill. Their next result says "Stopped".
    stopping: HashMap<u64, Instant>,
    /// Runs whose end is no news: Dispatch ended them, or their last turn was stopped or failed.
    /// Claude Code exits with status 1 after such a turn.
    quiet_exit: HashSet<u64>,
    /// Runs Dispatch ended. A reply waits for the exit and starts a new process.
    ending: HashSet<u64>,
    /// Tasks whose turn Alt+Enter stopped, so Claude Code starts on your waiting messages at once.
    rushing: HashSet<u64>,
    dirty: bool,
    saved: Instant,
    /// tasks.json as this window last read or wrote it.
    disk: store::Stamp,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    ctx: egui::Context,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        views::markdown::install_font(&cc.egui_ctx);
        let mut settings = if opts.demo { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let home = dirs::home_dir().unwrap_or_default();
        let mut accounts = if opts.demo { demo::accounts() } else { accounts::find(&settings.accounts, &home) };
        if !opts.demo {
            accounts::apply_names(&mut accounts, &settings.names);
        }
        // Older settings files named the login by its folder.
        if settings.account.is_empty() && !settings.config_dir.is_empty() {
            let dir = format::expand(&settings.config_dir);
            if let Some(a) = accounts.iter().find(|a| a.dir.as_deref() == Some(dir.as_path())) {
                settings.account = a.name.clone();
            }
        }
        if opts.demo {
            settings.account = "claudep".into();
        }
        if !opts.demo {
            store::backup();
            watch_raise(&cc.egui_ctx);
        }
        let mut board = if opts.demo { demo::board() } else { store::load() };
        for t in board.tasks.iter_mut().filter(|_| !opts.demo) {
            let gone = !t.run.is_empty() && !std::path::Path::new(&t.run).join("out.jsonl").is_file();
            if gone {
                (t.run, t.run_offset) = (String::new(), 0);
            }
            if t.run.is_empty() && t.column == Column::Working {
                t.set(Column::NeedsYou, Need::Question, "Dispatch closed during this turn. Reply to go on.");
            }
            if t.run.is_empty() {
                t.ask = None;
            }
            // Cards from before Dispatch read the login's effort per model.
            if t.effort.is_empty() && !t.model.is_empty() && settings.effort.is_empty() {
                let find = |name: &str| accounts.iter().find(|a| a.name == name);
                let account = find(&t.account).or_else(|| find(&settings.account));
                t.effort = account.map(|a| a.effort(&t.model)).unwrap_or_default();
            }
            // Cards from before Dispatch counted context read it from their session.
            if t.context == 0
                && let Some(session) = &t.session
            {
                let find = |name: &str| accounts.iter().find(|a| a.name == name);
                let account = find(&t.account).or_else(|| find(&settings.account));
                let file = account.and_then(|a| a.session_file(session, &home));
                t.context = file.and_then(|f| accounts::last_context(&f)).unwrap_or_default();
            }
            // Cards from before Dispatch knew this error: find the job in the saved status.
            if t.job.is_empty()
                && let Some(job) = crate::model::background_job(&t.status)
            {
                t.status = held_by(&job);
                t.job = job;
            }
        }
        let windows: Vec<(String, String, u64)> = board
            .tasks
            .iter()
            .filter(|t| t.window > 0)
            .map(|t| (t.model.clone(), t.account.clone(), t.window))
            .collect();
        for t in board.tasks.iter_mut().filter(|t| t.window == 0) {
            t.window = windows.iter().find(|w| (&w.0, &w.1) == (&t.model, &t.account)).map(|w| w.2).unwrap_or_default();
        }
        let (tx, rx) = mpsc::channel();
        let (usage_tx, usage_rx) = mpsc::channel();
        let (update_tx, update_rx) = mpsc::channel();
        let (resets_tx, resets_rx) = mpsc::channel();
        let (sweep_tx, sweep_rx) = mpsc::channel();
        let (ticket_tx, ticket_rx) = mpsc::channel();
        let (worktrees_tx, worktrees_rx) = mpsc::channel();
        let mut app = App {
            board,
            runs: HashMap::new(),
            tx,
            rx,
            settings,
            selected: None,
            screen: Screen::Board,
            new: None,
            rename: None,
            search: None,
            find: None,
            settings_form: None,
            bug: Default::default(),
            mcp_form: None,
            resets_form: None,
            stats: StatsView::default(),
            agents_form: None,
            looks_form: None,
            editor: if soroi_desktop_terminal::installed("nib") {
                Some(Editor::Nib)
            } else {
                soroi_desktop_terminal::default_code_editor().map(Editor::Default)
            },
            mcp: None,
            drafts: HashMap::new(),
            focus_reply: false,
            blur_reply: false,
            accounts,
            home,
            limited: HashSet::new(),
            log_view: (0.0, 0.0, 0.0),
            per_row: Column::ALL.len(),
            log_scroll: None,
            board_page: None,
            board_views: HashMap::new(),
            graph: Default::default(),
            demo_beat: 0,
            log_follow: true,
            history_at: None,
            last_in: HashMap::new(),
            sel_at: None,
            left: None,
            waits: HashMap::new(),
            waited: HashMap::new(),
            queued: HashMap::new(),
            waiting: HashMap::new(),
            pulling: HashSet::new(),
            pasted: HashMap::new(),
            inbox_at: None,
            sweep_at: None,
            sweeping: None,
            sweep_rx,
            sweep_tx,
            ticket_rx,
            ticket_tx,
            closing: HashSet::new(),
            worktrees_at: HashMap::new(),
            worktrees_rx,
            worktrees_tx,
            previews: HashMap::new(),
            usage_rx,
            usage_tx,
            usage_at: None,
            resets: HashMap::new(),
            resets_rx,
            resets_tx,
            claude_update: None,
            updating: false,
            update_rx,
            update_tx,
            signing_in: HashSet::new(),
            update_at: None,
            demo: opts.demo,
            toast: None,
            scroll_to_selected: true,
            stopping: HashMap::new(),
            quiet_exit: HashSet::new(),
            ending: HashSet::new(),
            rushing: HashSet::new(),
            skills: Default::default(),
            skill_pick: (0, String::new()),
            skill_hidden: None,
            skill_shown: false,
            dirty: false,
            saved: Instant::now(),
            disk: if opts.demo { None } else { store::stamp() },
            system_palette: theme::detect_system(),
            applied: None,
            ctx: cc.egui_ctx.clone(),
        };
        app.follow_runs();
        app.selected = app.first_needing_you().or_else(|| app.visible().first().map(|t| t.id));
        if let Some(id) = opts.open.filter(|id| app.task(*id).is_some()) {
            app.open(id);
        }
        if opts.demo {
            app.resets = demo::resets();
        }
        if opts.new {
            app.open_new();
        }
        if opts.resets {
            app.open_resets(None);
        }
        if opts.stats {
            app.open_stats();
        }
        app
    }

    /// The open Settings view previews its theme before it is saved.
    pub fn palette(&self, ctx: &egui::Context) -> Palette {
        match self.settings_form.as_ref().map_or(self.settings.theme, |f| f.theme) {
            Choice::Fixed(p) => p,
            Choice::System => self.system_palette.unwrap_or_else(|| match ctx.system_theme() {
                Some(egui::Theme::Light) => Palette::RosePineDawn,
                _ => Palette::RosePine,
            }),
        }
    }

    pub fn say(&mut self, s: &str) {
        self.toast = Some((s.to_string(), Instant::now()));
    }

    pub fn visible(&self) -> Vec<&Task> {
        self.board.tasks.iter().filter(|t| !t.archived && !t.in_background(self.task(t.from))).collect()
    }

    /// The login new tasks use: the one named in Settings, else the first one found.
    pub fn default_account(&self) -> &Account {
        self.accounts.iter().find(|a| a.name == self.settings.account).unwrap_or(&self.accounts[0])
    }

    /// The task's login. A task with no account, or one that is gone, uses the default.
    pub fn account_of(&self, t: &Task) -> &Account {
        self.accounts.iter().find(|a| a.name == t.account).unwrap_or_else(|| self.default_account())
    }

    /// The picture of a PNG preview, loaded once.
    pub fn preview_image(&mut self, ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
        self.previews
            .entry(path.to_string())
            .or_insert_with(|| {
                let image = load_png(std::path::Path::new(path))?;
                Some(ctx.load_texture(path, image, egui::TextureOptions::LINEAR))
            })
            .clone()
    }

    pub fn open_preview(&mut self, id: u64) {
        let Some(t) = self.task(id) else { return };
        let worktrees = t.worktrees.iter().rev().filter_map(|w| self.editor.as_ref()?.look(w.into())).collect();
        let looks = crate::model::looks(&t.previews, worktrees);
        match looks.as_slice() {
            [] => self.say("Nothing to look at in this task yet"),
            [only] => self.open_look(id, only),
            _ => self.looks_form = Some(LooksForm { task: id, looks, row: 0 }),
        }
    }

    fn open_look(&mut self, id: u64, look: &Look) {
        let opened = match &look.open {
            Open::Preview(p) => {
                let shots = self.task(id).map(|t| t.previews.clone()).unwrap_or_default();
                return self.open_shot(id, p, &shots);
            }
            Open::Window(line, folder) => crate::resets::window(line, folder),
            Open::Terminal(line) => crate::resets::terminal(line).map(|_| ()),
        };
        match opened {
            Ok(()) => self.say(&format!("Opening {}", look.name)),
            Err(e) => self.say(&e),
        }
    }

    pub fn pick_look(&mut self, row: usize) {
        if let Some(f) = self.looks_form.take_if(|f| row < f.looks.len()) {
            self.open_look(f.task, &f.looks[row]);
        }
    }

    fn looks_keys(&mut self, ctx: &egui::Context) {
        let Some(f) = &mut self.looks_form else { return };
        let n = f.looks.len();
        if take(ctx, K::Escape, Modifiers::NONE)
            || take(ctx, K::P, Modifiers::NONE)
            || take(ctx, K::P, Modifiers::COMMAND)
        {
            self.looks_form = None;
            return;
        }
        for (k, d) in [(K::ArrowUp, n - 1), (K::K, n - 1), (K::ArrowDown, 1), (K::J, 1), (K::Tab, 1)] {
            if take(ctx, k, Modifiers::NONE) {
                f.row = (f.row + d) % n;
            }
        }
        let mut picked = take(ctx, K::Enter, Modifiers::NONE).then_some(f.row);
        for (i, k) in
            [K::Num1, K::Num2, K::Num3, K::Num4, K::Num5, K::Num6, K::Num7, K::Num8, K::Num9].into_iter().enumerate()
        {
            if take(ctx, k, Modifiers::NONE) || take(ctx, k, Modifiers::COMMAND) {
                picked = Some(i);
            }
        }
        drop_text(ctx);
        if let Some(row) = picked {
            self.pick_look(row);
        }
    }

    /// Opens one preview line of `shots`: an installed app with its own window directly, any other
    /// command in a terminal in the task's folder, a picture in a folder with only the pictures of
    /// `shots`, anything else in the browser or default app.
    pub fn open_shot(&mut self, id: u64, preview: &str, shots: &[String]) {
        let (name, p) = crate::model::split_preview(preview);
        let shown = format::line(name.unwrap_or(p), 60);
        if crate::model::is_command(p) {
            let cwd = self.task(id).map(|t| t.cwd.clone()).unwrap_or_default();
            if crate::model::opens_window(p) {
                match crate::resets::window(p, &cwd) {
                    Ok(()) => self.say(&format!("Opening {shown}")),
                    Err(e) => self.say(&e),
                }
                return;
            }
            // Your own shell runs it, so a PATH set in .bashrc works, like the one for pnpm.
            // The shell stays open after the command, so its output stays readable.
            let (cwd, command) = (crate::resets::quote(&cwd.to_string_lossy()), crate::resets::quote(p));
            let line = format!("cd {cwd} && \"${{SHELL:-sh}}\" -ic {command}; exec \"${{SHELL:-sh}}\"");
            match crate::resets::terminal(&line) {
                Ok(term) => self.say(&format!("Running {shown} in {term}")),
                Err(e) => self.say(&e),
            }
            return;
        }
        let at = crate::model::is_image(p).then(|| picture_set(id, p, shots)).flatten();
        views::markdown::open(&at.map_or(p.to_string(), |a| a.to_string_lossy().to_string()));
        self.say(&format!("Opening {shown}"));
    }

    /// Opens a terminal in the chat's newest worktree, or in the folder the chat started in when it has none.
    pub fn open_terminal(&mut self, id: u64) {
        let Some(t) = self.task(id) else { return };
        let worktree = t.worktrees.iter().rev().map(std::path::PathBuf::from).find(|w| w.is_dir());
        let dir = worktree.unwrap_or_else(|| t.cwd.clone());
        let line = format!("cd {} && exec \"${{SHELL:-sh}}\"", crate::resets::quote(&dir.to_string_lossy()));
        match crate::resets::terminal(&line) {
            Ok(term) => self.say(&format!("Opening {} in {term}", format::tilde(&dir))),
            Err(e) => self.say(&e),
        }
    }

    pub fn usage(&self, account: &str) -> Option<Usage> {
        self.board.limits.get(account).copied()
    }

    /// Moves the task to the next login. The session goes along, so the next reply resumes it there.
    pub fn switch_account(&mut self, id: u64) {
        if self.accounts.len() < 2 {
            self.say("Only one Claude Code login found");
            return;
        }
        if self.in_turn(id) {
            self.say("Claude still works on it. Stop it first (x, Ctrl X in the task).");
            return;
        }
        // Claude Code runs on one login, so the next reply starts a new process on the other one.
        self.end_run(id);
        let Some(t) = self.task(id) else { return };
        let from = self.account_of(t).clone();
        let to = step(&self.accounts, &from, 1);
        let session = t.live_session().cloned();
        let carried =
            self.demo || session.as_deref().is_none_or(|s| accounts::carry_session(s, &from, &to, &self.home));
        let Some(t) = self.task_mut(id) else { return };
        t.account = to.name.clone();
        t.push(Kind::Note, &format!("Moved to {}", to.shown()));
        if !carried {
            if t.cleanup {
                t.cleanup_session = None;
            } else {
                t.session = None;
            }
            t.push(Kind::Note, "The session file is gone, so the next turn starts a new session");
        }
        if t.need == Need::Failed && t.status.contains("usage limit") {
            t.set(Column::NeedsYou, Need::Question, &format!("Moved to {}. Reply to go on.", to.shown()));
        }
        self.say(&format!("Runs on {} now", to.shown()));
    }

    pub fn task(&self, id: u64) -> Option<&Task> {
        self.board.tasks.iter().find(|t| t.id == id)
    }

    fn task_mut(&mut self, id: u64) -> Option<&mut Task> {
        self.dirty = true;
        self.board.tasks.iter_mut().find(|t| t.id == id)
    }

    pub fn running(&self, id: u64) -> bool {
        self.runs.contains_key(&id) || (self.demo && self.task(id).is_some_and(|t| t.column == Column::Working))
    }

    /// Claude works on the card now. Claude Code can stay alive after a turn, for example to keep a
    /// dev server running, so a live run alone does not mean work.
    pub fn working(&self, id: u64) -> bool {
        self.running(id) && self.task(id).is_some_and(|t| t.column == Column::Working)
    }

    /// Claude is in a turn: it works, waits on your answer to a permission question, or has a
    /// message of yours to answer. A run that only keeps background commands alive is not.
    pub fn in_turn(&self, id: u64) -> bool {
        self.working(id)
            || self.task(id).is_some_and(|t| t.ask.is_some() && self.running(id))
            || self.runs.get(&id).is_some_and(|r| r.busy())
    }

    /// The cards of one column, top first. The order changes only when a card comes or goes, never
    /// while Claude works: Working and Needs you put the oldest on top, Done the newest.
    /// The search's hits by task, while its field has words.
    pub fn hits(&self) -> Option<&HashMap<u64, crate::search::Hit>> {
        self.search.as_ref().filter(|f| !f.query.trim().is_empty()).map(|f| &f.hits)
    }

    /// The tasks the board shows: all open ones, or the search's hits, archived ones too.
    fn shown(&self) -> Vec<&Task> {
        match self.hits() {
            Some(hits) => self.board.tasks.iter().filter(|t| hits.contains_key(&t.id)).collect(),
            None => self.visible(),
        }
    }

    /// The cards of one column on the board. Archived hits go under the Done cards.
    pub fn column(&self, c: Column) -> Vec<&Task> {
        let of = |t: &Task| if t.archived { Column::Done } else { t.column };
        let mut v: Vec<&Task> = self.shown().into_iter().filter(|t| of(t) == c).collect();
        match c {
            Column::Working => v.sort_by_key(|t| (t.entered, t.id)),
            // The newest card on top, so a task that just needs you is the first you see.
            Column::NeedsYou | Column::Done => {
                v.sort_by_key(|t| (t.archived, std::cmp::Reverse(t.entered), std::cmp::Reverse(t.id)))
            }
        }
        v
    }

    fn first_needing_you(&self) -> Option<u64> {
        self.column(Column::NeedsYou).first().map(|t| t.id)
    }

    pub fn place(&self, id: u64) -> Option<(usize, usize)> {
        Column::ALL
            .iter()
            .enumerate()
            .find_map(|(ci, c)| self.column(*c).iter().position(|t| t.id == id).map(|row| (ci, row)))
    }

    /// The columns that show cards. The live graph takes the place of the Done cards.
    fn card_columns(&self) -> &'static [Column] {
        if self.graph_on() { &[Column::Working, Column::NeedsYou] } else { &Column::ALL }
    }

    /// A search shows the Done cards in place of the live graph.
    pub fn graph_on(&self) -> bool {
        self.settings.done_graph && self.hits().is_none()
    }

    /// Keeps the graph going on every screen, once the board has shown it.
    fn tick_graph(&mut self, now: f64) {
        if self.graph.rows > 0 {
            let mut g = std::mem::take(&mut self.graph);
            g.tick(now, &self.visible());
            self.graph = g;
        }
    }

    pub fn toggle_graph(&mut self) {
        self.settings.done_graph = !self.settings.done_graph;
        if !self.demo {
            self.settings.save();
        }
    }

    fn move_selection(&mut self, dc: isize, dr: isize) {
        let columns = self.card_columns();
        let at = self.selected.and_then(|id| self.place(id));
        let left = self.left.filter(|c| !self.column(*c).is_empty());
        let left = left.and_then(|c| columns.iter().position(|x| *x == c)).map(|ci| (ci, 0));
        let Some((ci, row)) = at.or(left) else {
            self.selected = columns.iter().find_map(|c| self.column(*c).first().map(|t| t.id));
            return;
        };
        // A done card picked in the graph has no row, so any arrow goes back to the cards.
        let (dc, dr) = if ci < columns.len() { (dc, dr) } else { (-1, 0) };
        let narrow = self.per_row < Column::ALL.len();
        if dr != 0 && at.is_none() {
            // A narrow board has columns under each other, so its other end is the first or last card of all.
            let round = if narrow { columns } else { &columns[ci..=ci] };
            let cards: Vec<u64> = round.iter().flat_map(|c| self.column(*c)).map(|t| t.id).collect();
            self.selected = if dr > 0 { cards.first() } else { cards.last() }.copied();
        } else if dr != 0 {
            let col = self.column(Column::ALL[ci]);
            let r = row as isize + dr;
            if (0..col.len() as isize).contains(&r) {
                self.selected = Some(col[r as usize].id);
            } else {
                // A narrow board has columns under each other: go on to the next one down or up.
                let step = self.per_row.max(1) as isize * dr.signum();
                let mut c = ci as isize + step;
                let mut found = None;
                while narrow && (0..columns.len() as isize).contains(&c) {
                    let next = self.column(Column::ALL[c as usize]);
                    found = if dr > 0 { next.first() } else { next.last() }.map(|t| t.id);
                    if found.is_some() {
                        break;
                    }
                    c += step;
                }
                // Past the end: select no card first, so you notice the end before you jump to the other one.
                self.selected = found;
                if found.is_none() {
                    self.left = Some(Column::ALL[ci]);
                    return;
                }
            }
        } else {
            if let Some(id) = self.selected {
                self.last_in.insert(Column::ALL[ci], id);
            }
            let mut c = ci as isize + dc;
            while (0..columns.len() as isize).contains(&c) {
                let to = Column::ALL[c as usize];
                let col = self.column(to);
                if !col.is_empty() {
                    // Back to the card you left in that column; a new column takes the same row.
                    let back = self.last_in.get(&to).filter(|id| col.iter().any(|t| t.id == **id));
                    self.selected = Some(back.copied().unwrap_or(col[row.min(col.len() - 1)].id));
                    break;
                }
                c += dc;
            }
        }
        self.scroll_to_selected = true;
    }

    fn track_selection(&mut self) {
        let Some((id, ci, row)) = self.selected.and_then(|id| self.place(id).map(|(ci, row)| (id, ci, row))) else {
            self.sel_at = None;
            return;
        };
        self.left = None;
        let now = Column::ALL[ci];
        if let Some((was_id, was, near)) = self.sel_at.take()
            && was_id == id
            && was != now
        {
            let col = self.column(was);
            let next = near.into_iter().find(|n| col.iter().any(|t| t.id == *n));
            if let Some(n) = next {
                self.last_in.insert(was, n);
            }
            // The live graph has no done cards, so the selection stays with the cards you can see.
            if now == Column::Done && self.graph_on() {
                let first = || self.card_columns().iter().rev().find_map(|c| self.column(*c).first().map(|t| t.id));
                if let Some(n) = next.or_else(first) {
                    self.selected = Some(n);
                    self.scroll_to_selected = true;
                    return;
                }
            }
        }
        let col = self.column(now);
        let near = col[row + 1..].iter().chain(col[..row].iter().rev()).map(|t| t.id).collect();
        self.sel_at = Some((id, now, near));
    }

    /// The next card that waits for the user, after the selected one.
    fn next_needing_you(&self) -> Option<u64> {
        let col = self.column(Column::NeedsYou);
        let at = self.selected.and_then(|id| col.iter().position(|t| t.id == id));
        let next = match at {
            Some(i) => col.get(i + 1).or(col.first()),
            None => col.first(),
        };
        next.map(|t| t.id)
    }

    pub fn open_new(&mut self) {
        let account = self.default_account().name.clone();
        self.new = Some(NewForm { prompt: String::new(), account, error: None, focus: true, images: Vec::new() });
    }

    /// Adds the task from the form and sends it to Claude at once, like a new chat in Claude Code.
    pub fn submit_new(&mut self) {
        let dir = self.settings.folder_path();
        let Some(f) = &mut self.new else { return };
        if f.prompt.trim().is_empty() {
            f.error = Some("Write what Claude should do".into());
            return;
        }
        if is_mcp(&f.prompt) {
            let name = f.account.clone();
            self.new = None;
            drop_new_images();
            let account = self.accounts.iter().find(|a| a.name == name).unwrap_or_else(|| self.default_account());
            self.show_mcp(&account.clone(), &dir);
            return;
        }
        if !dir.is_dir() {
            f.error = Some(format!("The start folder {} is missing. Change it in Settings.", format::tilde(&dir)));
            return;
        }
        let id = self.board.new_id();
        let mut prompt = f.prompt.trim().to_string();
        // The images wait in `pasted/new` until the task has an id.
        let own = cache_dir("pasted", id).unwrap_or_default();
        let _ = std::fs::create_dir_all(&own);
        for (i, p) in f.images.iter().enumerate() {
            let moved = own.join(p.file_name().unwrap_or_default());
            if prompt.contains(&format!("[Image #{}]", i + 1)) && std::fs::rename(p, &moved).is_ok() {
                prompt.push('\n');
                prompt.push_str(&crate::model::image_line(&moved));
            }
        }
        drop_new_images();
        let mut task = Task::new(id, &crate::model::title_from(&crate::model::without_tags(&f.prompt)), dir, &prompt);
        task.account = f.account.clone();
        self.board.tasks.push(task);
        self.new = None;
        // The new card may not match the search.
        self.search = None;
        self.selected = Some(id);
        self.scroll_to_selected = true;
        self.dirty = true;
        self.start(id);
    }

    pub fn open_rename(&mut self, id: u64) {
        if let Some(t) = self.task(id) {
            self.rename = Some(Rename { id, title: t.title.clone(), focus: true });
        }
    }

    pub fn submit_rename(&mut self) {
        let Some(r) = self.rename.take() else { return };
        let title = r.title.trim().to_string();
        if !title.is_empty()
            && let Some(t) = self.task_mut(r.id)
        {
            t.title = title;
        }
    }

    pub fn open_settings(&mut self) {
        let s = &self.settings;
        self.settings_form = Some(SettingsForm {
            folder: s.folder.clone(),
            account: self.default_account().name.clone(),
            names: self.accounts.iter().map(|a| (a.name.clone(), a.label.clone())).collect(),
            mode: s.permission_mode.clone(),
            model: s.model.clone(),
            effort: s.effort.clone(),
            claude: s.claude.clone(),
            cleanup_days: s.cleanup_days,
            close_tickets: s.close_tickets,
            theme: s.theme,
            crash_reports: s.crash_reports,
            row: 0,
            focus: true,
            error: None,
        });
    }

    /// Opens the limit resets, on this login or the one for new tasks.
    pub fn open_resets(&mut self, login: Option<&str>) {
        let name = login.map_or_else(|| self.default_account().name.clone(), str::to_string);
        let row = self.accounts.iter().position(|a| a.name == name).unwrap_or(0);
        let cached = self.accounts.iter().map(|a| crate::resets::cached(a, &self.home)).collect();
        self.resets_form = Some(ResetsForm { row, cached, message: None });
    }

    pub fn open_stats(&mut self) {
        self.screen = Screen::Stats;
        self.load_records();
        self.stats.at = None;
        self.stats.reading = self.stats.rows.is_empty() && !self.demo;
        if self.demo {
            self.stats.records = demo::history();
            self.stats.records.extend(self.board.tasks.iter().map(crate::history::Record::of));
            self.stats.rows = demo::token_rows();
        }
    }

    fn load_records(&mut self) {
        if self.demo {
            return;
        }
        self.stats.records = crate::history::all(&self.board.tasks);
        crate::history::enrich(&mut self.stats.records, &self.stats.sessions);
    }

    /// Reads new lines of Claude Code's logs while Stats is open: at once, then every minute.
    fn tick_stats(&mut self) {
        if let Some((rows, sessions)) = self.stats.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            let v = &mut self.stats;
            (v.rows, v.sessions) = (rows, sessions);
            v.busy = false;
            v.reading = false;
            v.rx = None;
            self.load_records();
        }
        let v = &mut self.stats;
        if self.demo
            || self.screen != Screen::Stats
            || v.busy
            || v.at.is_some_and(|at| at.elapsed() < Duration::from_secs(60))
        {
            return;
        }
        v.at = Some(Instant::now());
        v.busy = true;
        let (tx, rx) = mpsc::channel();
        v.rx = Some(rx);
        let (scanner, roots, ctx) =
            (v.scanner.clone(), crate::tokens::roots(&self.accounts, &self.home), self.ctx.clone());
        std::thread::spawn(move || {
            let rows = {
                let mut guard = scanner.lock().unwrap_or_else(|e| e.into_inner());
                let cache = crate::tokens::cache_path();
                let s =
                    guard.get_or_insert_with(|| cache.as_deref().map(crate::tokens::Scanner::load).unwrap_or_default());
                s.scan(&roots);
                if let Some(c) = &cache {
                    s.save(c);
                }
                (s.rows(), s.sessions())
            };
            let _ = tx.send(rows);
            ctx.request_repaint();
        });
        self.ctx.request_repaint_after(Duration::from_secs(61));
    }

    fn stats_keys(&mut self, ctx: &egui::Context) {
        use crate::stats::Range;
        if take(ctx, K::Escape, Modifiers::NONE) || take(ctx, K::S, Modifiers::SHIFT) {
            self.screen = Screen::Board;
            self.scroll_to_selected = true;
            return;
        }
        let at = Range::ALL.iter().position(|r| *r == self.stats.range()).unwrap_or(1) as isize;
        let mut to = None;
        for (k, m, d) in [
            (K::Tab, Modifiers::NONE, 1),
            (K::ArrowRight, Modifiers::NONE, 1),
            (K::L, Modifiers::NONE, 1),
            (K::Tab, Modifiers::SHIFT, -1),
            (K::ArrowLeft, Modifiers::NONE, -1),
            (K::H, Modifiers::NONE, -1),
        ] {
            if take(ctx, k, m) {
                to = Some((at + d).rem_euclid(Range::ALL.len() as isize) as usize);
            }
        }
        for (i, k) in [K::Num1, K::Num2, K::Num3, K::Num4].into_iter().enumerate() {
            if take(ctx, k, Modifiers::NONE) {
                to = Some(i);
            }
        }
        if let Some(i) = to {
            self.stats.range = Some(Range::ALL[i]);
        }
        if take(ctx, K::Comma, Modifiers::NONE) || take(ctx, K::Comma, Modifiers::COMMAND) {
            self.open_settings();
        }
        drop_text(ctx);
    }

    fn resets_keys(&mut self, ctx: &egui::Context) {
        let n = self.accounts.len();
        let Some(f) = &mut self.resets_form else { return };
        if take(ctx, K::Escape, Modifiers::NONE) || take(ctx, K::R, Modifiers::SHIFT) {
            self.resets_form = None;
            return;
        }
        let mut mv = 0isize;
        // Only Tab moves between logins. Arrows do nothing here.
        for k in [K::ArrowUp, K::ArrowDown, K::ArrowLeft, K::ArrowRight] {
            take(ctx, k, Modifiers::NONE);
        }
        for (k, m, d) in [(K::Tab, Modifiers::NONE, 1), (K::Tab, Modifiers::SHIFT, -1)] {
            if take(ctx, k, m) {
                mv = d;
            }
        }
        if mv != 0 && n > 0 {
            f.row = (f.row as isize + mv).rem_euclid(n as isize) as usize;
            f.message = None;
        }
        if take(ctx, K::Enter, Modifiers::NONE)
            && f.cached.get(f.row).is_some_and(|c| c.command_on)
            && let Some(a) = self.accounts.get(f.row)
        {
            let folder = self.settings.folder_path();
            f.message = Some(match crate::resets::open_command(&self.settings.program(), a, &folder) {
                Ok(term) => format!("Opened /limit-reset in {term}. It asks which reset, then asks again."),
                Err(e) => e,
            });
        }
        drop_text(ctx);
    }

    /// Opens the sub-agents of a task, with the newest one selected.
    pub fn open_agents(&mut self, id: u64) {
        let Some(t) = self.task(id) else { return };
        let row = t.agents.len().saturating_sub(1);
        self.agents_form = Some(AgentsForm { task: id, row });
    }

    fn agents_keys(&mut self, ctx: &egui::Context) {
        let Some(f) = &mut self.agents_form else { return };
        let n = self.board.tasks.iter().find(|t| t.id == f.task).map_or(0, |t| t.agents.len());
        if take(ctx, K::Escape, Modifiers::NONE)
            || take(ctx, K::G, Modifiers::NONE)
            || take(ctx, K::G, Modifiers::COMMAND)
        {
            self.agents_form = None;
            return;
        }
        for (k, d) in [(K::ArrowUp, -1), (K::K, -1), (K::ArrowDown, 1), (K::J, 1)] {
            if take(ctx, k, Modifiers::NONE) && n > 0 {
                f.row = (f.row as isize + d).rem_euclid(n as isize) as usize;
            }
        }
        for k in [K::ArrowLeft, K::ArrowRight, K::Tab, K::Enter] {
            take(ctx, k, Modifiers::NONE);
        }
        drop_text(ctx);
    }

    /// Opens the MCP servers of a login in a folder: the task's own, or the default login in the start folder.
    pub fn open_mcp(&mut self, task: Option<u64>) {
        let (account, folder) = match task.and_then(|id| self.task(id)) {
            Some(t) if t.cwd.is_dir() => (self.account_of(t).clone(), t.cwd.clone()),
            _ => (self.default_account().clone(), self.settings.folder_path()),
        };
        self.show_mcp(&account, &folder);
    }

    fn show_mcp(&mut self, account: &Account, folder: &std::path::Path) {
        self.mcp_form = Some(McpForm {
            row: 0,
            query: None,
            adding: None,
            confirm_remove: None,
            message: None,
            focus: false,
            scroll: false,
            select: None,
        });
        self.start_mcp(account, folder);
    }

    fn start_mcp(&mut self, account: &Account, folder: &std::path::Path) {
        // Drop the old process first: a new one for the same login would race it for the config.
        self.mcp = None;
        match crate::mcp::Manager::start(&self.settings.program(), account, folder, &self.ctx) {
            Ok(m) => self.mcp = Some(m),
            Err(e) => {
                if let Some(f) = &mut self.mcp_form {
                    f.message = Some(crate::mcp::error(e));
                }
            }
        }
    }

    fn close_mcp(&mut self) {
        self.mcp_form = None;
        if self.mcp.as_ref().is_some_and(|m| !m.any_signing_in()) {
            self.mcp = None;
        }
    }

    /// Polls the MCP process, opens sign-in pages and shows its notes. Runs every frame.
    fn tick_mcp(&mut self) {
        let Some(m) = &mut self.mcp else { return };
        m.tick();
        if let Some(url) = m.take_open() {
            views::markdown::open(&url);
        }
        let restart = m.take_restart();
        let message = m.take_message();
        let signed_in = m.take_signed_in();
        let done = self.mcp_form.is_none() && !m.any_signing_in();
        let (name, folder) = (m.account.clone(), m.folder.clone());
        for server in signed_in {
            for (id, run) in &self.runs {
                if self.task(*id).is_some_and(|t| self.account_of(t).name == name) {
                    run.reconnect_mcp(&server);
                }
            }
        }
        if let Some(msg) = message {
            match &mut self.mcp_form {
                Some(f) => f.message = Some(msg),
                None => self.say(&msg.text),
            }
        }
        if done {
            self.mcp = None;
        } else if restart && let Some(a) = self.accounts.iter().find(|a| a.name == name).cloned() {
            self.start_mcp(&a, &folder);
        }
    }

    fn mcp_keys(&mut self, ctx: &egui::Context) {
        let Some(f) = &mut self.mcp_form else { return };
        if let Some(line) = &f.adding {
            if take(ctx, K::Escape, Modifiers::NONE) {
                f.adding = None;
                ctx.memory_mut(|m| m.stop_text_input());
            } else if take(ctx, K::Enter, Modifiers::NONE) {
                let line = line.clone();
                match self.mcp.as_ref().map(|m| m.add(&line)) {
                    Some(Ok(())) => {
                        f.select = line.split_whitespace().next().map(str::to_string);
                        f.adding = None;
                        f.query = None;
                        f.message = Some(crate::mcp::info("Adding\u{2026}"));
                        ctx.memory_mut(|m| m.stop_text_input());
                    }
                    Some(Err(e)) => f.message = Some(crate::mcp::error(e)),
                    None => {}
                }
            }
            return;
        }
        if ctx.memory(|m| m.has_focus(views::mcp::search_id())) {
            let tab = take(ctx, K::Tab, Modifiers::NONE) || take(ctx, K::Tab, Modifiers::SHIFT);
            if tab {
                ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            }
            let act = ctx.input(|i| [K::ArrowUp, K::ArrowDown, K::Enter].into_iter().any(|k| i.key_pressed(k)));
            if tab || act {
                ctx.memory_mut(|m| m.surrender_focus(views::mcp::search_id()));
            }
            if !act {
                return;
            }
        }
        let servers = self.mcp.as_ref().map(|m| m.servers()).unwrap_or_default();
        let servers = crate::mcp::matching(&servers, f.query.as_deref().unwrap_or_default());
        if take(ctx, K::Escape, Modifiers::NONE) {
            if f.query.take().is_some() {
                f.select = servers.get(f.row).map(|s| s.name.clone());
            } else {
                self.close_mcp();
            }
            return;
        }
        let Some(m) = &mut self.mcp else {
            drop_text(ctx);
            return;
        };
        let n = servers.len();
        let mut mv = 0isize;
        for (k, d) in [(K::ArrowUp, -1), (K::K, -1), (K::ArrowDown, 1), (K::J, 1)] {
            if take(ctx, k, Modifiers::NONE) {
                mv = d;
            }
        }
        if mv != 0 && n > 0 {
            f.row = (f.row as isize + mv).rem_euclid(n as isize) as usize;
            f.scroll = true;
            f.confirm_remove = None;
            f.message = None;
        }
        let s = servers.get(f.row).cloned();
        if take(ctx, K::A, Modifiers::NONE) {
            f.adding = Some(String::new());
            f.focus = true;
            f.message = None;
        } else if take(ctx, K::Slash, Modifiers::NONE) || take(ctx, K::F, Modifiers::COMMAND) {
            f.query.get_or_insert_default();
            f.focus = true;
        } else if take(ctx, K::Tab, Modifiers::NONE) || take(ctx, K::Tab, Modifiers::SHIFT) {
            let names: Vec<String> = self.accounts.iter().map(|a| a.name.clone()).collect();
            if names.len() > 1 {
                let next = step(&names, &m.account, 1);
                let folder = m.folder.clone();
                f.row = 0;
                f.message = None;
                if let Some(a) = self.accounts.iter().find(|a| a.name == next).cloned() {
                    self.start_mcp(&a, &folder);
                }
            }
        } else if let Some(s) = s {
            if take(ctx, K::Enter, Modifiers::NONE) {
                f.message = None;
                match s.status.as_str() {
                    "needs-auth" => {
                        m.sign_in(&s.name);
                    }
                    "disabled" => f.message = Some(crate::mcp::info(format!("{} is off. Space turns it on.", s.name))),
                    _ => m.reconnect(&s.name),
                }
            } else if take(ctx, K::Space, Modifiers::NONE) {
                m.toggle(&s);
                f.message = None;
            } else if take(ctx, K::R, Modifiers::NONE) && !s.disabled() {
                m.reconnect(&s.name);
            } else if take(ctx, K::I, Modifiers::NONE) && s.signs_out() {
                m.sign_in(&s.name);
            } else if take(ctx, K::O, Modifiers::NONE) && s.signs_out() {
                m.sign_out(&s.name);
            } else if take(ctx, K::Delete, Modifiers::NONE) && s.removable() {
                if f.confirm_remove.as_deref() == Some(s.name.as_str()) {
                    m.remove(&s);
                    f.confirm_remove = None;
                    f.message = Some(crate::mcp::info(format!("Removing {}\u{2026}", s.name)));
                } else {
                    f.confirm_remove = Some(s.name.clone());
                    f.message = Some(crate::mcp::info(format!("Press Del again to remove {} from this login", s.name)));
                }
            }
        }
        drop_text(ctx);
    }

    pub fn submit_settings(&mut self) {
        let Some(f) = &mut self.settings_form else { return };
        if !f.folder.trim().is_empty() && !format::expand(&f.folder).is_dir() {
            f.error = Some(format!("The start folder {} does not exist", f.folder.trim()));
            return;
        }
        let s = &mut self.settings;
        s.folder = f.folder.trim().to_string();
        s.account = f.account.clone();
        for a in &mut self.accounts {
            a.label = f.names.get(&a.name).map(|l| l.trim().to_string()).unwrap_or_default();
        }
        s.names = accounts::names_setting(&self.accounts);
        s.config_dir.clear();
        s.permission_mode = f.mode.trim().to_string();
        s.model = f.model.trim().to_string();
        s.effort = f.effort.trim().to_string();
        s.claude = f.claude.trim().to_string();
        s.cleanup_days = f.cleanup_days;
        s.close_tickets = f.close_tickets;
        s.theme = f.theme;
        s.crash_reports = f.crash_reports;
        soroi_desktop_report::set_enabled(f.crash_reports);
        self.settings_form = None;
        if !self.demo {
            self.settings.save();
        }
        self.say("Settings saved. New turns use them.");
    }

    pub fn start(&mut self, id: u64) {
        let Some(t) = self.task(id).filter(|t| !t.started() && !self.running(t.id)) else { return };
        let prompt = t.prompt.clone();
        if let Some(t) = self.task_mut(id) {
            t.push(Kind::You, &prompt);
        }
        self.spawn(id, prompt);
    }

    fn spawn(&mut self, id: u64, message: String) {
        let Some(t) = self.task(id) else { return };
        let account = self.account_of(t).clone();
        let spec = Spec {
            program: self.settings.program(),
            cwd: t.cwd.clone(),
            resume: t.live_session().cloned(),
            model: self.settings.model.clone(),
            effort: self.settings.effort.clone(),
            permission_mode: self.settings.permission_mode.clone(),
            previews: preview_dir(id),
            config_dir: account.dir.clone(),
            chrome: account.chrome(),
            browser: t.browser,
            account: account.name.clone(),
            close_tickets: self.settings.close_tickets,
            message,
        };
        let effort =
            if self.settings.effort.is_empty() { account.effort(&t.model) } else { self.settings.effort.clone() };
        self.limited.remove(&id);
        if let Some(t) = self.task_mut(id) {
            t.account = account.name;
            t.effort = effort;
        }
        if self.demo {
            if let Some(t) = self.task_mut(id) {
                // A held session shows the error again, which sets the job again.
                t.job.clear();
                t.set(Column::Working, Need::None, "Starting Claude Code");
            }
            return;
        }
        match claude::start(spec, id, self.tx.clone(), self.ctx.clone()) {
            Ok(run) => {
                let dir = run.dir.display().to_string();
                self.runs.insert(id, run);
                if let Some(t) = self.task_mut(id) {
                    (t.run, t.run_offset) = (dir, 0);
                    // A held session shows the error again, which sets the job again.
                    t.job.clear();
                    t.set(Column::Working, Need::None, "Starting Claude Code");
                }
            }
            Err(e) => {
                if let Some(t) = self.task_mut(id) {
                    t.push(Kind::Error, &e);
                    t.set(Column::NeedsYou, Need::Failed, &e);
                }
            }
        }
    }

    /// Sends the reply. With a permission question open, the reply denies it and tells Claude what to do instead.
    pub fn reply(&mut self, id: u64) {
        let mut text = self.drafts.get(&id).map(|s| s.trim().to_string()).unwrap_or_default();
        if text.is_empty() {
            return;
        }
        self.drafts.remove(&id);
        if is_mcp(&text) {
            self.open_mcp(Some(id));
            return;
        }
        if self.task(id).is_some_and(|t| t.ask.is_some()) {
            self.answer(id, Answer::Deny(text));
            return;
        }
        // An image goes along only while its `[Image #N]` tag is still in the text.
        for (i, p) in self.pasted.remove(&id).unwrap_or_default().iter().enumerate() {
            if text.contains(&format!("[Image #{}]", i + 1)) {
                text.push('\n');
                text.push_str(&crate::model::image_line(p));
            }
        }
        if let Some(t) = self.task_mut(id) {
            if !t.started() {
                t.prompt = text.clone();
            }
            t.push(Kind::You, &text);
        }
        if self.task(id).is_some_and(|t| t.cleanup && !t.left.is_empty()) {
            text = self.cleanup_message(id, &text);
        }
        self.deliver(id, text);
    }

    /// Sends a message to the task's run, or starts a new run when none takes it.
    fn deliver(&mut self, id: u64, text: String) {
        if self.ending.contains(&id) {
            self.queue(id, text);
            if let Some(t) = self.task_mut(id) {
                t.set(Column::Working, Need::None, "Starting Claude Code");
            }
            return;
        }
        if let Some(run) = self.runs.get(&id) {
            let status = if let Some(uuid) = run.send(&text) {
                self.waiting.entry(id).or_default().push((uuid, text));
                "Reading your reply"
            } else {
                self.queue(id, text);
                "Starting Claude Code"
            };
            if let Some(t) = self.task_mut(id) {
                t.set(Column::Working, Need::None, status);
            }
            return;
        }
        self.spawn(id, text);
    }

    /// Sends the reply and your waiting messages at once, like Esc with queued messages in Claude Code.
    /// It stops the turn, and Claude Code then starts a new one with the messages it holds.
    pub fn send_now(&mut self, id: u64) {
        let ask = self.task(id).is_some_and(|t| t.ask.is_some());
        let in_turn = self.in_turn(id);
        self.reply(id);
        if ask || !in_turn || self.mcp_form.is_some() {
            return;
        }
        let held = self.waiting.get(&id).is_some_and(|w| w.iter().any(|(u, _)| !self.pulling.contains(u)));
        if !held {
            self.say("No message waits for Claude");
            return;
        }
        if self.runs.get(&id).is_some_and(|r| r.interrupt()) {
            self.rushing.insert(id);
            self.say("Sending now");
        }
    }

    fn queue(&mut self, id: u64, text: String) {
        self.queued.entry(id).or_default().push(text);
    }

    /// Your messages that Claude has not read yet, oldest first.
    pub fn unread(&self, id: u64) -> Vec<&str> {
        let waiting = self.waiting.get(&id).into_iter().flatten().map(|(_, t)| t.as_str());
        waiting.chain(self.queued.get(&id).into_iter().flatten().map(String::as_str)).collect()
    }

    /// Takes your unread messages back into the reply box, like Up in Claude Code. A message
    /// Claude Code holds comes back once it confirms the drop. False: nothing to take back.
    fn edit_unread(&mut self, id: u64) -> bool {
        let mut any = false;
        for text in self.queued.remove(&id).unwrap_or_default() {
            self.restore(id, &text);
            any = true;
        }
        if let Some(run) = self.runs.get(&id) {
            for (uuid, _) in self.waiting.get(&id).into_iter().flatten() {
                if !self.pulling.contains(uuid) && run.withdraw(uuid) {
                    self.pulling.insert(uuid.clone());
                    any = true;
                }
            }
        }
        any
    }

    /// Puts a message you took back into the reply box and out of the transcript. Its images
    /// come back as pasted images with new `[Image #N]` tags.
    fn restore(&mut self, id: u64, text: &str) {
        if let Some(t) = self.task_mut(id)
            && let Some(i) = t.log.iter().rposition(|e| e.kind == Kind::You && e.text == text.trim_end())
        {
            t.log.remove(i);
        }
        let list = self.pasted.entry(id).or_default();
        let (rest, paths) = crate::model::retag_images(text, list.len());
        list.extend(paths);
        let draft = self.drafts.entry(id).or_default();
        if !draft.trim().is_empty() {
            draft.push_str("\n\n");
        }
        draft.push_str(&rest);
        let end = draft.chars().count();
        self.history_at = None;
        self.focus_reply = true;
        cursor_to(&self.ctx, views::task::reply_id(id), end);
    }

    /// Claude Code took a message in, finished it or dropped it. A drop you asked for brings it back.
    fn took_in(&mut self, id: u64, uuid: &str, state: &str) {
        let Some(w) = self.waiting.get_mut(&id) else { return };
        let Some(i) = w.iter().position(|(u, _)| u == uuid) else { return };
        let (_, text) = w.remove(i);
        if !self.pulling.remove(uuid) {
            return;
        }
        if state == "cancelled" {
            self.restore(id, &text);
        } else {
            self.say("Claude already read that message");
        }
    }

    pub fn answer(&mut self, id: u64, a: Answer) {
        let Some(ask) = self.task(id).and_then(|t| t.ask.clone()) else { return };
        let (note, status) = match &a {
            Answer::Allow => (format!("Allowed {}", ask.tool), format!("{} {}", ask.tool, ask.summary)),
            Answer::Always => (format!("Always allowed {}", ask.tool), format!("{} {}", ask.tool, ask.summary)),
            Answer::Deny(m) => (format!("Denied {}: {m}", ask.tool), "Trying another way".to_string()),
        };
        let sent = self.demo || self.runs.get(&id).is_some_and(|r| r.answer(&ask, a));
        if let Some(t) = self.task_mut(id) {
            t.ask = None;
            if sent {
                t.push(Kind::Note, &note);
                t.set(Column::Working, Need::None, &status);
            } else {
                t.set(Column::NeedsYou, Need::Failed, "Claude Code is not running. Reply to start it again.");
            }
        }
    }

    /// Stops a running turn, like Esc in Claude Code. Between turns it ends Claude Code and the
    /// background commands it keeps alive.
    pub fn stop_key(&mut self, id: u64) {
        if self.in_turn(id) {
            self.stop(id);
        } else if self.running(id) {
            self.end_run(id);
            self.say("Ended Claude Code and its background commands");
        } else {
            self.say("Nothing runs. Delete archives the card.");
        }
    }

    /// Hides the card. Its process ends, because an interrupt does nothing between turns.
    pub fn archive(&mut self, id: u64) {
        if self.in_turn(id) {
            self.say("Claude still works on it. Stop it first (x, Ctrl X in the task).");
            return;
        }
        self.end_run(id);
        let next = self.neighbor(id);
        if let Some(t) = self.task_mut(id) {
            t.archived = true;
            let title = t.title.clone();
            self.say(&format!("Archived {}", format::line(&title, 40)));
        }
        self.selected = next;
        if self.screen == Screen::Task(id) {
            self.screen = Screen::Board;
        }
    }

    /// Ends the task's Claude Code process. The run goes on its Exit, and a reply before that
    /// waits for it.
    fn end_run(&mut self, id: u64) {
        if let Some(run) = self.runs.get(&id) {
            run.kill();
            self.ending.insert(id);
            self.quiet_exit.insert(id);
        }
    }

    /// Interrupts the turn. Your messages that Claude has not read come back into the reply box.
    /// A turn that does not end in STOP_WAIT loses its process. More presses meanwhile do nothing.
    fn stop(&mut self, id: u64) {
        if self.stopping.contains_key(&id) {
            self.say("Stopping");
            return;
        }
        self.edit_unread(id);
        self.stopping.insert(id, Instant::now());
        let sent = self.runs.get(&id).is_some_and(|r| r.interrupt());
        if !sent && let Some(run) = self.runs.get(&id) {
            run.kill();
        }
        if !self.runs.contains_key(&id) {
            self.stopping.remove(&id);
            if let Some(t) = self.task_mut(id) {
                t.set(Column::NeedsYou, Need::Question, "Stopped. Reply to go on.");
            }
        } else if let Some(t) = self.task_mut(id) {
            t.status = "Stopping".into();
        }
        self.ctx.request_repaint_after(STOP_WAIT);
        self.say("Stopping");
    }

    /// Ends the process of a stop that Claude Code did not answer, for example while it only
    /// waits on a background command, where an interrupt does nothing.
    fn check_stops(&mut self) {
        let late: Vec<u64> =
            self.stopping.iter().filter(|(_, at)| at.elapsed() > STOP_WAIT).map(|(id, _)| *id).collect();
        for id in late {
            match self.runs.get(&id) {
                Some(run) => {
                    run.kill();
                    self.stopping.insert(id, Instant::now());
                }
                None => {
                    self.stopping.remove(&id);
                }
            }
        }
    }

    fn neighbor(&self, id: u64) -> Option<u64> {
        let (ci, row) = self.place(id)?;
        let col = self.column(Column::ALL[ci]);
        col.get(row + 1)
            .or(row.checked_sub(1).and_then(|r| col.get(r)))
            .map(|t| t.id)
            .or_else(|| self.shown().into_iter().find(|t| t.id != id).map(|t| t.id))
    }

    /// Stops the Claude Code background job that holds the task's session, then sends your last
    /// message again here. Only on your key press: the job may still be doing something.
    pub fn take_over(&mut self, id: u64) {
        let Some(t) = self.task(id) else { return };
        if t.job.is_empty() {
            self.say("No background job holds this session");
            return;
        }
        let (job, account) = (t.job.clone(), self.account_of(t).clone());
        let last = t.log.iter().rev().find_map(|e| match e.kind {
            Kind::You => Some(e.text.clone()),
            Kind::Note if e.text == RESUMED => Some(RESUME.into()),
            _ => None,
        });
        let mut cmd = std::process::Command::new(self.settings.program());
        match &account.dir {
            Some(d) => cmd.env("CLAUDE_CONFIG_DIR", d),
            None => cmd.env_remove("CLAUDE_CONFIG_DIR"),
        };
        let out = cmd.args(["stop", &job]).env_remove("CLAUDECODE").output();
        if !out.as_ref().is_ok_and(|o| o.status.success()) {
            let why =
                out.map(|o| String::from_utf8_lossy(&o.stderr).trim().to_string()).unwrap_or_else(|e| e.to_string());
            self.say(&format!("Could not stop job {job}: {}", format::line(&why, 120)));
            return;
        }
        if let Some(t) = self.task_mut(id) {
            t.job.clear();
            t.push(Kind::Note, &format!("Stopped Claude Code background job {job}. The session goes on here."));
        }
        match last {
            Some(msg) => self.spawn(id, msg),
            None => {
                if let Some(t) = self.task_mut(id) {
                    t.set(Column::NeedsYou, Need::Question, "The session is free now. Reply to go on.");
                }
            }
        }
    }

    /// Resumes a turn that stopped early, for example on the usage limit or a lost connection.
    /// On a done card whose issue is still open, it checks that issue again.
    pub fn go_on(&mut self, id: u64) {
        let Some(t) = self.task(id) else { return };
        if t.column == Column::Done && (t.open_issue().is_some() || self.closing.contains(&id)) {
            let msg = format!("Checking {}", t.ticket);
            self.check_issue(id, false);
            self.say(&msg);
        } else if t.signed_out() && !self.in_turn(id) {
            self.sign_in(id);
        } else if !t.started() {
            self.start(id);
        } else if !t.job.is_empty() {
            self.take_over(id);
        } else if t.ask.is_some() {
            self.say("Answer the permission question first");
        } else if self.in_turn(id) {
            self.say("Claude still works on it");
        } else {
            if let Some(t) = self.task_mut(id) {
                t.push(Kind::Note, RESUMED);
            }
            self.deliver(id, RESUME.into());
        }
    }

    /// Runs `claude auth login` for the task's login. Once you have signed in, the task goes on.
    fn sign_in(&mut self, id: u64) {
        let Some(t) = self.task(id) else { return };
        let account = self.account_of(t).clone();
        let wait = format!("Sign in to {} in the browser. The task goes on after that.", account.shown());
        if !self.signing_in.insert(account.name.clone()) {
            self.say(&wait);
            return;
        }
        self.say(&wait);
        let (tx, ctx, program, home) =
            (self.update_tx.clone(), self.ctx.clone(), self.settings.program(), self.home.clone());
        std::thread::spawn(move || {
            let result = accounts::sign_in(&program, &account, &home);
            let _ = tx.send(Update::SignedIn { login: account.name, task: id, result });
            ctx.request_repaint();
        });
    }

    /// Done means the whole task is ready, so only you put a card there.
    /// The same key on a Done card takes it back to Needs you, for a card marked done by mistake.
    pub fn mark_done(&mut self, id: u64) {
        if self.in_turn(id) {
            self.say("Claude still works on it. Stop it first (x, Ctrl X in the task).");
            return;
        }
        let sweeping = self.sweeping == Some(id);
        let Some(t) = self.task_mut(id) else { return };
        if t.column == Column::Done {
            if sweeping {
                self.say("Dispatch cleans up this task. Try again in a moment.");
                return;
            }
            t.undo_done();
            self.say("Back in Needs you");
            return;
        }
        // Done by hand on a cleanup that asked you means: leave that work where it is. The card goes
        // at once, so the next sweep never asks again.
        if t.cleanup && !t.left.is_empty() {
            let left = std::mem::take(&mut t.left);
            if let Some(t) = self.task(id) {
                log_cleanup(t, &crate::sweep::Report { kept: left, ..Default::default() });
            }
            self.remove(id);
            self.say("Cleaned up");
            return;
        }
        t.cleanup = false;
        t.cleanup_session = None;
        t.left.clear();
        t.swept.clear();
        t.issue = None;
        let status = if t.status.is_empty() { "Marked done".to_string() } else { t.status.clone() };
        t.set(Column::Done, Need::None, &status);
        let demo = self.demo;
        if let Some(t) = self.task(id).filter(|_| !demo) {
            crate::history::write(t);
            if self.settings.close_tickets && !t.ticket.is_empty() {
                self.check_issue(id, false);
            }
        }
        self.say("Marked done");
    }

    /// Checks the card's Soroi issue in the background and sets it to Done when all of it is finished.
    /// `look` only reads its status.
    fn check_issue(&mut self, id: u64, look: bool) {
        let Some(t) = self.task(id) else { return };
        let others: Vec<&Task> =
            self.board.tasks.iter().filter(|o| o.id != id && !o.archived && o.ticket == t.ticket).collect();
        let chat = (!look).then(|| crate::ticket::chat(t, &others));
        let (ticket, account, home) = (t.ticket.clone(), self.account_of(t).clone(), self.home.clone());
        if !self.closing.insert(id) {
            return;
        }
        let (program, tx, ctx) = (self.settings.program(), self.ticket_tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send((id, crate::ticket::check(&program, &account, &home, &ticket, chat.as_deref())));
            ctx.request_repaint();
        });
    }

    /// Why the issue of this done card is still open. None while Dispatch tries again.
    pub fn open_issue<'a>(&self, t: &'a Task) -> Option<&'a Issue> {
        t.open_issue().filter(|_| !self.closing.contains(&t.id))
    }

    fn take_tickets(&mut self) {
        while let Ok((id, issue)) = self.ticket_rx.try_recv() {
            self.closing.remove(&id);
            let Some(t) = self.task_mut(id).filter(|t| t.column == Column::Done) else { continue };
            if t.issue.as_ref().is_none_or(|i| i.state != issue.state) {
                t.push(Kind::Note, &issue.note);
            }
            let ticket = t.ticket.clone();
            t.issue = Some(issue.clone());
            if issue.state == State::Closed {
                for o in self.board.tasks.iter_mut().filter(|o| o.ticket == ticket && o.open_issue().is_some()) {
                    o.issue = Some(issue.clone());
                }
            }
            self.dirty = true;
        }
    }

    /// Cleans up the oldest card that stayed in Done longer than Settings allow, one at a time. A card
    /// whose issue is still open stays: Dispatch looks at the issue again each day.
    fn sweep_done(&mut self) {
        while let Ok((id, report)) = self.sweep_rx.try_recv() {
            self.swept(id, report);
        }
        let days = self.settings.cleanup_days;
        if self.demo || self.sweep_at.is_some_and(|at| at.elapsed() < Duration::from_secs(60)) {
            return;
        }
        self.sweep_at = Some(Instant::now());
        self.ctx.request_repaint_after(Duration::from_secs(61));
        let now = format::now();
        let mut steps: Vec<(i64, u64, Step)> = self
            .visible()
            .into_iter()
            .filter(|t| !self.in_turn(t.id))
            .filter_map(|t| Some((t.entered, t.id, t.next_step(now, days, self.settings.close_tickets)?)))
            .collect();
        steps.sort_by_key(|s| s.0);
        if let Some((_, id, _)) = steps.iter().find(|s| s.2 == Step::CleanUp).filter(|_| self.sweeping.is_none()) {
            self.clean_up(*id);
        }
        if let Some((_, id, step)) = steps.iter().find(|s| s.2 != Step::CleanUp).filter(|_| self.closing.is_empty()) {
            self.check_issue(*id, *step == Step::Look);
        }
    }

    /// Dispatch removes what the task left behind by itself, without Claude: the processes its
    /// turns left running, its merged worktrees and branches, old Rust build files and its /tmp files.
    pub fn clean_up(&mut self, id: u64) {
        if self.in_turn(id) {
            self.say("Claude still works on it. Stop it first.");
            return;
        }
        if self.sweeping.is_some() {
            self.say("Another cleanup runs. Try again in a moment.");
            return;
        }
        let Some(t) = self.task(id) else { return };
        let transcript = t.session.as_deref().and_then(|s| self.account_of(t).session_file(s, &self.home));
        let busy = self
            .board
            .tasks
            .iter()
            .filter(|o| o.id != id && !o.archived && o.column != Column::Done)
            .map(|o| o.cwd.clone())
            .collect();
        let transcripts = |open: bool| {
            self.board
                .tasks
                .iter()
                .filter(|o| o.id != id && !o.archived && !(open && o.column == Column::Done))
                .filter_map(|o| o.session.as_deref().and_then(|s| self.account_of(o).session_file(s, &self.home)))
                .collect()
        };
        let (others, open) = (transcripts(false), transcripts(true));
        let job = crate::sweep::Job {
            id,
            cwd: t.cwd.clone(),
            created: t.created,
            transcript,
            claude: self.runs.get(&id).and_then(|r| {
                std::fs::read_to_string(r.dir.join("claude.pid")).ok().and_then(|s| s.trim().parse().ok())
            }),
            busy,
            others,
            open,
        };
        // Ends the Claude Code process that lingers after the last turn, and the commands in its group.
        if let Some(run) = self.runs.get(&id) {
            run.kill();
            self.quiet_exit.insert(id);
        }
        if let Some(t) = self.task_mut(id) {
            t.cleanup = true;
            t.status = "Cleaning up".into();
        }
        self.sweeping = Some(id);
        let (tx, ctx) = (self.sweep_tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send((id, crate::sweep::run(&job)));
            ctx.request_repaint();
        });
    }

    /// Deletes a cleaned card. What the cleanup kept stays where it is and goes to cleanup.log.
    /// Only this task's own work that is on no remote and that no other card names makes the card
    /// ask you, because nothing else would remind you of it.
    fn swept(&mut self, id: u64, r: crate::sweep::Report) {
        self.sweeping = None;
        let Some(t) = self.task(id) else { return };
        log_cleanup(t, &r);
        if r.ask.is_empty() {
            self.remove(id);
            return;
        }
        let Some(t) = self.task_mut(id) else { return };
        let mut note = String::new();
        if !r.done.is_empty() {
            note.push_str(&format!("Cleanup removed:\n{}\n\n", bullets(&r.done)));
        }
        note.push_str(&format!(
            "This task left work that is on no remote:\n{}\n\nMark done (Ctrl+Enter) to leave it where it is \
             and remove the card, or reply to let Claude handle it.",
            bullets(&r.ask)
        ));
        t.push(Kind::Note, &note);
        let first = format::line(&r.ask[0], 200);
        let status = match r.ask.len() {
            1 => format!("Cleanup left {first}"),
            n => format!("Cleanup left {n} things: {first}"),
        };
        t.cleanup_session = None;
        t.swept = r.done;
        t.left = r.ask;
        t.set(Column::NeedsYou, Need::Question, &status);
        self.dirty = true;
    }

    /// The first message of a cleanup Claude does after you replied to what Dispatch kept.
    fn cleanup_message(&mut self, id: u64, reply: &str) -> String {
        let Some(t) = self.task_mut(id) else { return reply.to_string() };
        t.cleanup_session = None;
        let done = std::mem::take(&mut t.swept);
        let left = std::mem::take(&mut t.left);
        cleanup::kept(&t.title, &t.cwd, &done, &left, reply)
    }

    /// Deletes the card, its run and its files for good. The Done column lists it for a day.
    fn remove(&mut self, id: u64) {
        let next = self.neighbor(id);
        if let Some(run) = self.runs.remove(&id) {
            run.kill();
            let _ = std::fs::remove_dir_all(&run.dir);
        }
        self.waited.remove(&id);
        self.queued.remove(&id);
        self.waiting.remove(&id);
        self.drafts.remove(&id);
        self.waits.remove(&id);
        self.pasted.remove(&id);
        self.limited.remove(&id);
        self.stopping.remove(&id);
        self.quiet_exit.remove(&id);
        self.ending.remove(&id);
        for dir in ["previews", "pasted"].into_iter().filter_map(|k| cache_dir(k, id)) {
            let _ = std::fs::remove_dir_all(dir);
        }
        let Some(at) = self.board.tasks.iter().position(|t| t.id == id) else { return };
        let t = self.board.tasks.remove(at);
        if !self.demo {
            crate::history::write(&t);
        }
        self.board.last_id = self.board.last_id.max(id);
        self.board.cleaned.push(crate::store::Cleaned { title: t.title, at: format::now() });
        self.dirty = true;
        if self.selected == Some(id) {
            self.selected = next;
        }
        if self.screen == Screen::Task(id) {
            self.screen = Screen::Board;
        }
    }

    /// Adds the tasks other programs put in `~/.local/share/soroi-dispatch/inbox/`, one JSON file
    /// each, in the same form as a task in tasks.json. The file goes away once the task is in.
    fn take_inbox(&mut self) {
        if self.demo || self.inbox_at.is_some_and(|at| at.elapsed() < Duration::from_secs(2)) {
            return;
        }
        self.inbox_at = Some(Instant::now());
        let Some(dir) = dirs::data_dir().map(|d| d.join("soroi-dispatch").join("inbox")) else { return };
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "json"))
            .collect();
        files.sort();
        let mut added = 0;
        let mut spawned = Vec::new();
        for f in files {
            let Ok(mut v) = std::fs::read_to_string(&f).map(|t| serde_json::from_str::<serde_json::Value>(&t)) else {
                continue;
            };
            if let Some((ids, done)) = v.as_ref().ok().and_then(close_request) {
                let _ = std::fs::remove_file(&f);
                self.close_cards(&ids, done);
                continue;
            }
            let start = v.as_ref().ok().and_then(|v| v.get("start")).and_then(serde_json::Value::as_bool) == Some(true);
            let from = v.as_ref().ok().and_then(|v| v.get("from")).and_then(serde_json::Value::as_u64);
            let id = self.board.new_id();
            if let Ok(serde_json::Value::Object(o)) = &mut v {
                o.insert("id".into(), id.into());
                let now = format::now();
                for k in ["created", "updated", "entered"] {
                    o.entry(k).or_insert(now.into());
                }
            }
            let one = serde_json::json!({ "tasks": [v.unwrap_or_default()] }).to_string();
            if let Some(t) = store::parse(&one).tasks.pop() {
                let title = t.title.clone();
                self.board.tasks.push(t);
                added += 1;
                if start {
                    spawned.push((id, from, title));
                }
            }
            let _ = std::fs::remove_file(&f);
        }
        for (id, from, title) in spawned {
            if let Some(parent) = from.and_then(|p| self.task(p)).map(|p| (p.id, p.title.clone())) {
                if let Some(t) = self.task_mut(parent.0) {
                    t.push(Kind::Note, &format!("Made a new chat: {title}"));
                }
                if let Some(t) = self.task_mut(id) {
                    t.push(Kind::Note, &format!("Made from: {}", parent.1));
                    if t.browser {
                        t.push(Kind::Note, "Browser chat: Claude in Chrome on. Its result goes back there.");
                    }
                }
            }
            self.start(id);
        }
        if added > 0 {
            self.dirty = true;
        }
    }

    /// `--archive` and `--done`. Skips a card that works, asks for a permission or is closed already,
    /// and keeps the card you have selected.
    fn close_cards(&mut self, ids: &[u64], done: bool) {
        for &id in ids {
            let closable =
                self.task(id).is_some_and(|t| !t.archived && t.ask.is_none() && !(done && t.column == Column::Done));
            if !closable || self.in_turn(id) {
                continue;
            }
            let selected = self.selected;
            if done {
                self.mark_done(id)
            } else {
                self.archive(id)
            }
            if selected != Some(id) {
                self.selected = selected;
            }
            self.dirty = true;
        }
    }

    /// Follows the turns that ran on while Dispatch was closed, and removes the files of old runs.
    fn follow_runs(&mut self) {
        if self.demo {
            return;
        }
        let mine: Vec<(u64, String, u64, std::path::PathBuf, bool)> = self
            .board
            .tasks
            .iter()
            .filter(|t| !t.run.is_empty())
            .map(|t| (t.id, t.run.clone(), t.run_offset, t.cwd.clone(), t.column == Column::Working))
            .collect();
        for (id, dir, offset, cwd, busy) in &mine {
            // An older Dispatch could miss the end of a turn that answered two messages at once.
            // Then the card stayed in Working, and counting it busy here kept it there.
            let ended = if *busy { claude::ended_turn(std::path::Path::new(dir), *offset) } else { None };
            if let Some(text) = &ended
                && let Some(t) = self.task_mut(*id)
                && !crate::model::outcome(text).waits(t.status.starts_with("Waiting"))
            {
                t.finish_turn(text);
                self.dirty = true;
            }
            let busy = *busy && ended.is_none();
            let run = claude::attach(dir.into(), *id, *offset, busy, cwd.clone(), self.tx.clone(), self.ctx.clone());
            self.runs.insert(*id, run);
        }
        let Some(root) = crate::runner::runs_dir() else { return };
        for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
            let p = e.path();
            let used = mine.iter().any(|(_, d, ..)| std::path::Path::new(d) == p);
            if !used && !crate::runner::alive(&p, "runner.pid") {
                let _ = std::fs::remove_dir_all(&p);
            }
        }
    }

    /// Checks every login's usage at start and every 5 minutes, so the top bar shows them all.
    fn check_usage(&mut self) {
        while let Ok((name, u)) = self.usage_rx.try_recv() {
            self.board.limits.insert(name, u);
            self.dirty = true;
        }
        while let Ok((name, r)) = self.resets_rx.try_recv() {
            self.resets.insert(name, r);
        }
        if self.demo || self.usage_at.is_some_and(|at| at.elapsed() < Duration::from_secs(300)) {
            return;
        }
        self.usage_at = Some(Instant::now());
        for a in self.accounts.clone() {
            let (tx, rtx, ctx, home, program) = (
                self.usage_tx.clone(),
                self.resets_tx.clone(),
                self.ctx.clone(),
                self.home.clone(),
                self.settings.program(),
            );
            std::thread::spawn(move || {
                if let Some(u) = crate::usage::fetch(&program, &a, &home) {
                    let _ = tx.send((a.name.clone(), u));
                    ctx.request_repaint();
                }
                // After `/usage`, so Claude Code has refreshed the login's token.
                if let Some(version) = crate::update::installed(&program)
                    && let Some(r) = crate::resets::fetch(&a, &home, &version, format::now())
                {
                    let _ = rtx.send((a.name.clone(), r));
                    ctx.request_repaint();
                }
            });
        }
        self.ctx.request_repaint_after(Duration::from_secs(301));
    }

    /// Checks for a newer Claude Code at start and every hour.
    fn check_update(&mut self) {
        while let Ok(u) = self.update_rx.try_recv() {
            match u {
                Update::Found(v) => self.claude_update = v,
                Update::Done(r) => {
                    self.updating = false;
                    self.update_at = None;
                    match r {
                        Ok(()) => self.say("Claude Code updated. New turns use it."),
                        Err(e) => self.say(&format!("Claude Code did not update: {e}")),
                    }
                }
                Update::SignedIn { login, task, result } => {
                    self.signing_in.remove(&login);
                    if let Err(e) = result {
                        self.say(&format!("Sign-in to {login} did not finish: {}", format::line(&e, 120)));
                        continue;
                    }
                    self.dirty = true;
                    let mut goes_on = false;
                    for t in self.board.tasks.iter_mut().filter(|t| t.account == login && t.signed_out()) {
                        t.push(Kind::Note, &format!("Signed in to {login} again"));
                        if t.id == task {
                            goes_on = true;
                        } else {
                            t.set(Column::NeedsYou, Need::Failed, "Signed in again. Ctrl R goes on.");
                        }
                    }
                    if goes_on {
                        self.go_on(task);
                    }
                }
            }
        }
        if self.demo || self.updating || self.update_at.is_some_and(|at| at.elapsed() < Duration::from_secs(3600)) {
            return;
        }
        self.update_at = Some(Instant::now());
        let a = self.default_account();
        let dir = a.dir.clone().unwrap_or_else(|| self.home.join(".claude"));
        let (tx, ctx, program) = (self.update_tx.clone(), self.ctx.clone(), self.settings.program());
        std::thread::spawn(move || {
            let (Some(have), Some(new)) = (crate::update::installed(&program), crate::update::latest(&dir)) else {
                return;
            };
            let _ = tx.send(Update::Found(crate::update::newer(&have, &new).then_some(new)));
            ctx.request_repaint();
        });
        self.ctx.request_repaint_after(Duration::from_secs(3601));
    }

    /// Runs `claude update`. Running turns keep the version they started with.
    fn update_claude(&mut self) {
        if self.updating {
            return;
        }
        if self.claude_update.is_none() {
            self.say("Claude Code is up to date");
            return;
        }
        self.updating = true;
        let (tx, ctx, program, home) =
            (self.update_tx.clone(), self.ctx.clone(), self.settings.program(), self.home.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Update::Done(crate::update::run(&program, &home)));
            ctx.request_repaint();
        });
    }

    /// Reads the worktrees of a chat on the board or on screen from its transcript: once, after
    /// each turn, and every 15 seconds while Claude works.
    pub fn read_worktrees(&mut self, id: u64) {
        while let Ok((id, w)) = self.worktrees_rx.try_recv() {
            if let Some(t) = self.task_mut(id).filter(|t| t.worktrees != w) {
                t.worktrees = w;
                self.dirty = true;
            }
        }
        let fresh = self.worktrees_at.get(&id).is_some_and(|at| !self.working(id) || at.elapsed().as_secs() < 15);
        let Some(t) = self.task(id).filter(|_| !self.demo && !fresh) else { return };
        let Some(file) = t.session.as_deref().and_then(|s| self.account_of(t).session_file(s, &self.home)) else {
            return;
        };
        let (cwd, tx, ctx) = (t.cwd.clone(), self.worktrees_tx.clone(), self.ctx.clone());
        self.worktrees_at.insert(id, Instant::now());
        std::thread::spawn(move || {
            let Ok(text) = std::fs::read_to_string(&file) else { return };
            let w = crate::sweep::worktrees(&text, &cwd).iter().map(|p| p.display().to_string()).collect();
            let _ = tx.send((id, w));
            ctx.request_repaint();
        });
    }

    fn take_events(&mut self) {
        while let Ok((id, e)) = self.rx.try_recv() {
            self.apply(id, e);
        }
    }

    fn apply(&mut self, id: u64, e: claude::Event) {
        use claude::Event as E;
        let stopping = self.stopping.contains_key(&id);
        let rushing = self.rushing.contains(&id);
        if let E::Limit { five_hour, seven_day, five_reset, seven_reset, rejected } = e {
            let Some(t) = self.task(id) else { return };
            let name = self.account_of(t).name.clone();
            self.board.limits.insert(name, Usage { five_hour, seven_day, five_reset, seven_reset });
            if rejected {
                self.limited.insert(id);
            }
            self.dirty = true;
            return;
        }
        match &e {
            E::WaitStarted(job) => {
                self.waits.entry(id).or_default().insert(job.clone());
                return;
            }
            E::TaskEnded(job) => {
                self.waits.get_mut(&id).map(|w| w.remove(job));
                return;
            }
            E::Dropped { text, uuid } => {
                if let Some(w) = self.waiting.get_mut(&id) {
                    w.retain(|(u, _)| u != uuid);
                }
                self.queue(id, text.clone());
                return;
            }
            E::Lifecycle { uuid, state } => {
                if state != "queued" {
                    self.took_in(id, uuid, state);
                }
                return;
            }
            // A cleanup runs in its own session, so its context is not the task's.
            E::Context(used) => {
                if let Some(t) = self.task_mut(id).filter(|t| !t.cleanup) {
                    t.context = *used;
                }
                return;
            }
            E::Window { model, tokens } => {
                // The model id can carry a suffix like `[1m]`.
                let main = |t: &&mut Task| t.model.is_empty() || t.model.starts_with(model.as_str());
                let Some(t) = self.task_mut(id).filter(|t| !t.cleanup && main(t)) else { return };
                t.window = *tokens;
                let same = (t.model.clone(), t.account.clone());
                // The other cards on this model and login have the same window.
                for o in self.board.tasks.iter_mut().filter(|o| (&o.model, &o.account) == (&same.0, &same.1)) {
                    o.window = *tokens;
                }
                return;
            }
            _ => {}
        }
        let waiting = self.waits.get(&id).is_some_and(|w| !w.is_empty());
        let quiet = match &e {
            E::Exit { .. } => {
                self.ending.remove(&id);
                self.quiet_exit.remove(&id)
            }
            E::Result { error, .. } if *error || stopping || rushing => self.quiet_exit.insert(id),
            E::Result { .. } => self.quiet_exit.remove(&id),
            _ => false,
        };
        let of_turn = matches!(
            e,
            E::Session(_)
                | E::Model(_)
                | E::ApiKey(_)
                | E::Text { .. }
                | E::Tool { .. }
                | E::ToolError(_)
                | E::Ask(_)
                | E::Result { .. }
        );
        if of_turn && self.task(id).is_some_and(|t| t.column == Column::Done) {
            if matches!(e, E::Session(_))
                && let Some(run) = self.runs.get(&id)
            {
                run.interrupt();
            }
            return;
        }
        // Your message waits for this run to end and then starts the next one.
        let exited = matches!(e, E::Exit { .. });
        let ended = exited || matches!(e, E::Result { .. });
        if ended {
            self.worktrees_at.remove(&id);
        }
        let resend = exited && !stopping && self.queued.contains_key(&id);
        let waited = match &e {
            E::Result { .. } | E::Exit { .. } => self.waited.remove(&id),
            _ => None,
        };
        let limited = self.limited.contains(&id).then(|| {
            let name = self.task(id).map(|t| self.account_of(t).shown().to_string()).unwrap_or_default();
            format!("{name} reached its usage limit. u moves the task to another login.")
        });
        // A message you sent while Claude worked gets its own result after this one.
        let busy = self.runs.get(&id).is_some_and(|r| r.busy());
        // The model is known only now, and the login's effort can differ per model.
        let own_effort = match &e {
            E::Model(m) if self.settings.effort.is_empty() => self.task(id).map(|t| self.account_of(t).effort(m)),
            _ => None,
        };
        // A browser chat this one made still works or waits for you, so this one waits for its result.
        let browsing = self.board.tasks.iter().any(|c| {
            c.browser
                && c.from == id
                && !c.archived
                && (c.column == Column::Working || matches!(c.need, Need::Ask | Need::Question))
        });
        let mut cleaned = false;
        let mut stopped = false;
        let mut report = None;
        let Some(t) = self.task_mut(id) else { return };
        match e {
            E::Session(s) if t.cleanup => t.cleanup_session = Some(s),
            E::Session(s) => t.session = Some(s),
            E::Context(_) | E::Window { .. } => {}
            E::Model(m) => {
                if let Some(effort) = own_effort {
                    t.effort = effort;
                }
                t.model = m;
            }
            E::ApiKey(source) => {
                t.push(Kind::Error, &format!("This turn bills an API key ({source}), not your Claude subscription"))
            }
            E::Text { text: s, at } => {
                if let Some(last) = s.lines().map(str::trim).rfind(|l| !l.is_empty()) {
                    t.status = format::line(last, 300);
                }
                // New preview lines make the older ones out of date, so Ctrl P never opens an old picture.
                let mut shots = crate::model::previews(&s);
                if !shots.is_empty() {
                    shots.dedup();
                    shots.truncate(6);
                    t.previews = shots;
                }
                if let Some(id) = crate::model::ticket(&s) {
                    t.ticket = id;
                }
                t.push_at(Kind::Claude, &s, at);
            }
            E::Tool { name, summary, script } => {
                let line = format!("{name}  {summary}");
                if script {
                    t.push_script(&line);
                } else {
                    t.push(Kind::Tool, &line);
                }
                t.status = format::line(&format!("{name} {summary}"), 300);
                t.updated = format::now();
            }
            E::ToolError(s) => {
                // A denial or a stop comes back as a tool error. The note before it already says so.
                let echo = s.starts_with("The user doesn't want to proceed")
                    || t.log.last().is_some_and(|e| e.kind == Kind::Note && e.text.ends_with(&s));
                if !echo && !stopping && !rushing {
                    t.push(Kind::Error, &s);
                }
            }
            E::Ask(a) => {
                self.blur_reply = self.screen == Screen::Task(id);
                let Some(t) = self.board.tasks.iter_mut().find(|t| t.id == id) else { return };
                let status = format!("Allow {}: {}?", a.tool, a.summary);
                t.ask = Some(a);
                t.set(Column::NeedsYou, Need::Ask, &status);
            }
            E::Result { text, error, cost } => {
                t.cost += cost;
                t.ask = None;
                if let Some(job) = crate::model::background_job(&text) {
                    t.set(Column::NeedsYou, Need::Failed, &held_by(&job));
                    t.job = job;
                } else if rushing && busy {
                    t.push(Kind::Note, "Stopped to send your message now");
                    t.set(Column::Working, Need::None, "Reading your reply");
                } else if stopping || rushing {
                    t.push(Kind::Note, "Stopped by you");
                    t.set(Column::NeedsYou, Need::Question, "Stopped. Reply to go on.");
                    stopped = stopping;
                } else if let Some(why) = limited.filter(|_| error) {
                    t.set(Column::NeedsYou, Need::Failed, &why);
                } else if crate::model::signed_out(&text) {
                    let why = format!("{} is signed out. Ctrl R signs in again.", t.account);
                    t.set(Column::NeedsYou, Need::Failed, &why);
                } else if error && text.trim().is_empty() {
                    t.set(Column::NeedsYou, Need::Failed, "Claude Code reported an error. Reply to try again.");
                } else if busy {
                    // Claude goes on with your next message, so the card stays in Working.
                    t.status = format::line(crate::model::outcome(&text).text(), 300);
                    t.updated = format::now();
                } else {
                    let outcome = crate::model::outcome(&text);
                    if outcome.waits(waiting) {
                        // Claude goes on by itself when its background wait ends.
                        let what = outcome.text();
                        let status = if what.to_lowercase().starts_with("wait") {
                            what.to_string()
                        } else {
                            format!("Waiting: {what}")
                        };
                        t.set(Column::Working, Need::None, &status);
                        self.waited.insert(id, status);
                    } else if t.cleanup && matches!(outcome, Outcome::Done(..)) {
                        cleaned = true;
                    } else {
                        if t.browser && t.from != 0 && matches!(outcome, Outcome::Done(..) | Outcome::Failed(_)) {
                            report = Some((t.from, format!("Browser chat \"{}\" ended:\n\n{text}", t.title)));
                        }
                        t.finish_turn(&text);
                    }
                }
            }
            E::Limit { .. } => {}
            E::Exit { ok, detail } => {
                t.ask = None;
                t.stop_agents();
                if let Some(job) = crate::model::background_job(&detail) {
                    if t.job != job {
                        t.set(Column::NeedsYou, Need::Failed, &held_by(&job));
                        t.job = job;
                    }
                } else if resend {
                } else if t.column == Column::Working {
                    if let Some(status) = waited.as_ref().filter(|_| !stopping && browsing) {
                        t.set(Column::Working, Need::None, status);
                    } else if let Some(status) = waited.filter(|_| !stopping) {
                        let why = format!("Claude Code ended while it waited. {status}. Reply to go on.");
                        t.set(Column::NeedsYou, Need::Question, &why);
                    } else if stopping {
                        t.push(Kind::Note, "Stopped by you");
                        t.set(Column::NeedsYou, Need::Question, "Stopped. Reply to go on.");
                        stopped = true;
                    } else {
                        let why = match limited {
                            Some(w) => w,
                            None if detail.is_empty() => "Claude Code stopped without a result".into(),
                            None => detail,
                        };
                        t.push(Kind::Error, &why);
                        t.set(Column::NeedsYou, Need::Failed, &why);
                    }
                } else if !ok && !detail.is_empty() && !stopping && !quiet {
                    t.push(Kind::Error, &detail);
                }
                if !t.run.is_empty() {
                    let _ = std::fs::remove_dir_all(&t.run);
                    (t.run, t.run_offset) = (String::new(), 0);
                }
                self.runs.remove(&id);
                self.stopping.remove(&id);
                self.waits.remove(&id);
                for (uuid, _) in self.waiting.remove(&id).unwrap_or_default() {
                    self.pulling.remove(&uuid);
                }
            }
            E::AgentStarted(a) => t.add_agent(a),
            E::AgentProgress { id, tools, tokens, ms } => {
                if let Some(a) = t.agent_mut(&id) {
                    (a.tools, a.tokens, a.ms) = (tools, tokens, ms);
                }
            }
            E::AgentStep { parent, text } => {
                t.agent_step(&parent, &text);
            }
            E::AgentReport { tool_use, text } => t.agent_report(&tool_use, &text),
            E::AgentEnded { id, state, report } => t.end_agent(&id, state, &report),
            E::WaitStarted(_) | E::TaskEnded(_) | E::Dropped { .. } | E::Lifecycle { .. } => {}
            E::Read(pos) => t.run_offset = pos,
        }
        if ended {
            self.rushing.remove(&id);
        }
        if exited {
            match self.queued.remove(&id) {
                Some(texts) if resend => self.spawn(id, texts.join("\n\n")),
                _ => {}
            }
        }
        if stopped {
            // The process stays for your next message, and that turn is not stopped.
            self.stopping.remove(&id);
            self.focus_reply |= self.screen == Screen::Task(id);
        }
        if cleaned {
            self.remove(id);
        }
        if let Some((parent, text)) = report {
            self.report_back(id, parent, text);
        }
    }

    /// Sends a browser chat's result to the chat that made it, which goes on from there. The browser
    /// chat is then archived: it was a background task of that chat.
    fn report_back(&mut self, id: u64, parent: u64, text: String) {
        let Some(p) = self.task_mut(parent).filter(|p| !p.archived && p.column != Column::Done) else { return };
        p.push(Kind::You, &text);
        self.deliver(parent, text);
        self.end_run(id);
        if let Some(t) = self.task_mut(id) {
            t.archived = true;
        }
        if self.screen == Screen::Task(id) {
            self.screen = Screen::Board;
        }
    }

    fn save_now(&mut self) {
        if self.demo || !self.dirty {
            return;
        }
        store::take_newer(&mut self.board, self.disk);
        if let Err(e) = store::save(&self.board) {
            eprintln!("soroi-dispatch: cannot save tasks: {e}");
        }
        self.disk = store::stamp();
        self.dirty = false;
        self.saved = Instant::now();
    }

    fn keys(&mut self, ctx: &egui::Context) {
        let in_task = matches!(self.screen, Screen::Task(_));
        if self.bug.is_open() {
            return;
        }
        if self.mcp_form.is_some() {
            self.mcp_keys(ctx);
            self.focus_reply |= in_task && self.mcp_form.is_none();
            return;
        }
        if self.settings_form.is_some() {
            self.settings_keys(ctx);
            self.focus_reply |= in_task && self.settings_form.is_none();
            return;
        }
        if self.resets_form.is_some() {
            self.resets_keys(ctx);
            self.focus_reply |= in_task && self.resets_form.is_none();
            return;
        }
        if self.agents_form.is_some() {
            self.agents_keys(ctx);
            self.focus_reply |= in_task && self.agents_form.is_none();
            return;
        }
        if self.looks_form.is_some() {
            self.looks_keys(ctx);
            self.focus_reply |= in_task && self.looks_form.is_none();
            return;
        }
        if self.screen == Screen::Stats && self.rename.is_none() && self.new.is_none() {
            self.stats_keys(ctx);
            return;
        }
        if self.rename.is_some() {
            if take(ctx, K::Escape, Modifiers::NONE) {
                self.rename = None;
            } else if take(ctx, K::Enter, Modifiers::NONE) {
                self.submit_rename();
            }
            self.focus_reply |= in_task && self.rename.is_none();
            return;
        }
        if self.skill_keys(ctx) {
            return;
        }
        if self.new.is_some() {
            self.paste_new_images(ctx);
            if take(ctx, K::Escape, Modifiers::NONE) {
                self.new = None;
                drop_new_images();
            } else if take(ctx, K::Tab, Modifiers::NONE) || take(ctx, K::Tab, Modifiers::SHIFT) {
                let names: Vec<String> = self.accounts.iter().map(|a| a.name.clone()).collect();
                if let Some(f) = &mut self.new {
                    f.account = step(&names, &f.account, 1);
                }
            } else if take(ctx, K::Enter, Modifiers::NONE) {
                self.submit_new();
            }
            return;
        }
        let typing = ctx.memory(|m| m.focused().is_some());
        if let Screen::Task(id) = self.screen {
            if self.find_keys(ctx) {
                return;
            }
            // Left in an empty reply box has nothing to move over, so it goes back like Esc.
            let empty = self.drafts.get(&id).is_none_or(|d| d.is_empty());
            if take(ctx, K::Escape, Modifiers::NONE) || (empty && take(ctx, K::ArrowLeft, Modifiers::NONE)) {
                ctx.memory_mut(|m| m.stop_text_input());
                self.screen = Screen::Board;
                self.scroll_to_selected = true;
                return;
            }
            self.paste_images(ctx, id);
            // Tab has no job here. egui reads Tab at frame start and moves focus when the box
            // draws, so cancel that move as well, or Shift+Tab hands focus to a chat widget.
            if take(ctx, K::Tab, Modifiers::NONE) || take(ctx, K::Tab, Modifiers::SHIFT) {
                ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
                self.focus_reply = true;
            }
            // Only the reply box takes text here. Focus on a chat widget would make r look like typing.
            let reply = views::task::reply_id(id);
            let typing = typing && ctx.memory(|m| m.has_focus(reply));
            if !typing {
                ctx.memory_mut(|m| m.stop_text_input());
            }
            self.history_keys(ctx, id);
            if let Some(p) = page_key(ctx) {
                self.log_scroll = Some(p.offset(self.log_view));
            }
            if take(ctx, K::Enter, Modifiers::ALT) {
                self.send_now(id);
                return;
            }
            if take(ctx, K::F, Modifiers::COMMAND) {
                self.open_find(ctx);
                return;
            }
            // The reply box usually has the cursor, so the card keys need Ctrl here.
            // They run before the box reads input, so they never reach it.
            if self.card_keys(ctx, id, !typing, Some(reply)) {
                return;
            }
            if typing {
                if take(ctx, K::Enter, Modifiers::NONE) {
                    self.reply(id);
                }
                return;
            }
            if self.task(id).is_some_and(|t| t.ask.is_some()) {
                self.answer_keys(ctx, id);
            }
            for k in [K::R, K::I, K::Enter] {
                if take(ctx, k, Modifiers::NONE) {
                    self.focus_reply = true;
                }
            }
            drop_text(ctx);
            return;
        }
        if self.search.is_some() && ctx.memory(|m| m.has_focus(views::search::field_id())) {
            self.search_keys(ctx);
            return;
        }
        // The board has no other text field. A widget with focus would make every board key look like typing.
        if typing {
            ctx.memory_mut(|m| m.stop_text_input());
        }
        // egui takes the focus off the search field on Esc, so this also closes it while you type.
        if self.search.is_some() && take(ctx, K::Escape, Modifiers::NONE) {
            self.close_search();
        }
        if take(ctx, K::C, Modifiers::NONE) {
            self.open_new();
        }
        if take(ctx, K::Slash, Modifiers::NONE) || take(ctx, K::F, Modifiers::COMMAND) {
            self.open_search(ctx);
            return;
        }
        if take(ctx, K::U, Modifiers::SHIFT) {
            self.update_claude();
        }
        if take(ctx, K::R, Modifiers::SHIFT) {
            self.open_resets(None);
        }
        if take(ctx, K::S, Modifiers::SHIFT) {
            self.open_stats();
            return;
        }
        if take(ctx, K::Comma, Modifiers::NONE) || take(ctx, K::Comma, Modifiers::COMMAND) {
            self.open_settings();
        }
        if take(ctx, K::M, Modifiers::NONE) || take(ctx, K::M, Modifiers::COMMAND) {
            self.open_mcp(None);
        }
        if self.hits().is_none() && take(ctx, K::V, Modifiers::NONE) {
            self.toggle_graph();
        }
        if let Some(p) = page_key(ctx) {
            self.board_page = Some(p);
        }
        if take(ctx, K::Tab, Modifiers::NONE) {
            match self.next_needing_you() {
                Some(n) => {
                    self.selected = Some(n);
                    self.scroll_to_selected = true;
                }
                None if self.hits().is_some() => self.say("No match needs you"),
                None => self.say("Nothing needs you"),
            }
        }
        if let Some(id) = self.selected {
            if take(ctx, K::Enter, Modifiers::NONE)
                || take(ctx, K::O, Modifiers::NONE)
                || take(ctx, K::R, Modifiers::NONE)
            {
                self.open(id);
            }
            // An archived card only opens. That puts it back on the board first.
            if self.task(id).is_some_and(|t| !t.archived) {
                self.card_keys(ctx, id, true, None);
            }
            if self.task(id).is_some_and(|t| t.ask.is_some()) {
                let next = self.next_needing_you();
                self.answer_keys(ctx, id);
                // The answered card goes to Working. Stay in Needs you, on the next card there.
                if next != Some(id) && self.task(id).is_some_and(|t| t.column == Column::Working) {
                    self.selected = next;
                    self.scroll_to_selected = true;
                }
            }
        }
        for (k, dc, dr) in [
            (K::ArrowLeft, -1, 0),
            (K::H, -1, 0),
            (K::ArrowRight, 1, 0),
            (K::L, 1, 0),
            (K::ArrowUp, 0, -1),
            (K::K, 0, -1),
            (K::ArrowDown, 0, 1),
            (K::J, 0, 1),
        ] {
            if take(ctx, k, Modifiers::NONE) {
                self.move_selection(dc, dr);
            }
        }
        drop_text(ctx);
    }

    /// Card actions with the same letter on the board and in the task view: plain on the board, Ctrl+letter in both.
    /// `plain` is false while the reply box has the cursor. Ctrl+X acts only when `field` has no selected text,
    /// Ctrl+Delete only when the reply box is empty, so neither takes a key from your text.
    fn card_keys(&mut self, ctx: &egui::Context, id: u64, plain: bool, field: Option<egui::Id>) -> bool {
        let hit = |k| take(ctx, k, Modifiers::COMMAND) || (plain && take(ctx, k, Modifiers::NONE));
        let empty = self.drafts.get(&id).is_none_or(|d| d.is_empty());
        if take(ctx, K::Enter, Modifiers::COMMAND) {
            self.mark_done(id);
        } else if take_clip(ctx, &Event::Cut, field) || (plain && take(ctx, K::X, Modifiers::NONE)) {
            self.stop_key(id);
        } else if (empty && take(ctx, K::Delete, Modifiers::COMMAND))
            || (plain && take(ctx, K::Delete, Modifiers::NONE))
        {
            self.archive(id);
        } else if plain && take(ctx, K::X, Modifiers::SHIFT) {
            // Board only: Ctrl+Shift+X in the reply box is cut.
            self.clean_up(id);
        } else if hit(K::E) {
            self.open_rename(id);
        } else if hit(K::U) {
            self.switch_account(id);
        } else if hit(K::P) {
            self.open_preview(id);
        } else if hit(K::T) {
            self.open_terminal(id);
        } else if hit(K::K) {
            self.take_over(id);
        } else if hit(K::S) {
            self.start(id);
        } else if hit(K::Comma) {
            self.open_settings();
        } else if hit(K::M) {
            self.open_mcp(Some(id));
        } else if hit(K::G) {
            self.open_agents(id);
        } else if take(ctx, K::R, Modifiers::COMMAND) {
            // Ctrl only: plain r opens the card on the board.
            self.go_on(id);
        } else {
            return false;
        }
        true
    }

    fn answer_keys(&mut self, ctx: &egui::Context, id: u64) {
        if take(ctx, K::Y, Modifiers::NONE) {
            self.answer(id, Answer::Allow);
        } else if take(ctx, K::A, Modifiers::NONE) {
            self.answer(id, Answer::Always);
        } else if take(ctx, K::D, Modifiers::NONE) {
            self.answer(
                id,
                Answer::Deny("The user said no. Do not try this again; ask with a needs input line.".into()),
            );
        }
    }

    /// Up on the first line of the reply box shows the message you sent before, like Claude Code.
    /// Down on the last line goes to the next one, and past the newest it empties the box.
    fn history_keys(&mut self, ctx: &egui::Context, id: u64) {
        let box_id = views::task::reply_id(id);
        if !ctx.memory(|m| m.has_focus(box_id)) {
            return;
        }
        let sent: Vec<String> = self
            .task(id)
            .map(|t| t.log.iter().filter(|e| e.kind == Kind::You).map(|e| e.text.clone()).collect())
            .unwrap_or_default();
        let draft = self.drafts.get(&id).cloned().unwrap_or_default();
        // Typing in a shown message makes it a new draft.
        let at = self.history_at.filter(|(t, i)| *t == id && sent.get(*i) == Some(&draft)).map(|(_, i)| i);
        self.history_at = at.map(|i| (id, i));
        let cursor = egui::TextEdit::load_state(ctx, box_id)
            .and_then(|s| s.cursor.char_range())
            .map_or(draft.chars().count(), |r| r.primary.index.0);
        let first_line = !draft.chars().take(cursor).any(|c| c == '\n');
        let last_line = !draft.chars().skip(cursor).any(|c| c == '\n');
        // Up in an empty box first takes back what Claude has not read yet, like Claude Code.
        if draft.is_empty()
            && at.is_none()
            && ctx.input(|i| i.key_pressed(K::ArrowUp) && i.modifiers.is_none())
            && self.edit_unread(id)
        {
            take(ctx, K::ArrowUp, Modifiers::NONE);
            return;
        }
        let next = if first_line
            && (at.is_some() || draft.is_empty())
            && !sent.is_empty()
            && take(ctx, K::ArrowUp, Modifiers::NONE)
        {
            Some(at.map_or(sent.len() - 1, |i| i.saturating_sub(1)))
        } else if last_line && at.is_some() && take(ctx, K::ArrowDown, Modifiers::NONE) {
            at.map(|i| i + 1)
        } else {
            return;
        };
        let text = next.and_then(|i| sent.get(i)).cloned().unwrap_or_default();
        self.history_at = next.filter(|i| *i < sent.len()).map(|i| (id, i));
        let end = text.chars().count();
        self.drafts.insert(id, text);
        // The cursor goes to the end, so the next Up first walks the lines of a long message.
        cursor_to(ctx, box_id, end);
    }

    /// The box that can show the `/` picker: its id, text, login and folder. The reply box needs the cursor.
    fn skill_box(&self, ctx: &egui::Context) -> Option<(egui::Id, String, Account, std::path::PathBuf)> {
        if let Some(f) = &self.new {
            let a = self.accounts.iter().find(|a| a.name == f.account).unwrap_or_else(|| self.default_account());
            return Some((views::new::prompt_id(), f.prompt.clone(), a.clone(), self.settings.folder_path()));
        }
        if self.rename.is_some()
            || self.bug.is_open()
            || self.settings_form.is_some()
            || self.mcp_form.is_some()
            || self.resets_form.is_some()
            || self.agents_form.is_some()
            || self.looks_form.is_some()
        {
            return None;
        }
        let Screen::Task(id) = self.screen else { return None };
        let box_id = views::task::reply_id(id);
        let t = self.task(id)?;
        // A reply to a permission question denies it, so a skill name there would not run.
        if t.ask.is_some() || !ctx.memory(|m| m.has_focus(box_id)) {
            return None;
        }
        Some((box_id, self.drafts.get(&id).cloned().unwrap_or_default(), self.account_of(t).clone(), t.cwd.clone()))
    }

    /// What the `/` picker shows now. None: it is closed.
    pub fn skill_menu(&self, ctx: &egui::Context) -> Option<SkillMenu> {
        use crate::skills::{List, matching, query};
        let (_, text, account, folder) = self.skill_box(ctx)?;
        let q = query(&text)?;
        if self.skill_hidden.as_deref() == Some(text.as_str()) {
            return None;
        }
        let (skills, note) = match self.skills.get(&account.name, &folder) {
            List::Loading => (Vec::new(), Some("Loading skills".to_string())),
            List::Failed(e) => (Vec::new(), Some(e.to_string())),
            List::Ready(list) => {
                let m: Vec<crate::skills::Skill> = matching(list, q).into_iter().cloned().collect();
                if m.is_empty() {
                    return None;
                }
                (m, None)
            }
        };
        let selected = if self.skill_pick.1 == q { self.skill_pick.0.min(skills.len().saturating_sub(1)) } else { 0 };
        Some(SkillMenu { skills, note, selected })
    }

    /// Loads the skills once you type `/` and resets the picker when the word changes. Runs every frame.
    fn tick_skills(&mut self, ctx: &egui::Context) {
        self.skills.poll();
        // Settings shows the version behind the model alias.
        if let Some(f) = &self.settings_form
            && let Some(a) = self.accounts.iter().find(|a| a.name == f.account)
        {
            self.skills.want(&self.settings.program(), a, &self.home, ctx);
        }
        let Some((_, text, account, folder)) = self.skill_box(ctx) else { return };
        if self.skill_hidden.as_ref().is_some_and(|h| *h != text) {
            self.skill_hidden = None;
        }
        // Only on `/`: each load starts Claude Code, which runs your SessionStart hooks.
        let Some(q) = crate::skills::query(&text) else { return };
        if self.skill_pick.1 != q {
            self.skill_pick = (0, q.to_string());
        }
        self.skills.want(&self.settings.program(), &account, &folder, ctx);
    }

    /// Up, Down, Tab, Enter and Esc while the `/` picker is open. True when it took the key.
    fn skill_keys(&mut self, ctx: &egui::Context) -> bool {
        if std::mem::take(&mut self.skill_shown) && take(ctx, K::Escape, Modifiers::NONE) {
            let (text, box_id) = match (&self.new, self.screen) {
                (Some(f), _) => (f.prompt.clone(), views::new::prompt_id()),
                (None, Screen::Task(id)) => {
                    (self.drafts.get(&id).cloned().unwrap_or_default(), views::task::reply_id(id))
                }
                _ => return true,
            };
            self.skill_hidden = Some(text);
            ctx.memory_mut(|m| m.request_focus(box_id));
            return true;
        }
        let Some(menu) = self.skill_menu(ctx) else { return false };
        let n = menu.skills.len();
        if n == 0 {
            return false;
        }
        if take(ctx, K::ArrowUp, Modifiers::NONE) {
            self.skill_pick.0 = (menu.selected + n - 1) % n;
            return true;
        }
        if take(ctx, K::ArrowDown, Modifiers::NONE) {
            self.skill_pick.0 = (menu.selected + 1) % n;
            return true;
        }
        let send = take(ctx, K::Enter, Modifiers::NONE);
        if send || take(ctx, K::Tab, Modifiers::NONE) {
            self.pick_skill(ctx, &menu.skills[menu.selected], send);
            return true;
        }
        false
    }

    /// Puts `/name ` in the box. `send` sends it at once, unless the skill takes arguments.
    pub fn pick_skill(&mut self, ctx: &egui::Context, skill: &crate::skills::Skill, send: bool) {
        let text = format!("/{} ", skill.name);
        let end = text.chars().count();
        let send = send && skill.hint.is_empty();
        let box_id = if let Some(f) = &mut self.new {
            f.prompt = text;
            views::new::prompt_id()
        } else if let Screen::Task(id) = self.screen {
            self.drafts.insert(id, text);
            views::task::reply_id(id)
        } else {
            return;
        };
        cursor_to(ctx, box_id, end);
        // egui reads Tab as "focus the next widget" before the picker takes the key. Cancel that move.
        ctx.memory_mut(|m| {
            m.request_focus(box_id);
            m.move_focus(egui::FocusDirection::None);
        });
        if !send {
            return;
        }
        if self.new.is_some() {
            self.submit_new();
        } else if let Screen::Task(id) = self.screen {
            self.reply(id);
        }
    }

    /// Opens the search field above the board. An open one gets the cursor back, with its words selected.
    fn open_search(&mut self, ctx: &egui::Context) {
        let was = self.selected;
        let f = self.search.get_or_insert_with(|| SearchForm {
            query: String::new(),
            hits: HashMap::new(),
            found_for: (String::new(), 0),
            was,
        });
        // The field needs the focus before it draws, or egui drops the selection. So the "/" must not reach it.
        focus_selected(ctx, views::search::field_id(), &f.query);
        drop_text(ctx);
    }

    fn open_find(&mut self, ctx: &egui::Context) {
        let (offset, height, _) = self.log_view;
        let f = self.find.get_or_insert_with(|| FindForm { from: offset + height, ..Default::default() });
        f.focus = true;
        focus_selected(ctx, views::find::field_id(), &f.query);
    }

    fn find_keys(&mut self, ctx: &egui::Context) -> bool {
        if self.find.is_none() {
            return false;
        }
        if take(ctx, K::Escape, Modifiers::NONE) {
            self.find = None;
            self.focus_reply = true;
            return true;
        }
        if !ctx.memory(|m| m.has_focus(views::find::field_id())) {
            return false;
        }
        if take(ctx, K::Tab, Modifiers::NONE) || take(ctx, K::Tab, Modifiers::SHIFT) {
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            self.focus_reply = true;
        }
        if take(ctx, K::F, Modifiers::COMMAND) {
            self.open_find(ctx);
        }
        if let Some(p) = page_key(ctx) {
            self.log_scroll = Some(p.offset(self.log_view));
        }
        let newer = take(ctx, K::Enter, Modifiers::SHIFT) || take(ctx, K::ArrowDown, Modifiers::NONE);
        let older = take(ctx, K::Enter, Modifiers::NONE) || take(ctx, K::ArrowUp, Modifiers::NONE);
        if let Some(f) = &mut self.find {
            f.step = isize::from(newer) - isize::from(older);
        }
        true
    }

    fn close_search(&mut self) {
        let Some(f) = self.search.take() else { return };
        self.back_on_board(f.was);
    }

    /// Selects `was` when the board does not show the selected card.
    fn back_on_board(&mut self, was: Option<u64>) {
        if self.selected.and_then(|id| self.place(id)).is_none() {
            self.selected = was;
        }
        self.scroll_to_selected = true;
    }

    /// Finds the hits again when the query or the number of tasks changed. New words select the best hit.
    pub fn refresh_search(&mut self) {
        let Some(f) = &mut self.search else { return };
        let now = (f.query.trim().to_string(), self.board.tasks.len());
        if f.found_for == now {
            return;
        }
        let typed = f.found_for.0 != now.0;
        let none = now.0.is_empty();
        let hits = if none { Vec::new() } else { crate::search::find(&self.board.tasks, &now.0) };
        let (best, was) = (hits.first().map(|h| h.id), f.was);
        f.hits = hits.into_iter().map(|h| (h.id, h)).collect();
        f.found_for = now;
        if typed && none {
            self.back_on_board(was);
        } else if typed {
            self.selected = best;
            self.scroll_to_selected = true;
        }
    }

    /// Keys while the search field has the cursor. The rest of them go into the field.
    fn search_keys(&mut self, ctx: &egui::Context) {
        let step = if take(ctx, K::ArrowDown, Modifiers::NONE) {
            Some(1)
        } else if take(ctx, K::ArrowUp, Modifiers::NONE) {
            Some(-1)
        } else if take(ctx, K::Tab, Modifiers::NONE) || take(ctx, K::Tab, Modifiers::SHIFT) {
            // egui turns Tab into a focus move at frame start.
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            Some(0)
        } else {
            None
        };
        let enter = take(ctx, K::Enter, Modifiers::NONE);
        if step.is_none() && !enter {
            return;
        }
        ctx.memory_mut(|m| m.surrender_focus(views::search::field_id()));
        if let Some(d) = step.filter(|d| *d != 0) {
            self.move_selection(0, d);
        }
        if let Some(id) = self.selected.filter(|_| enter) {
            self.open(id);
        }
    }

    /// Opens a task. An archived one comes back to the board, on top of its column.
    pub fn open(&mut self, id: u64) {
        if let Some(t) = self.task_mut(id).filter(|t| t.archived) {
            t.archived = false;
            // The column entry time also restarts the Done cleanup clock, so the card is not swept at once.
            t.entered = format::now();
            self.dirty = true;
            self.say("Back on the board from the archive");
        }
        self.selected = Some(id);
        (self.log_follow, self.log_scroll) = (true, None);
        self.find = None;
        // A height no transcript has, so the new task's view starts at its end.
        self.log_view.2 = -1.0;
        self.screen = Screen::Task(id);
        self.focus_reply = self.task(id).is_some_and(|t| t.ask.is_none());
    }

    fn settings_keys(&mut self, ctx: &egui::Context) {
        if take(ctx, K::Escape, Modifiers::NONE) {
            self.settings_form = None;
            return;
        }
        if take(ctx, K::Enter, Modifiers::NONE) {
            self.submit_settings();
            return;
        }
        let Some(f) = &mut self.settings_form else { return };
        let focused = ctx.memory(|m| m.focused());
        if let Some(row) = (0..SETTINGS_ROWS).find(|r| Some(views::settings::field_id(*r)) == focused) {
            f.row = row;
        }
        let mv = if take(ctx, K::Tab, Modifiers::SHIFT) || take(ctx, K::ArrowUp, Modifiers::NONE) {
            Some(SETTINGS_ROWS - 1)
        } else if take(ctx, K::Tab, Modifiers::NONE) || take(ctx, K::ArrowDown, Modifiers::NONE) {
            Some(1)
        } else {
            None
        };
        if let Some(st) = mv {
            f.row = (f.row + st) % SETTINGS_ROWS;
            f.focus = true;
        }
        if is_picker(f.row) {
            let d = if take(ctx, K::ArrowRight, Modifiers::NONE) || take(ctx, K::Space, Modifiers::NONE) {
                1
            } else if take(ctx, K::ArrowLeft, Modifiers::NONE) {
                -1
            } else {
                0
            };
            drop_text(ctx);
            if d != 0 {
                self.cycle_setting(d);
            }
        }
    }

    /// Steps the current picker row of the settings view.
    pub fn cycle_setting(&mut self, d: isize) {
        let names: Vec<String> = self.accounts.iter().map(|a| a.name.clone()).collect();
        let Some(f) = &mut self.settings_form else { return };
        match f.row {
            ACCOUNT_ROW => f.account = step(&names, &f.account, d),
            MODE_ROW => f.mode = step(&MODES, &f.mode.as_str(), d).to_string(),
            MODEL_ROW => f.model = step(&MODELS, &f.model.as_str(), d).to_string(),
            EFFORT_ROW => f.effort = step(&EFFORTS, &f.effort.as_str(), d).to_string(),
            CLEANUP_ROW => f.cleanup_days = step(&CLEANUP_DAYS, &f.cleanup_days, d),
            THEME_ROW => f.theme = step(&themes(), &f.theme, d),
            TICKETS_ROW => f.close_tickets = !f.close_tickets,
            CRASH_ROW => f.crash_reports = !f.crash_reports,
            _ => {}
        }
    }

    fn show_toast(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some((msg, at)) = &self.toast else { return };
        let age = at.elapsed().as_secs_f32();
        if age > 2.5 {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        let msg = msg.clone();
        egui::Area::new(egui::Id::unique("toast"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -56.0))
            .interactable(false)
            .show(ctx, |ui| {
                crate::theme::parts::float_frame(t).inner_margin(Margin::symmetric(14, 9)).show(ui, |ui| {
                    // Never wraps, so the toast keeps one line while it fades.
                    let text = egui::RichText::new(msg).font(theme::font(theme::W::Medium, 13.0)).color(t.text);
                    ui.add(egui::Label::new(text).extend());
                });
            });
    }
}

fn held_by(job: &str) -> String {
    format!(
        "This session still runs as Claude Code background job {job}. k (Ctrl K in the task) stops that job and goes on here."
    )
}

impl App {
    /// Saves each image pasted into the reply box and puts its `[Image #N]` tag in the draft.
    fn paste_images(&mut self, ctx: &egui::Context, id: u64) {
        for path in self.save_pasted(ctx, &id.to_string()) {
            let list = self.pasted.entry(id).or_default();
            list.push(path);
            let n = list.len();
            let draft = self.drafts.entry(id).or_default();
            add_tag(draft, n);
            let end = draft.chars().count();
            cursor_to(&self.ctx, views::task::reply_id(id), end);
            self.focus_reply = true;
        }
    }

    /// Saves each image pasted into the Create task prompt and puts its `[Image #N]` tag in it.
    fn paste_new_images(&mut self, ctx: &egui::Context) {
        for path in self.save_pasted(ctx, "new") {
            let Some(f) = &mut self.new else { return };
            f.images.push(path);
            add_tag(&mut f.prompt, f.images.len());
            cursor_to(&self.ctx, views::new::prompt_id(), f.prompt.chars().count());
            f.focus = true;
        }
    }

    /// Saves this frame's pasted images as PNG files in `pasted/<folder>`.
    fn save_pasted(&mut self, ctx: &egui::Context, folder: &str) -> Vec<std::path::PathBuf> {
        let images: Vec<_> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| if let egui::Event::PasteImage(img) = e { Some(img.clone()) } else { None })
                .collect()
        });
        let mut saved = Vec::new();
        for (k, img) in images.into_iter().enumerate() {
            let dir = dirs::cache_dir().unwrap_or_default().join("soroi-dispatch/pasted").join(folder);
            let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
            let path = dir.join(format!("{ms}-{k}.png"));
            match std::fs::create_dir_all(&dir).map_err(|e| e.to_string()).and_then(|_| save_png(&path, &img)) {
                Ok(()) => saved.push(path),
                Err(e) => self.say(&format!("Could not keep the image: {e}")),
            }
        }
        saved
    }
}

/// Puts the `[Image #n]` tag at the end of a text, with a space before and after it.
fn add_tag(text: &mut String, n: usize) {
    if !text.is_empty() && !text.ends_with([' ', '\n']) {
        text.push(' ');
    }
    text.push_str(&format!("[Image #{n}] "));
}

/// A message of only `/mcp` opens the MCP window and never goes to Claude.
fn is_mcp(text: &str) -> bool {
    text.trim().strip_prefix('/') == Some(crate::skills::MCP)
}

/// Removes images pasted into a Create task form that was closed or sent.
fn drop_new_images() {
    if let Some(dir) = dirs::cache_dir() {
        let _ = std::fs::remove_dir_all(dir.join("soroi-dispatch/pasted/new"));
    }
}

fn focus_selected(ctx: &egui::Context, field: egui::Id, text: &str) {
    let end = egui::text::CCursor::new(text.chars().count());
    let mut state = egui::TextEdit::load_state(ctx, field).unwrap_or_default();
    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), end)));
    state.store(ctx, field);
    ctx.memory_mut(|m| m.request_focus(field));
}

fn cursor_to(ctx: &egui::Context, box_id: egui::Id, at: usize) {
    let mut state = egui::TextEdit::load_state(ctx, box_id).unwrap_or_default();
    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(at))));
    state.store(ctx, box_id);
}

fn save_png(path: &std::path::Path, img: &egui::ColorImage) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), img.size[0] as u32, img.size[1] as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let rgba: Vec<u8> = img.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
    enc.write_header().and_then(|mut w| w.write_image_data(&rgba)).map_err(|e| e.to_string())
}

fn bullets(items: &[String]) -> String {
    items.iter().map(|i| format!("- {i}")).collect::<Vec<_>>().join("\n")
}

/// Adds what a cleanup did to `~/.local/share/soroi-dispatch/cleanup.log`, so a removed card
/// still tells what went with it.
fn log_cleanup(t: &Task, r: &crate::sweep::Report) {
    use std::io::Write;
    let Some(file) = dirs::data_dir().map(|d| d.join("soroi-dispatch").join("cleanup.log")) else { return };
    let n = crate::usage::local(format::now());
    let at = format!(
        "{}-{:02}-{:02} {:02}:{:02}",
        n.tm_year + 1900,
        n.tm_mon + 1,
        n.tm_mday,
        n.tm_hour,
        n.tm_min
    );
    let mut text = format!("{at} #{} {} ({})\n", t.id, t.title, format::tilde(&t.cwd));
    text.extend(r.done.iter().map(|d| format!("  removed: {d}\n")));
    text.extend(r.kept.iter().map(|k| format!("  kept: {k}\n")));
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = f.write_all(text.as_bytes());
    }
}

/// A task's own folder in Dispatch's cache, like `previews/7` or `pasted/7`.
fn cache_dir(kind: &str, id: u64) -> Option<std::path::PathBuf> {
    Some(dirs::cache_dir()?.join("soroi-dispatch").join(kind).join(id.to_string()))
}

/// Where Claude saves preview screenshots for one task.
fn preview_dir(id: u64) -> Option<std::path::PathBuf> {
    let dir = cache_dir("previews", id)?;
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// Links the pictures of `shots` into `previews/<id>/latest`, numbered in Claude's order, so the
/// image viewer pages only through them and not through older screenshots. Returns the link to `p`.
fn picture_set(id: u64, p: &str, shots: &[String]) -> Option<std::path::PathBuf> {
    let dir = cache_dir("previews", id)?.join("latest");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).ok()?;
    let mut opened = None;
    let targets = shots.iter().map(|s| crate::model::split_preview(s).1);
    for (i, s) in targets.filter(|s| crate::model::is_image(s)).enumerate() {
        let from = std::path::Path::new(s);
        let Some(name) = from.file_name() else { continue };
        let to = dir.join(format!("{}-{}", i + 1, name.to_string_lossy()));
        if std::fs::hard_link(from, &to).is_err() && std::fs::copy(from, &to).is_err() {
            continue;
        }
        if s == p {
            opened = Some(to);
        }
    }
    opened
}

/// Reads a PNG file into an image egui can show. None for other files and for huge pictures.
fn load_png(path: &std::path::Path) -> Option<egui::ColorImage> {
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")) {
        return None;
    }
    let mut decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).ok()?));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    if w > 8192 || h > 8192 {
        return None;
    }
    let bytes = &buf[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => bytes.to_vec(),
        png::ColorType::Rgb => bytes.chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => bytes.chunks(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        png::ColorType::Grayscale => bytes.iter().flat_map(|g| [*g, *g, *g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    Some(egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba))
}

enum Update {
    /// The result of a version check: the newer version, or None when up to date.
    Found(Option<String>),
    /// `claude update` ended.
    Done(Result<(), String>),
    /// `claude auth login` for a login ended. `task` is the one you signed in from.
    SignedIn { login: String, task: u64, result: Result<(), String> },
}

/// Takes a key press with exactly these modifiers. egui's own `consume_key` also matches with Shift held.
fn take(ctx: &egui::Context, key: K, m: Modifiers) -> bool {
    ctx.input_mut(|i| {
        let hit = i.events.iter().position(|e| {
            matches!(e, Event::Key { key: k, pressed: true, modifiers, .. }
                if *k == key
                    && modifiers.shift == m.shift
                    && modifiers.alt == m.alt
                    && (modifiers.ctrl || modifiers.command) == (m.ctrl || m.command))
        });
        if let Some(p) = hit {
            i.events.remove(p);
        }
        hit.is_some()
    })
}

/// Takes a Ctrl+X that has no selected text in `field` to cut, so it can act on the card.
fn take_clip(ctx: &egui::Context, event: &Event, field: Option<egui::Id>) -> bool {
    if !ctx.input(|i| i.events.contains(event)) {
        return false;
    }
    let selected = field.is_some_and(|f| {
        ctx.memory(|m| m.has_focus(f))
            && egui::TextEdit::load_state(ctx, f).and_then(|s| s.cursor.char_range()).is_some_and(|r| !r.is_empty())
    });
    if selected {
        return false;
    }
    ctx.input_mut(|i| i.events.retain(|e| e != event));
    true
}

/// Drops typed letters when no field has focus, so a key like `r` does not land in the reply box it opens.
fn drop_text(ctx: &egui::Context) {
    ctx.input_mut(|i| i.events.retain(|e| !matches!(e, Event::Text(_))));
}

/// Brings the window to the front when another start of Dispatch asks for it.
fn watch_raise(ctx: &egui::Context) {
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(300));
            if store::take_raise() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                ctx.request_repaint();
            }
        }
    });
}

impl Drop for App {
    /// Running turns go on in their runners. The next start of Dispatch follows them again.
    fn drop(&mut self) {
        self.save_now();
    }
}

impl eframe::App for App {
    /// Ctrl+Shift+C/X/V copy, cut and paste like in a terminal. egui-winit maps only Ctrl+C/X/V.
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        for e in &mut raw_input.events {
            let egui::Event::Key { key, pressed: true, modifiers, .. } = *e else { continue };
            if !(modifiers.command && modifiers.shift && !modifiers.alt) {
                continue;
            }
            match key {
                egui::Key::C => *e = egui::Event::Copy,
                egui::Key::X => *e = egui::Event::Cut,
                // The clipboard text (or image) comes as a Paste event in the next frame.
                egui::Key::V => ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste),
                _ => {}
            }
        }
        // egui pastes the text when the clipboard has text and an image. A copied image from a
        // browser (Messenger) also carries text, so the image goes first where images are taken.
        if self.new.is_none() && !matches!(self.screen, Screen::Task(_)) {
            return;
        }
        for e in &mut raw_input.events {
            if matches!(e, egui::Event::Paste(_))
                && let Ok(img) = arboard::Clipboard::new().and_then(|mut c| c.get_image())
            {
                let img = egui::ColorImage::from_rgba_unmultiplied([img.width, img.height], &img.bytes);
                *e = egui::Event::PasteImage(std::sync::Arc::new(img));
            }
        }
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
        crate::theme::window::title_bar(ui, &t, "Dispatch");
        self.take_events();
        self.check_usage();
        self.check_update();
        self.take_inbox();
        self.sweep_done();
        self.take_tickets();
        self.check_stops();
        self.tick_mcp();
        self.tick_skills(&ctx);
        self.tick_stats();
        if std::mem::take(&mut self.blur_reply)
            && let Screen::Task(id) = self.screen
            && self.drafts.get(&id).is_none_or(|d| d.trim().is_empty())
        {
            ctx.memory_mut(|m| m.surrender_focus(views::task::reply_id(id)));
        }
        if let Screen::Task(id) = self.screen
            && self.task(id).is_none_or(|t| t.archived)
        {
            self.screen = Screen::Board;
        }
        if self.demo {
            let beat = (ctx.input(|i| i.time) / 0.9) as u64;
            if beat != self.demo_beat {
                self.demo_beat = beat;
                demo::step(&mut self.board, beat);
            }
        }
        self.track_selection();
        self.keys(&ctx);
        self.track_selection();
        self.tick_graph(ctx.input(|i| i.time));
        if self.dirty && self.saved.elapsed() > Duration::from_millis(800) {
            self.save_now();
        }
        if !self.runs.is_empty() || self.demo {
            // About 30 frames a second, so the working animation is smooth.
            ctx.request_repaint_after(Duration::from_millis(33));
        } else {
            ctx.request_repaint_after(Duration::from_secs(20));
        }
        egui::Frame::NONE.fill(t.base).inner_margin(Margin { left: 24, right: 24, top: 18, bottom: 14 }).show(
            ui,
            |ui| {
                ui.set_min_size(ui.available_size());
                views::show(ui, &t, self);
            },
        );
        if self.new.is_some() {
            views::new::show(&ctx, &t, self);
        }
        if self.rename.is_some() {
            views::rename::show(&ctx, &t, self);
        }
        if self.settings_form.is_some() {
            views::settings::show(&ctx, &t, self);
        }
        self.bug.show(&ctx, &t);
        if self.mcp_form.is_some() {
            views::mcp::show(&ctx, &t, self);
        }
        if self.resets_form.is_some() {
            views::resets::show(&ctx, &t, self);
        }
        if self.agents_form.is_some() {
            views::agents::show(&ctx, &t, self);
        }
        if self.looks_form.is_some() {
            views::looks::show(&ctx, &t, self);
        }
        self.show_toast(&ctx, &t);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_close_request_is_not_a_task() {
        let read = |s: &str| close_request(&serde_json::from_str(s).unwrap());
        assert_eq!(read(r#"{"archive":[3,4]}"#), Some((vec![3, 4], false)));
        assert_eq!(read(r#"{"done":[5]}"#), Some((vec![5], true)));
        assert_eq!(read(r#"{"title":"done","prompt":"archive"}"#), None);
    }
}
