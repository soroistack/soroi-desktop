use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Id, Key as K, Margin, Modifiers, Order, Sense, Ui, ViewportCommand, vec2};
use tokio::sync::mpsc::UnboundedSender;

use crate::engine::{self, Cmd, Event};
use crate::model::{Snapshot, State, Torrent};
use crate::open::VideoApp;
use crate::search::{self, Hit, Reply};
use crate::settings::{Player, Settings};
use crate::theme::parts::{self, Icon};
use crate::theme::{self, Choice, Palette, Theme, W};
use crate::{demo, fmt, ipc, open, views};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Downloads,
    Search,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    All,
    Active,
    Done,
}

impl Filter {
    pub const ALL: [Filter; 3] = [Filter::All, Filter::Active, Filter::Done];

    pub fn label(self) -> &'static str {
        match self {
            Filter::All => "All",
            Filter::Active => "Downloading",
            Filter::Done => "Done",
        }
    }

    fn keeps(self, t: &Torrent) -> bool {
        match self {
            Filter::All => true,
            Filter::Active => !t.finished() && t.state != State::Missing,
            Filter::Done => t.finished(),
        }
    }
}

#[derive(Default)]
pub struct Options {
    pub links: Vec<String>,
    pub theme: Option<Choice>,
    pub demo: bool,
    pub page: Option<Page>,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Options, String> {
        let mut o = Options::default();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            let mut value = || it.next().cloned().ok_or(format!("{a} needs a value"));
            match a.as_str() {
                "--theme" => o.theme = Some(Choice::from_key(&value()?).ok_or("unknown theme")?),
                "--demo" => o.demo = true,
                "--page" => {
                    o.page = Some(match value()?.as_str() {
                        "downloads" => Page::Downloads,
                        "search" => Page::Search,
                        "settings" => Page::Settings,
                        _ => return Err("--page is downloads, search or settings".into()),
                    })
                }
                s if s.starts_with("--") => return Err(format!("unknown argument {a}")),
                s => o.links.push(s.to_string()),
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

/// Text fields of the Settings page. They apply on Enter or when they lose focus.
#[derive(Default)]
pub struct Drafts {
    pub folder: String,
    pub down: String,
    pub up: String,
    pub port: String,
    pub ratio: String,
    pub source_name: String,
    pub source_url: String,
    pub source_key: String,
    /// The player command, when Play runs a command.
    pub command: String,
}

impl Drafts {
    fn from(s: &Settings) -> Drafts {
        let n = |v: u32| if v == 0 { String::new() } else { v.to_string() };
        Drafts {
            folder: s.folder.display().to_string(),
            down: n(s.down_limit),
            up: n(s.up_limit),
            port: s.port.to_string(),
            ratio: if s.seed_ratio > 0.0 { s.seed_ratio.to_string() } else { String::new() },
            command: match &s.player {
                Player::Command(c) => c.clone(),
                _ => String::new(),
            },
            ..Default::default()
        }
    }
}

pub struct Search {
    pub query: String,
    /// The query the hits belong to.
    pub ran: String,
    pub hits: Vec<Hit>,
    /// Sources that have not answered yet.
    pub waiting: BTreeSet<String>,
    pub errors: Vec<(String, String)>,
    /// When the typed query runs. Each key press moves it.
    due: Option<Instant>,
    /// The picked result, by `Hit::key`. A key stays right when new hits sort in.
    pub pick: Option<String>,
    id: u64,
    tx: Sender<Reply>,
    rx: Receiver<Reply>,
}

pub struct App {
    pub demo: bool,
    pub settings: Settings,
    pub drafts: Drafts,
    pub page: Page,
    events: Option<Receiver<Event>>,
    cmd: Option<UnboundedSender<Cmd>>,
    restart: bool,
    pub snap: Snapshot,
    pub selected: Option<usize>,
    pub filter: Filter,
    pub link: String,
    pub focus_link: bool,
    /// The torrent that waits for "Keep files" or "Delete files".
    pub confirm_remove: Option<usize>,
    pub search: Search,
    pub focus_query: bool,
    ipc: Receiver<Vec<String>>,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub bug: soroi_desktop_report::BugDialog,
    toast: Option<Toast>,
    /// Installed video apps for the player choice. Read when Settings first opens.
    pub players: Option<Vec<VideoApp>>,
    pub show_keys: bool,
    /// Scrolls the picked torrent or result into view once, after a key moved it.
    pub reveal: bool,
}

pub const LINK_ID: &str = "swarm-link";
pub const QUERY_ID: &str = "swarm-query";
const SEARCH_DELAY: Duration = Duration::from_millis(400);

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        let mut settings = if opts.demo { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let (ipc_tx, ipc) = mpsc::channel();
        let (search_tx, search_rx) = mpsc::channel();
        let mut app = App {
            demo: opts.demo,
            drafts: Drafts::from(&settings),
            settings,
            page: opts.page.unwrap_or(Page::Downloads),
            events: None,
            cmd: None,
            restart: false,
            snap: Snapshot::default(),
            selected: None,
            filter: Filter::All,
            link: String::new(),
            focus_link: false,
            confirm_remove: None,
            search: Search {
                query: String::new(),
                ran: String::new(),
                hits: Vec::new(),
                waiting: BTreeSet::new(),
                errors: Vec::new(),
                due: None,
                pick: None,
                id: 0,
                tx: search_tx,
                rx: search_rx,
            },
            focus_query: false,
            ipc,
            system_palette: theme::detect_system(),
            applied: None,
            bug: Default::default(),
            toast: None,
            players: None,
            show_keys: false,
            reveal: false,
        };
        if opts.demo {
            app.snap = demo::snapshot();
            app.selected = Some(5);
            app.search.query = "night of the living dead".into();
            app.search.ran = app.search.query.clone();
            app.search.hits = demo::hits();
            app.settings.folder = PathBuf::from("/home/you/Downloads");
            app.settings.sources.push(crate::settings::Source {
                name: "Jackett".into(),
                url: "http://localhost:9117/api/v2.0/indexers/all/results/torznab".into(),
                key: "demo".into(),
            });
            app.drafts = Drafts::from(&app.settings);
        } else {
            ipc::listen(cc.egui_ctx.clone(), ipc_tx);
            app.start_engine(&cc.egui_ctx);
            for l in opts.links {
                app.add(&l, false);
            }
        }
        app
    }

    fn start_engine(&mut self, ctx: &egui::Context) {
        let s = &self.settings;
        let cfg = engine::Config {
            folder: s.folder.clone(),
            port: s.port,
            down: s.down_limit,
            up: s.up_limit,
            seed_ratio: s.seed_ratio,
        };
        let (rx, tx) = engine::spawn(ctx.clone(), cfg);
        self.events = Some(rx);
        self.cmd = Some(tx);
    }

    pub fn send(&mut self, c: Cmd) {
        if self.demo {
            return self.toast(true, "Demo", "nothing changes in the demo");
        }
        if let Some(tx) = &self.cmd {
            let _ = tx.send(c);
        }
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

    pub fn set_theme(&mut self, c: Choice) {
        self.settings.theme = c;
        self.save();
    }

    pub fn save(&self) {
        if !self.demo {
            self.settings.save();
        }
    }

    // Torrents

    pub fn visible(&self) -> Vec<&Torrent> {
        self.snap.torrents.iter().filter(|t| self.filter.keeps(t)).collect()
    }

    pub fn selected_torrent(&self) -> Option<&Torrent> {
        let id = self.selected?;
        self.snap.torrents.iter().find(|t| t.id == id)
    }

    /// Adds a magnet link, info hash, torrent URL or .torrent file.
    pub fn add(&mut self, link: &str, play: bool) {
        let link = link.trim();
        if link.ends_with(".torrent") && std::path::Path::new(link).is_file() {
            self.send(Cmd::AddFile(PathBuf::from(link)));
        } else if let Some(path) = link.strip_prefix("file://") {
            self.send(Cmd::AddFile(PathBuf::from(fmt::decode(path))));
        } else if fmt::is_addable(link) {
            self.send(Cmd::Add { link: link.to_string(), play });
        } else {
            return self.toast(false, "Not a torrent", "paste a magnet link or a .torrent URL");
        }
        self.page = Page::Downloads;
    }

    pub fn toggle_pause(&mut self, id: usize) {
        let Some(t) = self.snap.torrents.iter().find(|t| t.id == id) else { return };
        let cmd = if t.state.running() { Cmd::Pause(id) } else { Cmd::Resume(id) };
        self.send(cmd);
    }

    pub fn remove(&mut self, id: usize, files: bool) {
        self.confirm_remove = None;
        self.send(Cmd::Remove { id, files });
    }

    pub fn toggle_file(&mut self, id: usize, idx: usize) {
        let Some(t) = self.snap.torrents.iter().find(|t| t.id == id) else { return };
        let mut on: Vec<usize> = t.files.iter().filter(|f| f.selected).map(|f| f.idx).collect();
        if let Some(i) = on.iter().position(|&x| x == idx) {
            if on.len() == 1 {
                return self.toast(false, "Keep one file", "pause the torrent to stop it all");
            }
            on.remove(i);
        } else {
            on.push(idx);
        }
        self.send(Cmd::Files { id, selected: on });
    }

    pub fn play(&mut self, id: usize, file: Option<usize>) {
        let t = self.snap.torrents.iter().find(|t| t.id == id);
        if t.is_some_and(|t| t.state == State::Missing) {
            return self.toast(false, "Files were deleted", "download the torrent again to play it");
        }
        let file = file.or_else(|| t.and_then(|t| t.main_media()).map(|f| f.idx));
        match file {
            Some(file) => self.send(Cmd::Stream { id, file }),
            None => self.toast(false, "Nothing to play", "this torrent has no video or audio file"),
        }
    }

    pub fn open_folder(&mut self, id: usize) {
        let Some(t) = self.snap.torrents.iter().find(|t| t.id == id) else { return };
        let path = t.content_path();
        let path = path.ancestors().find(|p| p.exists()).unwrap_or(&t.folder);
        if let Err(e) = open::folder(path) {
            self.toast(false, "Cannot open the folder", &e);
        }
    }

    // Search

    /// Runs the query a moment after the last key press.
    pub fn query_changed(&mut self) {
        self.search.due = Some(Instant::now() + SEARCH_DELAY);
    }

    fn run_due_search(&mut self, ctx: &egui::Context) {
        let Some(due) = self.search.due else { return };
        let left = due.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.search.due = None;
            if self.search.query.trim() != self.search.ran {
                self.run_search(ctx);
            }
        } else {
            ctx.request_repaint_after(left);
        }
    }

    pub fn run_search(&mut self, ctx: &egui::Context) {
        self.search.due = None;
        let q = self.search.query.trim().to_string();
        if q.is_empty() {
            let s = &mut self.search;
            s.id += 1;
            s.ran.clear();
            s.pick = None;
            s.hits.clear();
            s.errors.clear();
            s.waiting.clear();
            return;
        }
        if self.demo {
            self.search.ran = q;
            return;
        }
        if fmt::is_addable(&q) && !q.contains(' ') {
            self.search.query.clear();
            return self.add(&q, false);
        }
        let engines = self.settings.engines();
        let s = &mut self.search;
        s.id += 1;
        s.ran = q.clone();
        s.pick = None;
        s.hits.clear();
        s.errors.clear();
        s.waiting = engines.iter().map(|e| e.label().to_string()).collect();
        s.waiting.extend(self.settings.sources.iter().map(|x| x.name.clone()));
        if s.waiting.is_empty() {
            return self.toast(false, "No search sources", "turn on a source in Settings");
        }
        search::spawn(ctx, &s.tx, s.id, &q, &engines, &self.settings.sources);
    }

    fn take_replies(&mut self) {
        while let Ok(r) = self.search.rx.try_recv() {
            match r {
                Reply::Hits { search, source, hits } if search == self.search.id => {
                    self.search.waiting.remove(&source);
                    self.search.hits.extend(hits);
                    search::sort(&mut self.search.hits);
                }
                Reply::Failed { search, source, error } if search == self.search.id => {
                    self.search.waiting.remove(&source);
                    self.search.errors.push((source, error));
                }
                _ => {}
            }
        }
    }

    // Settings

    /// Applies the Settings drafts. A new folder or port restarts the engine.
    pub fn set_player(&mut self, player: Player) {
        if let Player::Command(c) = &player {
            self.drafts.command = c.clone();
        }
        self.settings.player = player;
        self.save();
    }

    /// Applies the command field: a command replaces the player, an empty field goes back to the system default.
    pub fn apply_command(&mut self) {
        let c = self.drafts.command.trim().to_string();
        match (&self.settings.player, c.is_empty()) {
            (_, false) => self.set_player(Player::Command(c)),
            (Player::Command(_), true) => self.set_player(Player::System),
            _ => {}
        }
    }

    pub fn apply_drafts(&mut self) {
        let d = &self.drafts;
        let num = |s: &str| s.trim().parse::<u32>().unwrap_or(0);
        let folder = PathBuf::from(d.folder.trim());
        let port = d.port.trim().parse::<u16>().unwrap_or(self.settings.port);
        let ratio = d.ratio.trim().replace(',', ".").parse::<f32>().unwrap_or(0.0).max(0.0);
        let (down, up) = (num(&d.down), num(&d.up));
        let s = &self.settings;
        let restart = (!d.folder.trim().is_empty() && folder != s.folder) || port != s.port;
        let limits = down != s.down_limit || up != s.up_limit;
        let ratio_changed = ratio != s.seed_ratio;
        if !restart && !limits && !ratio_changed {
            return;
        }
        if !d.folder.trim().is_empty() {
            self.settings.folder = folder;
        }
        self.settings.port = port;
        self.settings.down_limit = down;
        self.settings.up_limit = up;
        self.settings.seed_ratio = ratio;
        self.save();
        self.drafts = Drafts {
            source_name: d.source_name.clone(),
            source_url: d.source_url.clone(),
            source_key: d.source_key.clone(),
            command: d.command.clone(),
            ..Drafts::from(&self.settings)
        };
        if limits {
            self.send(Cmd::Limits { down, up });
        }
        if ratio_changed {
            self.send(Cmd::SeedRatio(ratio));
        }
        if restart && !self.demo {
            self.restart = true;
            self.send(Cmd::Shutdown);
            self.toast(true, "Saved", "Swarm restarts the torrents with the new setting");
        }
    }

    pub fn add_source(&mut self) {
        let d = &mut self.drafts;
        let (name, url) = (d.source_name.trim().to_string(), d.source_url.trim().to_string());
        if url.is_empty() {
            return self.toast(false, "Add the Torznab URL", "Jackett and Prowlarr show it for each indexer");
        }
        let name = if name.is_empty() { fmt::link_name(&url) } else { name };
        let key = d.source_key.trim().to_string();
        (d.source_name, d.source_url, d.source_key) = Default::default();
        self.settings.sources.retain(|s| s.name != name);
        self.settings.sources.push(crate::settings::Source { name, url, key });
        self.save();
    }

    pub fn remove_source(&mut self, i: usize) {
        if i < self.settings.sources.len() {
            self.settings.sources.remove(i);
            self.save();
        }
    }

    // Events

    fn take_events(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.events else { return };
        let events: Vec<Event> = rx.try_iter().collect();
        for e in events {
            match e {
                Event::Snapshot(s) => {
                    self.snap = s;
                    if self.selected.is_none_or(|id| !self.snap.torrents.iter().any(|t| t.id == id)) {
                        self.selected = self.visible().first().map(|t| t.id);
                    }
                }
                Event::Added(name) => self.toast(true, "Added", &name),
                Event::Failed { title, detail } => self.toast(false, &title, &detail),
                Event::Play { url, title } => match open::play(&url, &self.settings.player) {
                    Ok(player) => self.toast(true, &format!("Playing {title}"), &format!("in {player}")),
                    Err(e) => self.toast(false, "Cannot start the player", &e),
                },
                Event::Stopped => {
                    if std::mem::take(&mut self.restart) {
                        self.start_engine(ctx);
                    } else {
                        self.cmd = None;
                    }
                }
            }
        }
    }

    fn take_ipc(&mut self, ctx: &egui::Context) {
        let batches: Vec<Vec<String>> = self.ipc.try_iter().collect();
        for links in batches {
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            for l in links {
                self.add(&l, false);
            }
        }
    }

    fn take_drops(&mut self, ctx: &egui::Context) {
        let paths: Vec<PathBuf> = ctx.input(|i| {
            i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect()
        });
        for p in paths {
            self.add(&p.to_string_lossy(), false);
        }
    }

    pub fn toast(&mut self, ok: bool, title: &str, detail: &str) {
        self.toast = Some(Toast { ok, title: title.into(), detail: detail.into(), at: Instant::now() });
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.bug.is_open() {
            return;
        }
        let press = |k: K, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        if self.show_keys {
            if press(K::Escape, Modifiers::NONE)
                || press(K::F1, Modifiers::NONE)
                || press(K::Questionmark, Modifiers::NONE)
            {
                self.show_keys = false;
            }
            return;
        }
        if press(K::F1, Modifiers::NONE) {
            self.show_keys = true;
        }
        for (k, page) in [(K::Num1, Page::Downloads), (K::Num2, Page::Search), (K::Num3, Page::Settings)] {
            if press(k, Modifiers::COMMAND) {
                self.page = page;
            }
        }
        let pages = [Page::Downloads, Page::Search, Page::Settings];
        let at = pages.iter().position(|p| *p == self.page).unwrap_or(0);
        if press(K::Tab, Modifiers::COMMAND | Modifiers::SHIFT) {
            self.page = pages[(at + pages.len() - 1) % pages.len()];
        } else if press(K::Tab, Modifiers::COMMAND) {
            self.page = pages[(at + 1) % pages.len()];
        }
        if press(K::F, Modifiers::COMMAND) {
            self.page = Page::Search;
            self.focus_query = true;
        }
        if press(K::L, Modifiers::COMMAND) {
            self.page = Page::Downloads;
            self.focus_link = true;
        }
        let focused = ctx.memory(|m| m.focused());
        if focused == Some(Id::unique(QUERY_ID)) && self.page == Page::Search && !self.search.hits.is_empty() {
            if press(K::ArrowDown, Modifiers::NONE) {
                self.search.pick = self.search.hits.first().map(|h| h.key());
                self.reveal = true;
                ctx.memory_mut(|m| m.surrender_focus(Id::unique(QUERY_ID)));
            }
            return;
        }
        if focused.is_some() {
            return;
        }
        let pasted = ctx.input(|i| {
            i.events.iter().find_map(|e| match e {
                egui::Event::Paste(s) => Some(s.clone()),
                _ => None,
            })
        });
        if let Some(text) = pasted.filter(|t| fmt::is_addable(t)) {
            self.add(&text, false);
        }
        if let Some(id) = self.confirm_remove {
            if press(K::Escape, Modifiers::NONE) {
                self.confirm_remove = None;
            }
            if press(K::Enter, Modifiers::NONE) || press(K::K, Modifiers::NONE) {
                self.remove(id, false);
            }
            if press(K::D, Modifiers::NONE) {
                self.remove(id, true);
            }
            return;
        }
        if press(K::Questionmark, Modifiers::SHIFT) || press(K::Questionmark, Modifiers::NONE) {
            self.show_keys = true;
            return;
        }
        if press(K::Slash, Modifiers::NONE) {
            self.page = Page::Search;
            self.focus_query = true;
            return;
        }
        match self.page {
            Page::Downloads => self.download_keys(ctx),
            Page::Search => self.search_keys(ctx),
            Page::Settings => {}
        }
    }

    fn download_keys(&mut self, ctx: &egui::Context) {
        let press = |k: K, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        if press(K::N, Modifiers::NONE) {
            self.focus_link = true;
        }
        if press(K::F, Modifiers::NONE) {
            let at = Filter::ALL.iter().position(|f| *f == self.filter).unwrap_or(0);
            self.filter = Filter::ALL[(at + 1) % Filter::ALL.len()];
        }
        if press(K::Space, Modifiers::SHIFT) {
            self.toggle_all();
        }
        for (k, step) in [
            (K::ArrowDown, 1),
            (K::J, 1),
            (K::ArrowUp, -1),
            (K::K, -1),
            (K::Home, -10_000),
            (K::End, 10_000),
            (K::PageDown, 8),
            (K::PageUp, -8),
        ] {
            if press(k, Modifiers::NONE) {
                self.move_selection(step);
                self.reveal = true;
            }
        }
        let Some(id) = self.selected else { return };
        if press(K::Escape, Modifiers::NONE) {
            self.selected = None;
            return;
        }
        if press(K::Space, Modifiers::NONE) {
            self.toggle_pause(id);
        }
        if press(K::Enter, Modifiers::NONE) || press(K::P, Modifiers::NONE) {
            self.play(id, None);
        }
        if press(K::Delete, Modifiers::NONE) || press(K::Backspace, Modifiers::NONE) {
            self.confirm_remove = Some(id);
        }
        if press(K::O, Modifiers::NONE) {
            self.open_folder(id);
        }
        let copy =
            press(K::C, Modifiers::NONE) || ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
        if copy && let Some(x) = self.selected_torrent() {
            ctx.copy_text(format!("magnet:?xt=urn:btih:{}&dn={}", x.hash, fmt::encode(&x.name)));
            self.toast(true, "Copied the magnet link", "");
        }
    }

    fn search_keys(&mut self, ctx: &egui::Context) {
        let press = |k: K, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        let s = &self.search;
        if s.hits.is_empty() {
            if press(K::Escape, Modifiers::NONE) {
                self.focus_query = true;
            }
            return;
        }
        let cur = s.pick.as_ref().and_then(|k| s.hits.iter().position(|h| &h.key() == k));
        for (k, step) in [
            (K::ArrowDown, 1),
            (K::J, 1),
            (K::ArrowUp, -1),
            (K::K, -1),
            (K::Home, -10_000),
            (K::End, 10_000),
            (K::PageDown, 8),
            (K::PageUp, -8),
        ] {
            if !press(k, Modifiers::NONE) {
                continue;
            }
            let last = self.search.hits.len() as isize - 1;
            let next = match cur {
                None => 0,
                // Up from the first result goes back to typing.
                Some(0) if step < 0 && k != K::Home => {
                    self.search.pick = None;
                    self.focus_query = true;
                    return;
                }
                Some(i) => (i as isize + step).clamp(0, last),
            };
            self.search.pick = Some(self.search.hits[next as usize].key());
            self.reveal = true;
            return;
        }
        if press(K::Escape, Modifiers::NONE) {
            self.search.pick = None;
            self.focus_query = true;
            return;
        }
        let Some(link) = cur.map(|i| self.search.hits[i].link.clone()) else { return };
        if press(K::Enter, Modifiers::SHIFT) || press(K::P, Modifiers::NONE) {
            self.add(&link, true);
        } else if press(K::Enter, Modifiers::NONE) || press(K::D, Modifiers::NONE) {
            self.add(&link, false);
        }
    }

    /// Pauses every running torrent, or resumes all when none runs. Deleted files stay deleted.
    fn toggle_all(&mut self) {
        let running: Vec<usize> = self.snap.torrents.iter().filter(|t| t.state.running()).map(|t| t.id).collect();
        if running.is_empty() {
            let stopped = self.snap.torrents.iter().filter(|t| t.state != State::Missing);
            let ids: Vec<usize> = stopped.map(|t| t.id).collect();
            for id in ids {
                self.send(Cmd::Resume(id));
            }
            self.toast(true, "Resumed all torrents", "");
        } else {
            for id in running {
                self.send(Cmd::Pause(id));
            }
            self.toast(true, "Paused all torrents", "");
        }
    }

    fn move_selection(&mut self, step: isize) {
        let rows: Vec<usize> = self.visible().iter().map(|t| t.id).collect();
        if rows.is_empty() {
            return;
        }
        let cur = self.selected.and_then(|id| rows.iter().position(|&x| x == id));
        let next = match cur {
            None => 0,
            Some(i) => (i as isize + step).clamp(0, rows.len() as isize - 1) as usize,
        };
        self.selected = Some(rows[next]);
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
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -28.0 + 8.0 * (1.0 - enter)))
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_opacity(alpha);
                ui.set_max_width(ctx.content_rect().width() - 24.0);
                parts::float_frame(t).inner_margin(Margin { left: 14, right: 16, top: 10, bottom: 10 }).show(
                    ui,
                    |ui| {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                            let (ic, c) = if toast.ok { (Icon::Check, t.foam) } else { (Icon::X, t.love) };
                            parts::icon(ui.painter(), r.center(), ic, 15.0, c);
                            ui.label(
                                egui::RichText::new(&toast.title).font(theme::font(W::SemiBold, 13.0)).color(t.text),
                            );
                            if !toast.detail.is_empty() {
                                let d = egui::RichText::new(&toast.detail)
                                    .font(theme::font(W::Medium, 12.0))
                                    .color(t.subtle);
                                ui.add(egui::Label::new(d).truncate());
                            }
                        });
                    },
                );
            });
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
        crate::theme::window::title_bar(ui, &t, "Swarm");
        self.take_events(&ctx);
        self.take_replies();
        self.run_due_search(&ctx);
        self.take_ipc(&ctx);
        self.take_drops(&ctx);
        self.keys(&ctx);
        egui::Frame::NONE.fill(t.base).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            views::show(ui, &t, self);
        });
        self.bug.show(&ctx, &t);
        self.show_toast(&ctx, &t);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        ipc::cleanup();
        let (Some(tx), Some(rx)) = (self.cmd.take(), self.events.take()) else { return };
        if tx.send(Cmd::Shutdown).is_err() {
            return;
        }
        // Waits a moment, so the session file has the last state.
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until {
            if let Ok(Event::Stopped) = rx.recv_timeout(Duration::from_millis(100)) {
                break;
            }
        }
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
}
