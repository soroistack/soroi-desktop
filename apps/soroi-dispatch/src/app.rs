use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Key as K, Margin, Modifiers, Ui};

use crate::claude::{self, Answer, Run, Spec};
use crate::model::{Column, Kind, Need, Task};
use crate::settings::Settings;
use crate::store::{self, Board};
use crate::theme::{self, Choice, Palette, Theme};
use crate::{demo, format, views};

#[derive(Default)]
pub struct Options {
    pub theme: Option<Choice>,
    pub demo: bool,
    /// Opens this task's view, for screenshots.
    pub open: Option<u64>,
    pub new: bool,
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
                "--demo" => o.demo = true,
                _ => return Err(format!("unknown argument {a}")),
            }
        }
        Ok(o)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Board,
    Task(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Title,
    Folder,
    Prompt,
}

pub struct NewForm {
    pub title: String,
    pub folder: String,
    pub prompt: String,
    pub focus: Option<Field>,
    pub error: Option<String>,
    /// Which recent folder Up and Down picked.
    pick: usize,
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
    /// Unsent replies per task.
    pub drafts: HashMap<u64, String>,
    pub focus_reply: bool,
    /// A permission question came in for the open task: leave the reply box so y, a and d work.
    blur_reply: bool,
    /// Subscription use: 5-hour and 7-day window, 0 to 1.
    pub limit: Option<(f32, f32)>,
    pub demo: bool,
    pub toast: Option<(String, Instant)>,
    pub scroll_to_selected: bool,
    /// Tasks the user stopped. Their next result says "Stopped".
    stopping: HashSet<u64>,
    dirty: bool,
    saved: Instant,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    ctx: egui::Context,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        let mut settings = if opts.demo { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let mut board = if opts.demo { demo::board() } else { store::load() };
        for t in board.tasks.iter_mut().filter(|_| !opts.demo) {
            if t.column == Column::Working {
                t.set(Column::NeedsYou, Need::Question, "Dispatch closed during this turn. Reply to go on.");
            }
        }
        let (tx, rx) = mpsc::channel();
        let mut app = App {
            board,
            runs: HashMap::new(),
            tx,
            rx,
            settings,
            selected: None,
            screen: Screen::Board,
            new: None,
            drafts: HashMap::new(),
            focus_reply: false,
            blur_reply: false,
            limit: opts.demo.then_some((0.42, 0.61)),
            demo: opts.demo,
            toast: None,
            scroll_to_selected: true,
            stopping: HashSet::new(),
            dirty: false,
            saved: Instant::now(),
            system_palette: theme::detect_system(),
            applied: None,
            ctx: cc.egui_ctx.clone(),
        };
        app.selected = app.first_needing_you().or_else(|| app.visible().first().map(|t| t.id));
        if let Some(id) = opts.open.filter(|id| app.task(*id).is_some()) {
            app.selected = Some(id);
            app.screen = Screen::Task(id);
        }
        if opts.new {
            app.open_new();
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

    fn cycle_theme(&mut self) {
        let all: Vec<Choice> = std::iter::once(Choice::System).chain(Palette::ALL.map(Choice::Fixed)).collect();
        let i = all.iter().position(|c| *c == self.settings.theme).unwrap_or(0);
        self.settings.theme = all[(i + 1) % all.len()];
        let name = match self.settings.theme {
            Choice::System => "System".to_string(),
            Choice::Fixed(p) => p.label().to_string(),
        };
        self.say(&format!("Theme: {name}"));
        if !self.demo {
            self.settings.save();
        }
    }

    pub fn say(&mut self, s: &str) {
        self.toast = Some((s.to_string(), Instant::now()));
    }

    pub fn visible(&self) -> Vec<&Task> {
        self.board.tasks.iter().filter(|t| !t.archived).collect()
    }

    pub fn task(&self, id: u64) -> Option<&Task> {
        self.board.tasks.iter().find(|t| t.id == id)
    }

    fn task_mut(&mut self, id: u64) -> Option<&mut Task> {
        self.dirty = true;
        self.board.tasks.iter_mut().find(|t| t.id == id)
    }

    pub fn running(&self, id: u64) -> bool {
        self.runs.contains_key(&id)
    }

    /// The cards of one column, top first. "Needs you" puts the longest wait on top.
    pub fn column(&self, c: Column) -> Vec<&Task> {
        let mut v: Vec<&Task> = self.visible().into_iter().filter(|t| t.column == c).collect();
        match c {
            Column::Todo => v.sort_by_key(|t| (t.created, t.id)),
            Column::NeedsYou => v.sort_by_key(|t| (t.updated, t.id)),
            Column::Working | Column::Done => v.sort_by_key(|t| (std::cmp::Reverse(t.updated), t.id)),
        }
        v
    }

    fn first_needing_you(&self) -> Option<u64> {
        self.column(Column::NeedsYou).first().map(|t| t.id)
    }

    fn place(&self, id: u64) -> Option<(usize, usize)> {
        Column::ALL
            .iter()
            .enumerate()
            .find_map(|(ci, c)| self.column(*c).iter().position(|t| t.id == id).map(|row| (ci, row)))
    }

    fn move_selection(&mut self, dc: isize, dr: isize) {
        let Some((ci, row)) = self.selected.and_then(|id| self.place(id)) else {
            self.selected = self.visible().first().map(|t| t.id);
            return;
        };
        if dr != 0 {
            let col = self.column(Column::ALL[ci]);
            let r = (row as isize + dr).clamp(0, col.len() as isize - 1) as usize;
            self.selected = Some(col[r].id);
        } else {
            let mut c = ci as isize + dc;
            while (0..4).contains(&c) {
                let col = self.column(Column::ALL[c as usize]);
                if !col.is_empty() {
                    self.selected = Some(col[row.min(col.len() - 1)].id);
                    break;
                }
                c += dc;
            }
        }
        self.scroll_to_selected = true;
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
        let folder = self.board.folders.first().cloned().unwrap_or_else(|| {
            if self.settings.folder.is_empty() {
                std::env::current_dir().map(|d| format::tilde(&d)).unwrap_or_else(|_| "~".into())
            } else {
                self.settings.folder.clone()
            }
        });
        self.new = Some(NewForm {
            title: String::new(),
            folder,
            prompt: String::new(),
            focus: Some(Field::Title),
            error: None,
            pick: 0,
        });
    }

    /// Adds the task from the form. `start` sends it to Claude at once.
    pub fn submit_new(&mut self, start: bool) {
        let Some(f) = &mut self.new else { return };
        let dir = format::expand(&f.folder);
        if !dir.is_dir() {
            f.error = Some(format!("{} is not a folder", f.folder.trim()));
            f.focus = Some(Field::Folder);
            return;
        }
        if f.prompt.trim().is_empty() {
            f.error = Some("Write what Claude should do".into());
            f.focus = Some(Field::Prompt);
            return;
        }
        let title = if f.title.trim().is_empty() { format::line(&f.prompt, 60) } else { f.title.clone() };
        let id = self.board.tasks.iter().map(|t| t.id).max().unwrap_or(0) + 1;
        let task = Task::new(id, &title, dir.clone(), &f.prompt);
        let label = format::tilde(&dir);
        self.board.folders.retain(|x| x != &label);
        self.board.folders.insert(0, label);
        self.board.folders.truncate(12);
        self.board.tasks.push(task);
        self.new = None;
        self.selected = Some(id);
        self.scroll_to_selected = true;
        self.dirty = true;
        if start {
            self.start(id);
        }
    }

    pub fn start(&mut self, id: u64) {
        let Some(t) = self.task(id).filter(|t| t.column == Column::Todo) else { return };
        let prompt = t.prompt.clone();
        if let Some(t) = self.task_mut(id) {
            t.push(Kind::You, &prompt);
        }
        self.spawn(id, prompt);
    }

    fn spawn(&mut self, id: u64, message: String) {
        let Some(t) = self.task(id) else { return };
        let spec = Spec {
            program: self.settings.program(),
            cwd: t.cwd.clone(),
            resume: t.session.clone(),
            model: self.settings.model.clone(),
            permission_mode: self.settings.permission_mode.clone(),
            message,
        };
        if self.demo {
            if let Some(t) = self.task_mut(id) {
                t.set(Column::Working, Need::None, "Starting Claude Code");
            }
            return;
        }
        match claude::start(spec, id, self.tx.clone(), self.ctx.clone()) {
            Ok(run) => {
                self.runs.insert(id, run);
                if let Some(t) = self.task_mut(id) {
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
        let text = self.drafts.get(&id).map(|s| s.trim().to_string()).unwrap_or_default();
        if text.is_empty() {
            return;
        }
        self.drafts.remove(&id);
        if self.task(id).is_some_and(|t| t.ask.is_some()) {
            self.answer(id, Answer::Deny(text));
            return;
        }
        if let Some(t) = self.task_mut(id) {
            t.push(Kind::You, &text);
            if t.column == Column::Todo {
                t.prompt = text.clone();
            }
        }
        if let Some(run) = self.runs.get(&id)
            && run.send(&text)
        {
            if let Some(t) = self.task_mut(id) {
                t.set(Column::Working, Need::None, "Reading your reply");
            }
            return;
        }
        self.spawn(id, text);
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

    /// Stops a running turn, or archives a card that does not run.
    pub fn stop_or_archive(&mut self, id: u64) {
        if let Some(run) = self.runs.get(&id) {
            self.stopping.insert(id);
            if !run.interrupt() {
                run.kill();
            }
            self.say("Stopping");
            return;
        }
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

    fn neighbor(&self, id: u64) -> Option<u64> {
        let (ci, row) = self.place(id)?;
        let col = self.column(Column::ALL[ci]);
        col.get(row + 1)
            .or(row.checked_sub(1).and_then(|r| col.get(r)))
            .map(|t| t.id)
            .or_else(|| self.visible().into_iter().find(|t| t.id != id).map(|t| t.id))
    }

    /// Moves a card that does not run by hand. Working is skipped: only Claude puts cards there.
    fn shift(&mut self, id: u64, dir: isize) {
        if self.running(id) {
            self.say("This task runs. Stop it first with x.");
            return;
        }
        let Some(t) = self.task(id) else { return };
        let mut c = t.column.index() as isize + dir;
        if c == Column::Working.index() as isize {
            c += dir;
        }
        if !(0..4).contains(&c) {
            return;
        }
        let to = Column::ALL[c as usize];
        if to == Column::Todo && t.session.is_some() {
            self.say("This task has started. It cannot go back to Todo.");
            return;
        }
        if let Some(t) = self.task_mut(id) {
            let status = if to == Column::Done && t.status.is_empty() { "Marked done" } else { &t.status.clone() };
            let need = if to == Column::NeedsYou { Need::Question } else { Need::None };
            t.set(to, need, status);
        }
        self.scroll_to_selected = true;
    }

    fn take_events(&mut self, focused: bool) {
        while let Ok((id, e)) = self.rx.try_recv() {
            let before = self.task(id).map(|t| t.column);
            self.apply(id, e);
            let Some(t) = self.task(id) else { continue };
            let entered = before != Some(t.column) && matches!(t.column, Column::NeedsYou | Column::Done);
            if entered && !focused && !self.demo {
                notify(&t.title, &t.status);
            }
        }
    }

    fn apply(&mut self, id: u64, e: claude::Event) {
        use claude::Event as E;
        let stopping = self.stopping.contains(&id);
        let Some(t) = self.task_mut(id) else { return };
        match e {
            E::Session(s) => t.session = Some(s),
            E::Text(s) => {
                if let Some(last) = s.lines().map(str::trim).rfind(|l| !l.is_empty()) {
                    t.status = format::line(last, 300);
                }
                t.push(Kind::Claude, &s);
            }
            E::Tool { name, summary } => {
                t.push(Kind::Tool, &format!("{name}  {summary}"));
                t.status = format::line(&format!("{name} {summary}"), 300);
                t.updated = format::now();
            }
            E::ToolError(s) => t.push(Kind::Error, &s),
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
                if stopping {
                    t.push(Kind::Note, "Stopped by you");
                    t.set(Column::NeedsYou, Need::Question, "Stopped. Reply to go on.");
                } else if error && text.trim().is_empty() {
                    t.set(Column::NeedsYou, Need::Failed, "Claude Code reported an error. Reply to try again.");
                } else {
                    t.finish_turn(&text);
                }
                self.stopping.remove(&id);
            }
            E::Limit { five_hour, seven_day } => self.limit = Some((five_hour, seven_day)),
            E::Exit { ok, detail } => {
                t.ask = None;
                if t.column == Column::Working {
                    if stopping {
                        t.set(Column::NeedsYou, Need::Question, "Stopped. Reply to go on.");
                    } else {
                        let why =
                            if detail.is_empty() { "Claude Code stopped without a result".into() } else { detail };
                        t.push(Kind::Error, &why);
                        t.set(Column::NeedsYou, Need::Failed, &why);
                    }
                } else if !ok && !detail.is_empty() {
                    t.push(Kind::Error, &detail);
                }
                self.runs.remove(&id);
                self.stopping.remove(&id);
            }
        }
    }

    fn save_now(&mut self) {
        if self.demo || !self.dirty {
            return;
        }
        if let Err(e) = store::save(&self.board) {
            eprintln!("soroi-dispatch: cannot save tasks: {e}");
        }
        self.dirty = false;
        self.saved = Instant::now();
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.new.is_some() {
            self.form_keys(ctx);
            return;
        }
        let typing = ctx.memory(|m| m.focused().is_some());
        if let Screen::Task(id) = self.screen {
            if take(ctx, K::Escape, Modifiers::NONE) {
                ctx.memory_mut(|m| m.stop_text_input());
                self.screen = Screen::Board;
                self.scroll_to_selected = true;
                return;
            }
            if take(ctx, K::Tab, Modifiers::NONE) {
                if let Some(next) = self.next_needing_you().filter(|n| *n != id) {
                    self.open(next);
                } else {
                    self.say("Nothing else needs you");
                }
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
            if take(ctx, K::X, Modifiers::NONE) {
                self.stop_or_archive(id);
            }
            if take(ctx, K::S, Modifiers::NONE) {
                self.start(id);
            }
            for k in [K::R, K::I, K::Enter] {
                if take(ctx, k, Modifiers::NONE) {
                    self.focus_reply = true;
                }
            }
            drop_text(ctx);
            return;
        }
        if typing {
            return;
        }
        if take(ctx, K::N, Modifiers::NONE) {
            self.open_new();
        }
        if take(ctx, K::T, Modifiers::NONE) {
            self.cycle_theme();
        }
        if take(ctx, K::Tab, Modifiers::NONE) {
            match self.next_needing_you() {
                Some(n) => {
                    self.selected = Some(n);
                    self.scroll_to_selected = true;
                }
                None => self.say("Nothing needs you"),
            }
        }
        if let Some(id) = self.selected {
            for (k, d) in [(K::ArrowLeft, -1), (K::H, -1), (K::ArrowRight, 1), (K::L, 1)] {
                if take(ctx, k, Modifiers::SHIFT) {
                    self.shift(id, d);
                }
            }
            if take(ctx, K::Enter, Modifiers::NONE) || take(ctx, K::O, Modifiers::NONE) {
                self.open(id);
            }
            if take(ctx, K::R, Modifiers::NONE) {
                self.open(id);
            }
            if take(ctx, K::S, Modifiers::NONE) {
                self.start(id);
            }
            if take(ctx, K::X, Modifiers::NONE) {
                self.stop_or_archive(id);
            }
            if self.task(id).is_some_and(|t| t.ask.is_some()) {
                self.answer_keys(ctx, id);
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

    pub fn open(&mut self, id: u64) {
        self.selected = Some(id);
        self.screen = Screen::Task(id);
        self.focus_reply = self.task(id).is_some_and(|t| t.ask.is_none() && t.column != Column::Todo);
    }

    fn form_keys(&mut self, ctx: &egui::Context) {
        let Some(f) = &mut self.new else { return };
        if take(ctx, K::Escape, Modifiers::NONE) {
            self.new = None;
            return;
        }
        if take(ctx, K::S, Modifiers::COMMAND) {
            self.submit_new(false);
            return;
        }
        let order = [Field::Title, Field::Folder, Field::Prompt];
        let at = |_: &NewForm| {
            let id = ctx.memory(|m| m.focused());
            order.iter().position(|x| Some(views::new::field_id(*x)) == id).unwrap_or(0)
        };
        if take(ctx, K::Tab, Modifiers::SHIFT) {
            f.focus = Some(order[(at(f) + 2) % 3]);
        } else if take(ctx, K::Tab, Modifiers::NONE) {
            f.focus = Some(order[(at(f) + 1) % 3]);
        }
        let current = order[at(f)];
        if current == Field::Folder && !self.board.folders.is_empty() {
            let n = self.board.folders.len();
            let step = if take(ctx, K::ArrowDown, Modifiers::NONE) {
                Some(1)
            } else if take(ctx, K::ArrowUp, Modifiers::NONE) {
                Some(n - 1)
            } else {
                None
            };
            if let Some(s) = step {
                f.pick = (f.pick + s) % n;
                f.folder = self.board.folders[f.pick].clone();
            }
        }
        if take(ctx, K::Enter, Modifiers::NONE) {
            if current == Field::Prompt {
                self.submit_new(true);
            } else {
                f.focus = Some(order[at(f) + 1]);
            }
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
                    ui.label(egui::RichText::new(msg).font(theme::font(theme::W::Medium, 13.0)).color(t.text));
                });
            });
    }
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

/// Drops typed letters when no field has focus, so a key like `r` does not land in the reply box it opens.
fn drop_text(ctx: &egui::Context) {
    ctx.input_mut(|i| i.events.retain(|e| !matches!(e, Event::Text(_))));
}

fn notify(title: &str, body: &str) {
    if cfg!(target_os = "macos") {
        return;
    }
    let _ = std::process::Command::new("notify-send")
        .args(["-a", "Dispatch", "-i", "soroi-dispatch", title, body])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}

impl Drop for App {
    fn drop(&mut self) {
        for run in self.runs.values() {
            run.kill();
        }
        self.save_now();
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
        let focused = ctx.input(|i| i.focused);
        self.take_events(focused);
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
        self.keys(&ctx);
        if self.dirty && self.saved.elapsed() > Duration::from_millis(800) {
            self.save_now();
        }
        if !self.runs.is_empty() || self.demo {
            ctx.request_repaint_after(Duration::from_millis(60));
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
        self.show_toast(&ctx, &t);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
}
