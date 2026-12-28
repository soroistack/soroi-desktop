use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, ColorImage, CornerRadius, CursorIcon, Event, Frame, Id, Key, Margin, Modifiers, Order, Rect, Sense,
    Stroke, StrokeKind, Ui, ViewportCommand, pos2, vec2,
};

use crate::auth;
use crate::browse::{self, Browse, Found, Scope, Update};
use crate::check::{self, After, Helper, Level, Msg, Note, Pkg, Report};
use crate::list::{self, SortKey, Tab};
use crate::pm;
use crate::progress::{Plan, Progress};
use crate::settings::Settings;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{self, Choice, Palette, Theme, W};
use crate::upgrade;
use crate::views;

/// A check older than this runs again while the window is open.
const STALE: Duration = Duration::from_secs(60 * 60);

#[derive(Default)]
pub struct Options {
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    pub select: Option<String>,
    pub filter: Option<String>,
    pub tab: Option<Tab>,
    pub confirm: bool,
    /// With `--demo` and `--ask`: starts the job at once, with made-up output, for screenshots.
    pub run: bool,
    pub theme_menu: bool,
    pub demo: bool,
    pub page: Option<Page>,
    pub query: Option<String>,
    pub scope: Option<Scope>,
    pub ask: Option<Ask>,
    /// With `--demo`: opens the password dialog, for screenshots.
    pub password: bool,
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
                "--confirm" => o.confirm = true,
                "--run" => o.run = true,
                "--theme-menu" => o.theme_menu = true,
                "--demo" => o.demo = true,
                "--password" => o.password = true,
                "--page" => o.page = Some(Page::from_key(&value()?).ok_or("unknown page")?),
                "--query" => o.query = Some(value()?),
                "--update" => {
                    let name = value()?;
                    o.page = Some(Page::Updates);
                    o.select = Some(name);
                    o.ask = Some(Ask::Update);
                }
                "--scope" => o.scope = Some(Scope::from_key(&value()?).ok_or("unknown scope")?),
                "--ask" => {
                    o.ask = Some(match value()?.as_str() {
                        "install" => Ask::Install,
                        "remove" => Ask::Remove,
                        "update" => Ask::Update,
                        _ => return Err("--ask takes install, remove or update".into()),
                    })
                }
                _ => return Err(format!("unknown argument {a}")),
            }
        }
        Ok(o)
    }
}

struct Confirm {
    title: String,
    body: String,
    cmd: String,
    notes: Vec<Note>,
    attention_head: &'static str,
    other_head: &'static str,
    link: Option<(String, String)>,
    action: &'static str,
    anyway: &'static str,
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

/// Package table state that the views read and change.
#[derive(Default)]
pub struct Table {
    pub rows: Vec<usize>,
    pub dirty: bool,
    pub selected: Option<String>,
    pub scroll_to_selected: bool,
    pub offset: f32,
    pub view_h: f32,
    pub focus_search: bool,
}

pub enum Run {
    Idle,
    Checking { rx: Receiver<Msg>, step: String, since: Instant },
    Terminal { rx: Receiver<Option<i32>>, terminal: String, job: Box<Job> },
    /// The job runs without a terminal. Its output goes to `App::log`.
    Background { rx: Receiver<upgrade::Out>, job: Box<Job>, since: Instant },
}

/// The output of the last background job. It stays open after a failure, so the person can read why.
pub struct JobLog {
    pub job: Job,
    pub title: String,
    /// The version change per package, old and new. Old is empty for a first install.
    pub versions: HashMap<String, (String, String)>,
    pub started: Instant,
    /// How long the job ran, once it ended.
    pub took: Option<Duration>,
    pub lines: Vec<String>,
    /// `None` while it runs, then whether it finished well.
    pub ok: Option<bool>,
    pub progress: Progress,
    /// The raw output shows under the progress.
    pub details: bool,
    /// Folded into a small card in the corner, so the person can use the window.
    pub hidden: bool,
    /// After a good exit: when the view last moved a stage on.
    pub finished: Option<Instant>,
    /// What the job left to do by hand.
    pub after: After,
}

/// sudo waits for the password the person types in the window.
pub struct PasswordAsk {
    pub ask: auth::Ask,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Updates,
    Packages,
}

impl Page {
    pub const ALL: [Page; 2] = [Page::Updates, Page::Packages];

    pub fn label(self) -> &'static str {
        match self {
            Page::Updates => "Updates",
            Page::Packages => "Packages",
        }
    }

    fn from_key(s: &str) -> Option<Page> {
        Page::ALL.into_iter().find(|p| p.label().eq_ignore_ascii_case(s))
    }
}

/// What a terminal runs. The confirm dialog shows it first.
#[derive(Clone, Debug)]
pub enum Job {
    Upgrade,
    /// One package, or the ones marked with Space.
    Install(Vec<Found>),
    Remove(Found),
    Update(Vec<Update>),
}

impl Job {
    /// The job in the terminal's last line and in toasts: "Install finished".
    pub fn noun(&self) -> &'static str {
        match self {
            Job::Upgrade => "Upgrade",
            Job::Install(_) => "Install",
            Job::Remove(_) => "Removal",
            Job::Update(_) => "Update",
        }
    }

    /// The job's result: "35 packages upgraded".
    pub fn did(&self) -> &'static str {
        match self {
            Job::Upgrade => "upgraded",
            Job::Install(_) => "installed",
            Job::Remove(_) => "removed",
            Job::Update(_) => "updated",
        }
    }

    pub fn doing(&self) -> String {
        match self {
            Job::Upgrade => "Upgrading".into(),
            Job::Install(fs) => match fs.as_slice() {
                [f] => format!("Installing {}", f.name),
                _ => format!("Installing {} packages", fs.len()),
            },
            Job::Remove(f) => format!("Removing {}", f.name),
            Job::Update(us) => match us.as_slice() {
                [u] => format!("Updating {}", u.name),
                _ => format!("Updating {} packages", us.len()),
            },
        }
    }
}

/// `--ask`: opens the install, remove or update dialog for the selected package, for screenshots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Install,
    Remove,
    Update,
}

pub struct App {
    pub run: Run,
    pub report: Option<Report>,
    pub error: Option<String>,
    checked_at: Option<Instant>,
    pub settings: Settings,
    pub filter: String,
    pub tab: Tab,
    pub table: Table,
    /// Updates marked with Space, by name. They stay marked when the filter hides them.
    pub marked: BTreeSet<String>,
    /// The arrows moved the selection since the last edit of the search text. Space then marks instead of typing.
    navigated: bool,
    pub host: String,
    demo: bool,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub theme_menu: bool,
    pub bug: soroi_desktop_report::BugDialog,
    pub theme_button: Rect,
    /// Tab arrives through `raw_input_hook`, before egui can use it to move the keyboard focus.
    tab_pressed: bool,
    pub confirm: Option<Job>,
    pub log: Option<JobLog>,
    run_at_once: bool,
    pub terminal: Option<upgrade::Terminal>,
    /// The terminal that runs pacdiff. Upkeep checks again when it closes.
    pacdiff: Option<std::sync::mpsc::Receiver<Option<i32>>>,
    pub root: Option<auth::Root>,
    auth: Option<auth::Auth>,
    pub password: Option<PasswordAsk>,
    pub page: Page,
    pub browse: Browse,
    ask: Option<Ask>,
    /// AUR packages the last upgrade left to rebuild. Only the check before it can tell.
    rebuild: Vec<String>,
    toast: Option<Toast>,
    shot: Option<Shot>,
    select_name: Option<String>,
}

/// AUR packages that the upgrade in this report leaves to rebuild. The ones it builds anyway need no second build.
fn to_rebuild(r: Option<&Report>) -> Vec<String> {
    let Some(r) = r else { return Vec::new() };
    let mut v: Vec<String> = r.notes.iter().filter(|n| n.tag == "AUR rebuild").flat_map(|n| n.items.clone()).collect();
    v.retain(|n| r.pkgs.iter().all(|p| p.name != *n));
    v.sort();
    v.dedup();
    v
}

/// The stage order for a job: pacman installs the repo packages first, then the AUR ones build.
fn plan(aur: impl Iterator<Item = bool>) -> Plan {
    let (mut repo, mut built) = (false, false);
    for a in aur {
        if a { built = true } else { repo = true }
    }
    match (repo, built) {
        (true, true) => Plan::Mixed,
        (false, true) => Plan::Aur,
        _ => Plan::Repo,
    }
}

/// A finished job's view shows each stage it skipped for this long. Then the result of a full upgrade stays until
/// the person closes it, because they are often away by then. Smaller jobs close after `FINISH_HOLD`.
const FINISH_STEP: Duration = Duration::from_millis(220);
const FINISH_HOLD: Duration = Duration::from_millis(2600);

pub const SEARCH_ID: &str = "upkeep-search";

/// A package on the Packages page that can join a marked install or update.
pub fn can_mark(f: &Found) -> bool {
    f.repo != "local" && (f.installed.is_none() || f.outdated())
}
pub const FIND_ID: &str = "upkeep-find";

/// Arrow, page and end keys with the rows each one moves. The first four also work while the search field
/// has focus. Home and End stay with the text there.
fn steps(page: isize) -> [(Key, isize); 6] {
    [
        (Key::ArrowDown, 1),
        (Key::ArrowUp, -1),
        (Key::PageDown, page),
        (Key::PageUp, -page),
        (Key::Home, isize::MIN / 2),
        (Key::End, isize::MAX / 2),
    ]
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        // Screenshots start from the defaults, so they never show this machine's saved choices.
        let mut settings = if opts.screenshot.is_some() { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let shot = opts.screenshot.map(|path| Shot {
            path,
            frames: 0,
            requested: false,
            image: Arc::new(Mutex::new(None)),
            started: Instant::now(),
        });
        let upgrade = opts.demo || opts.confirm || opts.tab.is_some() || opts.filter.is_some() || opts.select.is_some();
        let host = if opts.demo { crate::demo::HOST.to_string() } else { hostname() };
        let mut app = App {
            run: Run::Idle,
            report: None,
            error: None,
            checked_at: None,
            settings,
            filter: opts.filter.unwrap_or_default(),
            tab: opts.tab.unwrap_or(Tab::All),
            table: Table {
                rows: Vec::new(),
                dirty: true,
                selected: None,
                scroll_to_selected: false,
                offset: 0.0,
                view_h: 0.0,
                focus_search: false,
            },
            marked: BTreeSet::new(),
            navigated: false,
            host,
            demo: opts.demo,
            system_palette: theme::detect_system(),
            applied: None,
            theme_menu: opts.theme_menu,
            bug: Default::default(),
            theme_button: Rect::NOTHING,
            tab_pressed: false,
            confirm: None,
            log: None,
            run_at_once: opts.run && opts.demo,
            terminal: upgrade::find(),
            pacdiff: None,
            root: auth::Root::detect(matches!(Helper::detect(), Helper::Apt { sudo: false })),
            auth: None,
            password: opts.password.then(|| PasswordAsk { ask: auth::Ask::demo(), text: String::new() }).filter(|_| opts.demo),
            page: Page::Updates,
            browse: Browse::new(opts.query.unwrap_or_default(), opts.scope.unwrap_or(Scope::All)),
            ask: opts.ask,
            rebuild: Vec::new(),
            toast: None,
            shot,
            select_name: opts.select,
        };
        if opts.confirm {
            app.confirm = Some(Job::Upgrade);
        }
        // Most of the time the person comes to find one package. The other options are about the upgrade.
        app.set_page(opts.page.unwrap_or(if upgrade { Page::Updates } else { Page::Packages }));
        app.browse.preload(&cc.egui_ctx);
        app.check(&cc.egui_ctx);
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

    pub fn checking(&self) -> bool {
        matches!(self.run, Run::Checking { .. })
    }

    pub fn busy(&self) -> bool {
        !matches!(self.run, Run::Idle)
    }

    pub fn check(&mut self, ctx: &egui::Context) {
        if self.busy() {
            return;
        }
        let rx = check::spawn(ctx.clone(), self.demo, self.page == Page::Packages);
        self.run = Run::Checking { rx, step: "Starting".into(), since: Instant::now() };
    }

    pub fn selected_pkg(&self) -> Option<&Pkg> {
        let name = self.table.selected.as_deref()?;
        self.report.as_ref()?.pkgs.iter().find(|p| p.name == name)
    }

    pub fn change(&mut self, f: impl FnOnce(&mut Settings)) {
        f(&mut self.settings);
        self.settings.save();
        self.table.dirty = true;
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
    }

    pub fn ask_upgrade(&mut self) {
        if self.report.as_ref().is_some_and(|r| !r.pkgs.is_empty()) && !self.busy() {
            self.confirm = Some(Job::Upgrade);
        }
    }

    /// Opens the confirm dialog for an install or a removal. Pacman and dpkg take one transaction at a time.
    pub fn ask(&mut self, job: Job) {
        match &self.run {
            Run::Terminal { terminal, .. } => {
                let detail = format!("Close the {terminal} window first");
                self.toast(false, &format!("{} is busy", pm::title()), &detail);
                return;
            }
            Run::Background { job, .. } => {
                let detail = format!("{} runs now. Wait until it ends", job.noun());
                self.toast(false, &format!("{} is busy", pm::title()), &detail);
                return;
            }
            _ => {}
        }
        if self.job_command(&job).is_none() {
            let detail = format!("The package name has characters {} does not use", pm::name());
            self.toast(false, "Upkeep cannot run this", &detail);
            return;
        }
        self.confirm = Some(job);
    }

    pub fn helper(&self) -> Helper {
        self.report.as_ref().map_or_else(Helper::detect, |r| r.helper)
    }

    fn job_command(&self, job: &Job) -> Option<String> {
        match job {
            Job::Upgrade => Some(self.command().to_string()),
            Job::Install(fs) => browse::install_command(fs, self.helper()),
            Job::Remove(f) => browse::remove_command(f, self.helper()),
            Job::Update(us) => browse::update_command(us, self.helper()),
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let mut done = None;
        match &mut self.run {
            Run::Checking { rx, step, .. } => {
                while let Ok(m) = rx.try_recv() {
                    match m {
                        Msg::Step(s) => *step = s,
                        Msg::Synced => self.browse.synced(ctx),
                        Msg::Done(r) => done = Some(*r),
                    }
                }
                if let Some(r) = done {
                    self.run = Run::Idle;
                    self.checked_at = Some(Instant::now());
                    match r {
                        Ok(mut rep) => {
                            rep.after.rebuild = self.rebuild.clone();
                            self.browse.use_report(&rep);
                            self.report = Some(rep);
                            self.error = None;
                        }
                        Err(e) => self.error = Some(e),
                    }
                    self.table.dirty = true;
                }
            }
            Run::Terminal { rx, terminal, job } => {
                if let Ok(code) = rx.try_recv() {
                    let what = job.noun();
                    if code == Some(0) && matches!(**job, Job::Upgrade) {
                        self.rebuild = to_rebuild(self.report.as_ref());
                    }
                    let (ok, title) = match code {
                        Some(0) => (true, format!("{what} finished")),
                        Some(c) => (false, format!("{what} stopped with exit code {c}")),
                        None => (false, format!("{terminal} closed")),
                    };
                    self.toast(ok, &title, "Checking again");
                    self.run = Run::Idle;
                    self.browse.refresh(ctx);
                    self.check(ctx);
                }
            }
            Run::Background { rx, job, .. } => {
                let mut end = None;
                while let Ok(m) = rx.try_recv() {
                    match m {
                        upgrade::Out::Line(l) => {
                            if let Some(log) = &mut self.log {
                                log.progress.feed(&l);
                                log.lines.push(l);
                                // Long AUR builds print a lot. The start and the end tell what happened.
                                if log.lines.len() > 4000 {
                                    log.lines.drain(1..1001);
                                }
                            }
                        }
                        upgrade::Out::Bar(b) => {
                            if let Some(log) = &mut self.log {
                                log.progress.bar(b);
                            }
                        }
                        upgrade::Out::Done(code) => end = Some(code),
                    }
                }
                if let Some(code) = end {
                    let what = job.noun();
                    let ok = code == Some(0);
                    if !ok && self.log.as_ref().is_some_and(|l| upgrade::no_agent(&l.lines)) {
                        let job = (**job).clone();
                        self.log = None;
                        self.run = Run::Idle;
                        self.start_job(ctx, job);
                        if let Run::Terminal { terminal, .. } = &self.run {
                            let detail = format!("No password helper runs on this desktop. It runs in {terminal} instead");
                            self.toast(false, &format!("{what} moved to the terminal"), &detail);
                        }
                    } else {
                        self.finish_background(ctx, code, what);
                    }
                }
            }
            Run::Idle => {
                if let Some(p) = self.password.take() {
                    p.ask.answer(None);
                }
                if self.shot.is_none() && self.checked_at.is_some_and(|t| t.elapsed() > STALE) {
                    self.check(ctx);
                }
            }
        }
        if let Some(a) = &self.auth {
            while let Ok(ask) = a.asks.try_recv() {
                match &self.password {
                    // sudo asks one at a time. A second request at once gets no password.
                    Some(_) => ask.answer(None),
                    None => self.password = Some(PasswordAsk { ask, text: String::new() }),
                }
            }
        }
        self.finish_tick(ctx);
        self.browse.poll(ctx, self.page == Page::Packages);
        self.select_found(ctx);
        if self.table.dirty {
            self.table.rows = match &self.report {
                Some(r) => list::rows(r, self.tab, &self.filter, self.settings.sort, self.settings.desc),
                None => Vec::new(),
            };
            self.table.dirty = false;
            // A selected row that the filter hides gives way to the first one, so the arrows start there.
            if let (Some(r), Some(n)) = (&self.report, &self.table.selected)
                && !self.table.rows.iter().any(|&i| &r.pkgs[i].name == n)
            {
                self.table.selected = self.table.rows.first().map(|&i| r.pkgs[i].name.clone());
            }
            self.select_by_name();
        }
        if !self.busy() {
            ctx.request_repaint_after(Duration::from_secs(30));
        }
    }

    /// Keeps the side panel's details loading for the selected package. `--select` and `--ask` act once.
    fn select_found(&mut self, ctx: &egui::Context) {
        if self.page != Page::Packages {
            return;
        }
        let b = &mut self.browse;
        if let Some(name) = &self.select_name
            && b.table.selected.is_none()
            && let Some(&i) = b
                .table
                .rows
                .iter()
                .find(|&&i| b.list()[i].name == *name)
                .or_else(|| b.table.rows.iter().find(|&&i| b.list()[i].name.contains(name.as_str())))
        {
            b.table.selected = Some(b.list()[i].key());
        }
        let Some(f) = b.selected().cloned() else { return };
        b.want_details(&f, ctx);
        if b.details.get(&f.key()).is_some_and(Option::is_some)
            && let Some(ask) = self.ask.take()
        {
            match ask {
                Ask::Install => self.ask(Job::Install(vec![f])),
                Ask::Remove => self.ask(Job::Remove(f)),
                Ask::Update => self.ask_update_found(&f),
            }
        }
    }

    pub fn set_page(&mut self, page: Page) {
        self.page = page;
        self.theme_menu = false;
        if page == Page::Packages && self.browse.table.selected.is_none() {
            self.browse.table.focus_search = true;
            self.navigated = false;
        }
    }

    /// `--select`: picks the visible package with this name, else the first whose name has the text.
    /// `--ask update` (and `--update`) then opens its dialog, or says it is up to date.
    fn select_by_name(&mut self) {
        let Some(name) = &self.select_name else { return };
        let Some(r) = &self.report else { return };
        // `--update a,b`: marks the packages that have an update and asks for them in one go.
        if name.contains(',') && self.page == Page::Updates && self.ask == Some(Ask::Update) {
            let wanted: Vec<String> = name.split(',').map(|n| n.trim().to_string()).collect();
            let found: Vec<String> =
                r.pkgs.iter().filter(|p| p.old.is_some() && wanted.contains(&p.name)).map(|p| p.name.clone()).collect();
            self.ask = None;
            self.select_name = None;
            if found.is_empty() {
                return self.toast(true, "Up to date", "None of these packages has an update waiting");
            }
            self.marked = found.into_iter().collect();
            return self.ask_update_marked();
        }
        let rows = &self.table.rows;
        let found = rows
            .iter()
            .find(|&&i| r.pkgs[i].name == *name)
            .or_else(|| rows.iter().find(|&&i| r.pkgs[i].name.contains(name.as_str())))
            .map(|&i| r.pkgs[i].name.clone());
        let update = self.page == Page::Updates && self.ask == Some(Ask::Update);
        match found {
            Some(n) => {
                self.table.selected = Some(n);
                if update {
                    self.ask = None;
                    self.ask_update_selected();
                }
            }
            None if update => {
                let name = name.clone();
                self.ask = None;
                self.select_name = None;
                self.toast(true, "Up to date", &format!("{name} has no update waiting"));
            }
            None => {}
        }
    }

    /// Opens the dialog that updates the selected package of the Updates page alone.
    pub fn ask_update_selected(&mut self) {
        match self.selected_pkg().map(Update::from_pkg) {
            Some(Some(u)) => self.ask(Job::Update(vec![u])),
            Some(None) => self.toast(false, "Not installed yet", "The upgrade installs this package as a new dependency"),
            None => {}
        }
    }

    /// The Packages page knows only the versions, so the notes come from the last check.
    pub fn ask_update_found(&mut self, f: &Found) {
        match &f.installed {
            None => return self.toast(false, "Not installed", &f.name),
            Some(_) if !f.outdated() && !f.is_aur() && !self.browse.fresh && self.checking() => {
                return self.toast(false, "Not known yet", "Upkeep still looks for newer versions in the repos");
            }
            Some(v) if !f.outdated() => return self.toast(true, "Up to date", &format!("{} {v}", f.name)),
            _ => {}
        }
        let notes = self.report.as_ref().and_then(|r| r.pkgs.iter().find(|p| p.name == f.name)).map(|p| p.notes.clone()).unwrap_or_default();
        if let Some(u) = Update::from_found(f, notes) {
            self.ask(Job::Update(vec![u]));
        }
    }

    /// Space and Ctrl+click on the Updates page. A new package comes only with the full upgrade.
    pub fn toggle_update(&mut self, name: &str) {
        if self.marked.remove(name) {
            return;
        }
        let new = self.report.as_ref().and_then(|r| r.pkgs.iter().find(|p| p.name == name)).is_some_and(|p| p.old.is_none());
        if new {
            self.toast(false, "Not installed yet", "The upgrade installs this package as a new dependency");
        } else {
            self.marked.insert(name.to_string());
        }
    }

    /// Space and Ctrl+click on the Packages page.
    pub fn toggle_found(&mut self, f: &Found) {
        let k = f.key();
        if self.browse.marked.remove(&k).is_some() {
            return;
        }
        if !can_mark(f) {
            self.toast(false, "Nothing to do", "This package is installed and up to date");
        } else {
            self.browse.marked.insert(k, f.clone());
        }
    }

    fn mark_selected(&mut self) {
        match self.page {
            Page::Updates => {
                if let Some(n) = self.table.selected.clone() {
                    self.toggle_update(&n);
                }
            }
            Page::Packages => {
                if let Some(f) = self.browse.selected().cloned() {
                    self.toggle_found(&f);
                }
            }
        }
    }

    /// The rows the search shows that Space could mark, and how many of them are marked.
    pub fn match_marks(&self) -> (usize, usize) {
        match self.page {
            Page::Updates => {
                let Some(r) = &self.report else { return (0, 0) };
                let names: Vec<&String> = self.table.rows.iter().map(|&i| &r.pkgs[i]).filter(|p| p.old.is_some()).map(|p| &p.name).collect();
                (names.len(), names.iter().filter(|n| self.marked.contains(**n)).count())
            }
            Page::Packages => {
                let list = self.browse.list();
                let keys: Vec<String> = self.browse.table.rows.iter().map(|&i| &list[i]).filter(|f| can_mark(f)).map(Found::key).collect();
                (keys.len(), keys.iter().filter(|k| self.browse.marked.contains_key(*k)).count())
            }
        }
    }

    /// Ctrl+A and the Mark all button. Marks every row the search shows, or unmarks them when all are marked.
    pub fn toggle_matches(&mut self) {
        let (n, on) = self.match_marks();
        if n == 0 {
            return self.toast(false, "Nothing to mark", "No package in the list can install or update");
        }
        let unmark = on == n;
        match self.page {
            Page::Updates => {
                let Some(r) = &self.report else { return };
                for p in self.table.rows.iter().map(|&i| &r.pkgs[i]).filter(|p| p.old.is_some()) {
                    if unmark {
                        self.marked.remove(&p.name);
                    } else {
                        self.marked.insert(p.name.clone());
                    }
                }
            }
            Page::Packages => {
                let list = self.browse.list();
                let fs: Vec<Found> = self.browse.table.rows.iter().map(|&i| &list[i]).filter(|f| can_mark(f)).cloned().collect();
                for f in fs {
                    if unmark {
                        self.browse.marked.remove(&f.key());
                    } else {
                        self.browse.marked.insert(f.key(), f);
                    }
                }
            }
        }
    }

    pub fn clear_marks(&mut self) {
        self.marked.clear();
        self.browse.marked.clear();
    }

    /// The marked packages of the Packages page, with the newest state the list has of each.
    fn marked_found(&self) -> Vec<Found> {
        let list = self.browse.list();
        self.browse.marked.iter().map(|(k, f)| list.iter().find(|x| &x.key() == k).unwrap_or(f).clone()).collect()
    }

    /// Packages page: how many of the marked ones can install and how many can update.
    pub fn marked_counts(&self) -> (usize, usize) {
        let v = self.marked_found();
        let install = v.iter().filter(|f| f.installed.is_none() && f.repo != "local").count();
        let update = v.iter().filter(|f| Update::from_found(f, Vec::new()).is_some()).count();
        (install, update)
    }

    pub fn ask_update_marked(&mut self) {
        let us: Vec<Update> = match self.page {
            Page::Updates => {
                let Some(r) = &self.report else { return };
                r.pkgs.iter().filter(|p| self.marked.contains(&p.name)).filter_map(Update::from_pkg).collect()
            }
            Page::Packages => {
                let notes = |f: &Found| self.report.as_ref().and_then(|r| r.pkgs.iter().find(|p| p.name == f.name)).map(|p| p.notes.clone()).unwrap_or_default();
                self.marked_found().iter().filter_map(|f| Update::from_found(f, notes(f))).collect()
            }
        };
        if us.is_empty() {
            self.toast(false, "Nothing to update", "None of the marked packages has a newer version");
        } else {
            self.ask(Job::Update(us));
        }
    }

    pub fn ask_install_marked(&mut self) {
        let fs: Vec<Found> = self.marked_found().into_iter().filter(|f| f.installed.is_none() && f.repo != "local").collect();
        if fs.is_empty() {
            self.toast(false, "Nothing to install", "The marked packages are installed already");
        } else {
            self.ask(Job::Install(fs));
        }
    }

    /// Typing in a search field edits the text. Space marks only after the arrows moved the selection.
    fn space_marks(&mut self, ctx: &egui::Context) -> bool {
        let edited = ctx.input(|i| {
            i.events.iter().any(|e| match e {
                Event::Text(t) => t != " ",
                Event::Key { key: Key::Backspace | Key::Delete, pressed: true, .. } => true,
                _ => false,
            })
        });
        if edited {
            self.navigated = false;
        }
        if !self.navigated || !ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space)) {
            return false;
        }
        ctx.input_mut(|i| i.events.retain(|e| !matches!(e, Event::Text(t) if t == " ")));
        self.mark_selected();
        true
    }

    /// Ctrl+A marks every match. In a search field it selects the text until the arrows moved the selection.
    fn select_all_marks(&mut self, ctx: &egui::Context, typing: bool) {
        if (!typing || self.navigated) && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::A)) {
            self.toggle_matches();
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.bug.is_open() {
            return;
        }
        let tab = std::mem::take(&mut self.tab_pressed);
        if self.confirm.is_some() || self.password.is_some() {
            return;
        }
        // An open job dialog takes the keys, so Esc closes it instead of acting on the page behind.
        if let Some(log) = &mut self.log
            && !(log.hidden && log.ok.is_none())
        {
            let esc = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
            let enter = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
            if log.ok.is_none() {
                log.hidden |= esc;
            } else if esc || enter {
                self.log = None;
            }
            return;
        }
        let press = |k: Key, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        if press(Key::Num1, Modifiers::COMMAND) {
            self.set_page(Page::Updates);
        }
        if press(Key::Num2, Modifiers::COMMAND) {
            self.set_page(Page::Packages);
        }
        if press(Key::F5, Modifiers::NONE) || press(Key::R, Modifiers::COMMAND) {
            self.check(ctx);
        }
        if press(Key::U, Modifiers::COMMAND | Modifiers::SHIFT) {
            let marks = match self.page {
                Page::Updates => !self.marked.is_empty(),
                Page::Packages => !self.browse.marked.is_empty(),
            };
            if marks {
                self.ask_update_marked();
            } else {
                match self.page {
                    Page::Updates => self.ask_update_selected(),
                    Page::Packages => {
                        if let Some(f) = self.browse.selected().cloned() {
                            self.ask_update_found(&f);
                        }
                    }
                }
            }
        } else if press(Key::U, Modifiers::COMMAND) {
            self.ask_upgrade();
        }
        if tab {
            self.set_page(match self.page {
                Page::Updates => Page::Packages,
                Page::Packages => Page::Updates,
            });
        }
        match self.page {
            Page::Updates => self.update_keys(ctx),
            Page::Packages => self.package_keys(ctx),
        }
    }

    fn update_keys(&mut self, ctx: &egui::Context) {
        let page = ((self.table.view_h / views::packages::ROW_H) as isize - 1).max(1);
        let typing = ctx.memory(|m| m.has_focus(Id::unique(SEARCH_ID)));
        self.select_all_marks(ctx, typing);
        let press = |k: Key, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        if typing {
            if press(Key::Escape, Modifiers::NONE) {
                self.filter.clear();
                self.table.dirty = true;
                ctx.memory_mut(|m| m.surrender_focus(Id::unique(SEARCH_ID)));
            }
            if press(Key::Enter, Modifiers::NONE) {
                ctx.memory_mut(|m| m.surrender_focus(Id::unique(SEARCH_ID)));
                if self.table.selected.is_none() {
                    self.move_selection(1);
                }
            }
            for (k, step) in &steps(page)[..4] {
                if press(*k, Modifiers::NONE) {
                    self.move_selection(*step);
                    self.navigated = true;
                }
            }
            self.space_marks(ctx);
            return;
        }
        if press(Key::Escape, Modifiers::NONE) {
            if self.theme_menu {
                self.theme_menu = false;
            } else if !self.filter.is_empty() {
                self.filter.clear();
                self.table.dirty = true;
            } else if !self.marked.is_empty() {
                self.marked.clear();
            } else {
                self.table.selected = None;
            }
        }
        if press(Key::Slash, Modifiers::NONE) || press(Key::F, Modifiers::COMMAND) {
            self.table.focus_search = true;
            self.navigated = false;
        }
        if press(Key::Space, Modifiers::NONE) {
            self.mark_selected();
        }
        if press(Key::Enter, Modifiers::NONE)
            && let Some(url) = self.selected_pkg().map(Pkg::page)
        {
            self.open(&url);
        }
        for (k, step) in steps(page) {
            if press(k, Modifiers::NONE) {
                self.move_selection(step);
            }
        }
    }

    fn package_keys(&mut self, ctx: &egui::Context) {
        let page = ((self.browse.table.view_h / views::packages::ROW_H) as isize - 1).max(1);
        let id = Id::unique(FIND_ID);
        let typing = ctx.memory(|m| m.has_focus(id));
        self.select_all_marks(ctx, typing);
        let press = |k: Key, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        if press(Key::I, Modifiers::COMMAND) {
            if !self.browse.marked.is_empty() {
                self.ask_install_marked();
            } else if let Some(f) = self.browse.selected().filter(|f| f.installed.is_none()).cloned() {
                self.ask(Job::Install(vec![f]));
            }
        }
        if typing {
            if press(Key::Escape, Modifiers::NONE) {
                if self.browse.query.is_empty() {
                    ctx.memory_mut(|m| m.surrender_focus(id));
                } else {
                    self.browse.query.clear();
                    self.browse.edited();
                }
            }
            if press(Key::Enter, Modifiers::NONE) {
                if self.browse.scope != Scope::Installed && self.browse.query.trim() != self.browse.searched {
                    self.browse.search_now(ctx);
                }
                ctx.memory_mut(|m| m.surrender_focus(id));
                if self.browse.table.selected.is_none() {
                    self.move_found(1);
                }
            }
            for (k, step) in &steps(page)[..4] {
                if press(*k, Modifiers::NONE) {
                    self.move_found(*step);
                    self.navigated = true;
                }
            }
            self.space_marks(ctx);
            return;
        }
        if press(Key::Escape, Modifiers::NONE) {
            if self.theme_menu {
                self.theme_menu = false;
            } else if !self.browse.marked.is_empty() {
                self.browse.marked.clear();
            } else if self.browse.table.selected.is_some() {
                self.browse.table.selected = None;
            } else {
                self.browse.table.focus_search = true;
            }
        }
        if press(Key::Slash, Modifiers::NONE) || press(Key::F, Modifiers::COMMAND) {
            self.browse.table.focus_search = true;
            self.navigated = false;
        }
        if press(Key::Space, Modifiers::NONE) {
            self.mark_selected();
        }
        let selected = self.browse.selected().cloned();
        if let Some(f) = selected {
            if press(Key::Enter, Modifiers::NONE)
                && let Some(url) = f.page()
            {
                self.open(&url);
            }
            if press(Key::Delete, Modifiers::NONE) && f.installed.is_some() {
                self.ask(Job::Remove(f));
            }
        }
        for (k, step) in steps(page) {
            if press(k, Modifiers::NONE) {
                self.move_found(step);
            }
        }
    }

    fn move_found(&mut self, step: isize) {
        let b = &self.browse;
        let (rows, list) = (&b.table.rows, b.list());
        if rows.is_empty() {
            return;
        }
        let cur = b.table.selected.as_ref().and_then(|k| rows.iter().position(|&i| &list[i].key() == k));
        let next = match cur {
            None => 0,
            Some(i) => (i as isize).saturating_add(step).clamp(0, rows.len() as isize - 1) as usize,
        };
        self.browse.table.selected = Some(list[rows[next]].key());
        self.browse.table.scroll_to_selected = true;
    }

    fn move_selection(&mut self, step: isize) {
        let Some(r) = &self.report else { return };
        let rows = &self.table.rows;
        if rows.is_empty() {
            return;
        }
        let cur = self.table.selected.as_ref().and_then(|n| rows.iter().position(|&i| &r.pkgs[i].name == n));
        let next = match cur {
            None => 0,
            Some(i) => (i as isize).saturating_add(step).clamp(0, rows.len() as isize - 1) as usize,
        };
        self.table.selected = Some(r.pkgs[rows[next]].name.clone());
        self.table.scroll_to_selected = true;
    }

    pub fn open(&mut self, url: &str) {
        if self.shot.is_some() {
            return;
        }
        if let Err(e) = upgrade::open_url(url) {
            self.toast(false, "Cannot open the page", &e);
        }
    }

    pub fn toast(&mut self, ok: bool, title: &str, detail: &str) {
        self.toast = Some(Toast { ok, title: title.into(), detail: detail.into(), at: Instant::now() });
    }

    pub fn copied(&mut self, ctx: &egui::Context, what: &str) {
        ctx.copy_text(what.to_string());
        self.toast(true, "Copied", what);
    }

    pub fn command(&self) -> &'static str {
        self.report.as_ref().map_or(check::Helper::detect(), |r| r.helper).command()
    }

    /// The job without a terminal. `None` when this machine has no way to get root: no sudo and no pkexec.
    fn background_command(&self, job: &Job) -> Option<String> {
        let h = self.helper();
        if h != Helper::Brew && self.root.is_none() && !self.demo {
            return None;
        }
        match job {
            Job::Upgrade => Some(h.background_upgrade()),
            Job::Update(us) => browse::update_background(us, h),
            Job::Install(fs) => browse::install_background(fs, h),
            Job::Remove(f) => browse::remove_background(f, h),
        }
    }

    /// Answers sudo. `None` cancels: sudo stops and the job fails.
    pub fn answer_password(&mut self, password: Option<String>) {
        if let Some(p) = self.password.take() {
            p.ask.answer(password);
        }
    }

    fn finish_background(&mut self, ctx: &egui::Context, code: Option<i32>, what: &str) {
        let cancelled = self.auth.as_ref().is_some_and(auth::Auth::end);
        self.answer_password(None);
        if cancelled || upgrade::auth_failed(code) {
            self.log = None;
            self.toast(false, &format!("{what} stopped"), "No password was given");
        } else if code == Some(0) {
            let after = self.left_to_do();
            match &mut self.log {
                Some(log) if !log.hidden => {
                    log.ok = Some(true);
                    log.title = format!("{what} finished");
                    log.took = Some(log.started.elapsed());
                    log.finished = Some(Instant::now() - FINISH_STEP);
                    log.after = after;
                }
                _ => {
                    self.log = None;
                    let steps = views::steps::after(&after);
                    self.toast(true, &format!("{what} finished"), steps.first().map_or("Checking again", |s| &s.text));
                }
            }
        } else {
            let detail = code.map_or("It was stopped".to_string(), |c| format!("Exit code {c}. The log shows why"));
            if let Some(log) = &mut self.log {
                log.ok = Some(false);
                log.title = format!("{what} failed");
                log.took = Some(log.started.elapsed());
            }
            self.toast(false, &format!("{what} failed"), &detail);
        }
        self.run = Run::Idle;
        self.browse.refresh(ctx);
        self.check(ctx);
    }

    /// What the background job that just ended well left to do by hand.
    fn left_to_do(&mut self) -> After {
        let Some(log) = &self.log else { return After::default() };
        let upgrade = matches!(log.job, Job::Upgrade);
        // The log has whole seconds, so one second more keeps the first lines of the job.
        let since = crate::date::now() - log.started.elapsed().as_secs() as i64 - 1;
        let mut after = match (self.demo, upgrade) {
            (false, _) => check::after(since),
            (true, true) => crate::demo::upgraded(),
            (true, false) => After::default(),
        };
        if upgrade {
            self.rebuild = to_rebuild(self.report.as_ref());
            after.rebuild = self.rebuild.clone();
        }
        after
    }

    /// Runs the button of a step by hand.
    pub fn step(&mut self, ctx: &egui::Context, act: Option<views::steps::Act>) {
        match act {
            Some(views::steps::Act::Open(url)) => self.open(&url),
            Some(views::steps::Act::Merge) => self.merge_pacnew(ctx),
            None => {}
        }
    }

    /// Moves a finished job's view through its last stages, then closes it unless it was a full upgrade or left
    /// something to do.
    fn finish_tick(&mut self, ctx: &egui::Context) {
        let Some(log) = &mut self.log else { return };
        let Some(at) = log.finished else { return };
        let wait = if log.progress.complete { FINISH_HOLD } else { FINISH_STEP };
        if let Some(left) = wait.checked_sub(at.elapsed()) {
            ctx.request_repaint_after(left);
        } else if log.progress.finish_step() {
            log.finished = Some(Instant::now());
            ctx.request_repaint_after(FINISH_STEP);
        } else if !matches!(log.job, Job::Upgrade) && log.after == After::default() {
            self.log = None;
        }
    }

    fn start_background(&mut self, ctx: &egui::Context, job: Job, cmd: &str) {
        self.confirm = None;
        self.clear_marks();
        let script = if self.demo { crate::demo::JOB_SCRIPT } else { cmd };
        // Homebrew needs no root. Every other job gets Upkeep's sudo.
        if self.auth.is_none() && self.helper() != Helper::Brew && !self.demo && let Some(root) = &self.root {
            match auth::Auth::start(root, ctx.clone()) {
                Ok(a) => self.auth = Some(a),
                Err(e) => return self.toast(false, "Cannot ask for the password", &e),
            }
        }
        let env = self.auth.as_ref().map(auth::Auth::env).unwrap_or_default();
        // pacman draws its download bars only for a terminal. apt and Homebrew stay on a pipe.
        let tty = self.demo || matches!(self.helper(), Helper::Pacman | Helper::Yay | Helper::Paru);
        match upgrade::run_background(script, env, tty, ctx.clone()) {
            Ok((rx, pid)) => {
                if let Some(a) = &self.auth {
                    a.begin(pid);
                }
                let plan = match &job {
                    Job::Upgrade if self.report.as_ref().is_some_and(|r| r.pkgs.iter().any(Pkg::is_aur)) => Plan::Mixed,
                    Job::Install(fs) => plan(fs.iter().map(Found::is_aur)),
                    Job::Update(us) => plan(us.iter().map(|u| u.aur)),
                    _ => Plan::Repo,
                };
                let mut versions: HashMap<_, _> = self
                    .report
                    .iter()
                    .flat_map(|r| &r.pkgs)
                    .map(|p| (p.name.clone(), (p.old.clone().unwrap_or_default(), p.new.clone())))
                    .collect();
                match &job {
                    Job::Install(fs) => {
                        versions.extend(fs.iter().map(|f| (f.name.clone(), (f.installed.clone().unwrap_or_default(), f.version.clone()))));
                    }
                    Job::Update(us) => versions.extend(us.iter().map(|u| (u.name.clone(), (u.old.clone(), u.new.clone())))),
                    Job::Upgrade | Job::Remove(_) => {}
                }
                self.log = Some(JobLog {
                    job: job.clone(),
                    title: job.doing(),
                    versions,
                    started: Instant::now(),
                    took: None,
                    lines: vec![format!("$ {cmd}")],
                    ok: None,
                    progress: Progress::new(plan),
                    details: false,
                    hidden: false,
                    finished: None,
                    after: After::default(),
                });
                self.run = Run::Background { rx, job: Box::new(job), since: Instant::now() };
            }
            Err(e) => self.toast(false, &format!("Cannot start the {}", job.noun().to_lowercase()), &e),
        }
    }

    /// Opens pacdiff in the terminal. It installs pacman-contrib first when pacdiff is missing.
    pub fn merge_pacnew(&mut self, ctx: &egui::Context) {
        let cmd = "command -v pacdiff >/dev/null || sudo pacman -S --needed pacman-contrib && pacdiff --sudo";
        let Some(term) = &self.terminal else {
            self.copied(ctx, cmd);
            return;
        };
        match upgrade::run(term, cmd, "Merge", ctx.clone()) {
            Ok(rx) => self.pacdiff = Some(rx),
            Err(e) => self.toast(false, "Cannot open a terminal", &e),
        }
    }

    fn start_job(&mut self, ctx: &egui::Context, job: Job) {
        self.confirm = None;
        self.clear_marks();
        let Some(cmd) = self.job_command(&job) else { return };
        let Some(term) = &self.terminal else {
            self.copied(ctx, &cmd);
            return;
        };
        match upgrade::run(term, &cmd, job.noun(), ctx.clone()) {
            Ok(rx) => {
                let name = term.name.clone();
                self.toast(true, &format!("{} in {name}", job.doing()), "Upkeep checks again when the window closes");
                self.run = Run::Terminal { rx, terminal: name, job: Box::new(job) };
            }
            Err(e) => self.toast(false, "Cannot open a terminal", &e),
        }
    }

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
        let area = egui::Area::new(Id::unique("theme-menu"))
            .order(Order::Foreground)
            .pivot(Align2::RIGHT_TOP)
            .fixed_pos(pos2(anchor.right(), anchor.bottom() + 8.0))
            .show(ctx, |ui| {
                parts::float_frame(t).inner_margin(Margin::same(6)).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    let p = ui.painter().clone();
                    let (head, _) = ui.allocate_exact_size(vec2(300.0, 30.0), Sense::hover());
                    parts::text(&p, head.left_center() + vec2(10.0, 0.0), Align2::LEFT_CENTER, "Theme", W::SemiBold, 13.0, t.text);
                    let note = if detected {
                        format!("{}, from GTK", system.label())
                    } else {
                        format!("{} for {} mode", system.label(), if system.theme().dark { "dark" } else { "light" })
                    };
                    if theme_row(ui, t, &system.theme(), "System", &note, current == Choice::System).clicked() {
                        pick = Some(Choice::System);
                    }
                    let (sep, _) = ui.allocate_exact_size(vec2(300.0, 9.0), Sense::hover());
                    p.hline(sep.x_range().shrink(8.0), sep.center().y, Stroke::new(1.0, t.hl_med));
                    for palette in Palette::ALL {
                        let note = if palette.theme().dark { "Dark" } else { "Light" };
                        let on = current == Choice::Fixed(palette);
                        if theme_row(ui, t, &palette.theme(), palette.label(), note, on).clicked() {
                            pick = Some(Choice::Fixed(palette));
                        }
                    }
                    let (sep, _) = ui.allocate_exact_size(vec2(300.0, 9.0), Sense::hover());
                    p.hline(sep.x_range().shrink(8.0), sep.center().y, Stroke::new(1.0, t.hl_med));
                    reports = soroi_desktop_report::rows(ui, t, &mut crash, 300.0);
                });
            });
        if let Some(c) = pick {
            self.change(|s| s.theme = c);
        }
        if reports.toggled {
            self.change(|s| s.crash_reports = crash);
        }
        if reports.report {
            self.bug.open();
            self.theme_menu = false;
        }
        let clicked_outside = ctx.input(|i| i.pointer.any_click())
            && ctx
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|pos| !area.response.rect.contains(pos) && !anchor.contains(pos));
        if clicked_outside {
            self.theme_menu = false;
        }
    }

    fn show_confirm(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(job) = self.confirm.clone() else { return };
        let Some(c) = self.confirm_text(&job) else {
            self.confirm = None;
            return;
        };
        let attention: Vec<Note> = c.notes.iter().filter(|x| x.level == Level::Attention).cloned().collect();
        let other: Vec<Note> = c.notes.iter().filter(|x| x.level != Level::Attention).cloned().collect();
        let bg = self.background_command(&job);
        let (action, kind) = if bg.is_none() && self.terminal.is_none() {
            ("Copy command", Btn::Primary)
        } else if !attention.is_empty() {
            (c.anyway, Btn::Danger)
        } else {
            (c.action, if matches!(job, Job::Remove(_)) { Btn::Danger } else { Btn::Primary })
        };
        let mut run = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter)) || std::mem::take(&mut self.run_at_once);
        let mut cancel = false;
        let mut in_terminal = false;
        let mut open = None;
        let modal = egui::Modal::new(Id::unique("confirm"))
            .backdrop_color(t.shade(110))
            .frame(parts::float_frame(t).fill(t.surface).corner_radius(12).inner_margin(Margin::same(20)).shadow(t.shadow()))
            .show(ctx, |ui| {
                ui.set_width(theme::layout::dialog_width(ctx, 460.0));
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.label(egui::RichText::new(&c.title).font(theme::font(W::SemiBold, 16.0)).color(t.text));
                let body = match (&bg, &self.terminal) {
                    (Some(_), _) if pm::brew() => "Runs in the background. The log shows what Homebrew does.".to_string(),
                    (Some(_), _) => {
                        let who = match self.root {
                            Some(auth::Root::Pkexec) => "Your desktop asks for the password when it needs it.".to_string(),
                            _ => format!("Upkeep asks for your password when {} needs it.", pm::name()),
                        };
                        format!("Runs here and takes the default answer to every question {} asks. {who}", pm::name())
                    }
                    (None, Some(term)) => format!("Opens {} and runs the command below. {}", term.name, c.body),
                    (None, None) => "No terminal found. Copy the command and run it in a terminal.".into(),
                };
                ui.add(egui::Label::new(egui::RichText::new(body).font(theme::font(W::Regular, 13.0)).color(t.subtle)).wrap());
                ui.add_space(4.0);
                views::code_line(ui, t, bg.as_deref().unwrap_or(&c.cmd));
                if !attention.is_empty() {
                    ui.add_space(8.0);
                    views::note_box(ui, t, Level::Attention, c.attention_head, &attention, 4);
                }
                if !other.is_empty() {
                    ui.add_space(4.0);
                    views::note_box(ui, t, Level::Caution, c.other_head, &other, 3);
                }
                if let Some((label, url)) = &c.link {
                    ui.add_space(2.0);
                    if views::link(ui, t, label).clicked() {
                        open = Some(url.clone());
                    }
                }
                ui.add_space(12.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let ic = match (&job, &bg) {
                        (Job::Remove(_), _) => Icon::Trash,
                        (_, Some(_)) => Icon::Up,
                        _ => Icon::Terminal,
                    };
                    if parts::button(ui, t, action, kind, Some(ic), Some("Enter")).clicked() {
                        run = true;
                    }
                    if bg.is_some()
                        && self.terminal.is_some()
                        && parts::button(ui, t, "Use terminal", Btn::Secondary, Some(Icon::Terminal), None).clicked()
                    {
                        in_terminal = true;
                    }
                    if parts::button(ui, t, "Cancel", Btn::Ghost, None, Some("Esc")).clicked() {
                        cancel = true;
                    }
                });
            });
        if modal.should_close() {
            cancel = true;
        }
        if let Some(url) = open {
            self.open(&url);
        }
        if in_terminal {
            self.start_job(ctx, job);
        } else if run {
            match bg {
                Some(cmd) => self.start_background(ctx, job, &cmd),
                None => self.start_job(ctx, job),
            }
        } else if cancel {
            self.confirm = None;
        }
    }

    /// The words of the confirm dialog for each job. `None` when there is nothing to run.
    fn confirm_text(&self, job: &Job) -> Option<Confirm> {
        let cmd = self.job_command(job)?;
        let pending = self.report.as_ref().map_or(0, |r| r.pkgs.len());
        Some(match job {
            Job::Upgrade => {
                let r = self.report.as_ref()?;
                let notes = r.notes.iter().filter(|x| x.level == Level::Attention).cloned().collect();
                Confirm {
                    title: format!("Upgrade {}?", crate::format::count(r.pkgs.len(), "package", "packages")),
                    body: format!("{} lists every change and asks before it starts.", pm::title()),
                    cmd,
                    notes,
                    attention_head: "Do this first",
                    other_head: "",
                    link: None,
                    action: if self.background_command(job).is_some() { "Upgrade" } else { "Open terminal" },
                    anyway: "Upgrade anyway",
                }
            }
            Job::Install(fs) => {
                let one = fs.first().filter(|_| fs.len() == 1);
                let aur = fs.iter().filter(|f| f.is_aur()).count();
                let list = browse::names(&fs.iter().map(|f| f.name.clone()).collect::<Vec<_>>(), 6);
                Confirm {
                    title: match one {
                        Some(f) => format!("Install {}?", f.name),
                        None => format!("Install {} packages?", fs.len()),
                    },
                    body: match (one, aur) {
                        (Some(_), 1) => "The AUR helper downloads the PKGBUILD, builds the package and asks before it installs.".into(),
                        (Some(_), _) => format!("{} lists the package and its new dependencies and asks before it starts.", pm::title()),
                        (None, 0) => format!("{list}. {} lists them with their new dependencies and asks before it starts.", pm::title()),
                        (None, n) if n == fs.len() => format!("{list}. The AUR helper builds them one by one and asks before it installs."),
                        (None, _) => format!("{list}. The repo packages install first, then the AUR helper builds the rest."),
                    },
                    cmd,
                    notes: browse::install_notes(fs, pending),
                    attention_head: "Read these first",
                    other_head: "Good to know",
                    link: one.and_then(Found::pkgbuild).map(|u| ("Read the PKGBUILD".to_string(), u)),
                    action: "Install",
                    anyway: "Install anyway",
                }
            }
            Job::Update(us) => {
                let one = us.first().filter(|_| us.len() == 1);
                let list = browse::names(&us.iter().map(|u| u.name.clone()).collect::<Vec<_>>(), 6);
                Confirm {
                    title: match one {
                        Some(u) => format!("Update {}?", u.name),
                        None => format!("Update {} packages?", us.len()),
                    },
                    body: match one {
                        Some(u) if u.aur => format!("The AUR helper builds {} {} and asks before it installs. Nothing else updates.", u.name, u.new),
                        Some(_) => format!("{} shows the change and asks before it starts. Nothing else updates.", pm::title()),
                        None => format!("{list}. Nothing else updates."),
                    },
                    cmd,
                    notes: browse::update_notes(us, pending),
                    attention_head: "Read these first",
                    other_head: "Good to know",
                    link: one.and_then(Update::pkgbuild_log).map(|l| ("PKGBUILD changes".to_string(), l)),
                    action: "Update",
                    anyway: "Update anyway",
                }
            }
            Job::Remove(f) => {
                let d = self.browse.details.get(&f.key()).and_then(Option::as_ref);
                Confirm {
                    title: format!("Remove {}?", f.name),
                    body: format!(
                        "{} also removes the dependencies that no other package needs. It lists them and asks before it starts.",
                        pm::title()
                    ),
                    cmd,
                    notes: browse::remove_notes(f, d),
                    attention_head: "Read these first",
                    other_head: "Good to know",
                    link: None,
                    action: "Remove",
                    anyway: "Remove anyway",
                }
            }
        })
    }

    /// The number of marked packages and what they can do, at the bottom of the window.
    fn marks_bar(&mut self, ctx: &egui::Context, t: &Theme) -> bool {
        let n = match self.page {
            Page::Updates => self.marked.len(),
            Page::Packages => self.browse.marked.len(),
        };
        if n == 0 || self.confirm.is_some() || self.log.as_ref().is_some_and(|l| !l.hidden) {
            return false;
        }
        let (install, update) = match self.page {
            Page::Updates => (0, n),
            Page::Packages => self.marked_counts(),
        };
        enum Act {
            Install,
            Update,
            Clear,
        }
        let mut act = None;
        // Three buttons with their keys need this much room.
        let hint = |key| (ctx.content_rect().width() >= 560.0).then_some(key);
        egui::Area::new(Id::unique("upkeep-marks"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0))
            .show(ctx, |ui| {
                let frame = Frame::NONE.fill(t.overlay).corner_radius(10).shadow(t.shadow());
                frame.inner_margin(Margin { left: 16, right: 10, top: 8, bottom: 8 }).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.label(egui::RichText::new(format!("{n} marked")).font(theme::font(W::SemiBold, 13.0)).color(t.text));
                        ui.add_space(8.0);
                        if install > 0 && parts::button(ui, t, &format!("Install {install}"), Btn::Primary, Some(Icon::Down), hint("Ctrl I")).clicked() {
                            act = Some(Act::Install);
                        }
                        let kind = if install > 0 { Btn::Secondary } else { Btn::Primary };
                        if update > 0 && parts::button(ui, t, &format!("Update {update}"), kind, Some(Icon::Up), hint("Ctrl Shift U")).clicked() {
                            act = Some(Act::Update);
                        }
                        if parts::button(ui, t, "Clear", Btn::Ghost, None, hint("Esc")).clicked() {
                            act = Some(Act::Clear);
                        }
                    });
                });
            });
        match act {
            Some(Act::Install) => self.ask_install_marked(),
            Some(Act::Update) => self.ask_update_marked(),
            Some(Act::Clear) => match self.page {
                Page::Updates => self.marked.clear(),
                Page::Packages => self.browse.marked.clear(),
            },
            None => {}
        }
        true
    }

    fn show_toast(&mut self, ctx: &egui::Context, t: &Theme, above_bar: bool) {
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
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, if above_bar { -84.0 } else { -24.0 } + lift))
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
                        ui.add(egui::Label::new(egui::RichText::new(&toast.detail).font(theme::font(W::Medium, 12.0)).color(t.subtle)).truncate());
                    });
                });
            });
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        let running = match &self.run {
            Run::Background { .. } => self.log.as_ref().is_none_or(|l| l.progress.done() < 5),
            _ => false,
        };
        let ready = !self.checking() && !running && (self.page == Page::Updates || !self.browse.loading()) && self.ask.is_none();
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
        } else if shot.started.elapsed() > Duration::from_secs(300) {
            eprintln!("screenshot timed out");
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        raw_input.events.retain(|e| match e {
            Event::Key { key: Key::Tab, pressed, modifiers, .. } if modifiers.is_none() || modifiers.shift_only() => {
                if *pressed {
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
        crate::theme::window::title_bar(ui, &t, "Upkeep");
        self.poll(&ctx);
        if self.pacdiff.as_ref().is_some_and(|rx| rx.try_recv().is_ok()) {
            self.pacdiff = None;
            self.check(&ctx);
        }
        self.keys(&ctx);

        Frame::NONE.fill(t.base).inner_margin(theme::layout::page_margin(ui)).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            match self.page {
                Page::Updates => views::packages::show(ui, &t, self),
                Page::Packages => views::browse::show(ui, &t, self),
            }
        });
        if self.theme_menu {
            self.theme_popup(&ctx, &t);
        }
        self.bug.show(&ctx, &t);
        self.show_confirm(&ctx, &t);
        views::joblog::show(&ctx, &t, self);
        views::password::show(&ctx, &t, self);
        let bar = self.marks_bar(&ctx, &t);
        self.show_toast(&ctx, &t, bar);
        self.screenshot(&ctx);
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

fn theme_row(ui: &mut Ui, t: &Theme, swatch: &Theme, label: &str, note: &str, on: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(300.0, 40.0), Sense::click());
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

fn hostname() -> String {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("HOSTNAME").ok())
        .unwrap_or_else(|| "localhost".into())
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
