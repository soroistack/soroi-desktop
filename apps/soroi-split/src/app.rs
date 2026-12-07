use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage, Ui, ViewportCommand};

use crate::account::Account;
use crate::api::{Api, ApiError, Member};
use crate::files::{self, Picked};
use serde_json::json;

use crate::model::{self, Entry, EntryInput, Group, Mutation, Part, Payer, SplitInput};
use crate::money::{self, Mode};
use crate::settings::Settings;
use crate::signin;
use crate::store::{State, Store};
use crate::sync::{self, Ask, Outcome};
use crate::theme::{self, Choice, Palette, Theme};
use crate::views;

#[derive(Default)]
pub struct Options {
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    pub demo: bool,
    pub group: Option<String>,
    pub settings: bool,
    /// For screenshots: opens a dialog. "expense", "payment", "new-group" or "group".
    pub dialog: Option<String>,
    pub activity: bool,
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
                "--group" => o.group = Some(value()?),
                "--dialog" => o.dialog = Some(value()?),
                "--demo" => o.demo = true,
                "--settings" => o.settings = true,
                "--activity" => o.activity = true,
                _ => return Err(format!("unknown argument {a}")),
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
    /// No connection. The edits wait in the queue.
    Offline(String),
    Failed(String),
}

pub struct Connect {
    pub server: String,
    pub pending: Option<signin::Pending>,
    tx: Sender<signin::Event>,
    rx: Receiver<signin::Event>,
    pub error: Option<String>,
}

struct Link {
    tx: Sender<Ask>,
    rx: Receiver<Outcome>,
    busy: bool,
    last: Option<Instant>,
}

pub struct Toast {
    pub ok: bool,
    pub text: String,
    at: Instant,
    /// An entry deleted here, for the Undo button.
    pub undo: Option<(String, String)>,
}

struct Shot {
    path: PathBuf,
    frames: usize,
    requested: bool,
    image: Arc<Mutex<Option<Arc<ColorImage>>>>,
    started: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Expenses,
    Activity,
}

/// The quick-add row above the list: what, amount, who paid, who shares. Enter adds.
#[derive(Clone, Debug, Default)]
pub struct Quick {
    pub title: String,
    pub amount: String,
    pub payer: Option<String>,
    /// None splits equally between everyone; Some(id) puts the whole amount on that person.
    pub only: Option<String>,
    pub error: Option<String>,
    pub focus: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PayerChoice {
    One(String),
    Several,
}

/// The expense or payment form.
#[derive(Clone, Debug)]
pub struct Editor {
    pub group_id: String,
    /// The entry's id; a new entry gets one when the form opens.
    pub id: String,
    pub existing: bool,
    pub base_revision: Option<i64>,
    pub payment: bool,
    pub title: String,
    pub amount: String,
    pub day: String,
    pub note: String,
    pub payer: PayerChoice,
    /// Per person in group order, for several payers.
    pub paid: Vec<String>,
    pub mode: Mode,
    pub include: Vec<bool>,
    pub values: Vec<String>,
    /// The person a payment goes to.
    pub to: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct NewGroup {
    pub name: String,
    pub currency: String,
    /// Other people, one name per line or comma separated.
    pub people: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct GroupSettings {
    pub group_id: String,
    pub name: String,
    pub new_person: String,
    pub confirm_delete: bool,
    pub error: Option<String>,
}

pub struct App {
    pub demo: bool,
    pub settings: Settings,
    pub settings_open: bool,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub account: Option<Account>,
    store: Store,
    pub state: State,
    trash: Vec<Entry>,
    /// The groups as shown: the server copy with the waiting edits on top.
    pub groups: Vec<Group>,
    pub selected: Option<String>,
    pub tab: Tab,
    pub quick: Quick,
    pub editor: Option<Editor>,
    pub new_group: Option<NewGroup>,
    pub group_settings: Option<GroupSettings>,
    pub members: Vec<Member>,
    pub sync_status: SyncStatus,
    link: Option<Link>,
    pub connect: Connect,
    members_tx: Sender<Result<Vec<Member>, ApiError>>,
    members_rx: Receiver<Result<Vec<Member>, ApiError>>,
    loading_members: bool,
    picked_tx: Sender<Picked>,
    picked_rx: Receiver<Picked>,
    pub toast: Option<Toast>,
    shot: Option<Shot>,
}

fn owner_of(a: &Account) -> String {
    format!("{}\n{}\n{}", a.server, a.workspace, a.email)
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
        let account = if demo { None } else { Account::load() };
        let state = match (&account, demo) {
            (_, true) => State { rows: crate::demo::rows(), ..State::fresh("demo") },
            (Some(a), _) => store.load(&owner_of(a)),
            (None, _) => State::default(),
        };
        let (tx, rx) = mpsc::channel();
        let (members_tx, members_rx) = mpsc::channel();
        let (picked_tx, picked_rx) = mpsc::channel();
        let mut app = App {
            demo,
            connect: Connect { server: settings.server.clone(), pending: None, tx, rx, error: None },
            settings,
            settings_open: opts.settings,
            system_palette: theme::detect_system(),
            applied: None,
            account: None,
            store,
            state,
            trash: Vec::new(),
            groups: Vec::new(),
            selected: None,
            tab: if opts.activity { Tab::Activity } else { Tab::Expenses },
            quick: Quick { focus: true, ..Quick::default() },
            editor: None,
            new_group: None,
            group_settings: None,
            members: Vec::new(),
            sync_status: SyncStatus::Off,
            link: None,
            members_tx,
            members_rx,
            loading_members: false,
            picked_tx,
            picked_rx,
            toast: None,
            shot: opts.screenshot.map(|path| Shot { path, frames: 0, requested: false, image: Arc::new(Mutex::new(None)), started: Instant::now() }),
        };
        app.refresh();
        let wanted = opts.group.as_deref().and_then(|g| app.groups.iter().find(|x| x.name == g || x.id == g));
        app.selected = wanted.or(app.groups.first()).map(|g| g.id.clone());
        if let Some(a) = account {
            app.start_sync(&cc.egui_ctx, a);
        }
        match opts.dialog.as_deref() {
            Some("expense") => {
                let first = app.group().and_then(|g| g.entries.iter().find(|e| e.kind == "expense")).map(|e| e.id.clone());
                if let Some(id) = first {
                    app.edit_entry(&id);
                }
            }
            Some("payment") => app.open_payment(None),
            Some("new-group") => app.open_new_group(),
            Some("group") => app.open_group_settings(),
            _ => {}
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
        self.toast = Some(Toast { ok, text: text.into(), at: Instant::now(), undo: None });
    }

    pub fn group(&self) -> Option<&Group> {
        let id = self.selected.as_ref()?;
        self.groups.iter().find(|g| &g.id == id)
    }

    pub fn waiting(&self) -> usize {
        self.state.queue.len()
    }

    /// Rebuilds what the window shows after the server copy or the queue changed.
    fn refresh(&mut self) {
        self.groups = model::view(&self.state.rows, &self.state.queue, &self.trash, self.state.me.as_deref());
        // Your own groups first, then the rest, each by the latest entry.
        let last = |g: &Group| g.entries.iter().map(|e| e.day.clone()).max().unwrap_or_default();
        self.groups.sort_by(|a, b| last(b).cmp(&last(a)).then(a.name.cmp(&b.name)));
        if self.selected.as_ref().is_none_or(|s| !self.groups.iter().any(|g| &g.id == s)) {
            self.selected = self.groups.first().map(|g| g.id.clone());
        }
    }

    fn persist(&mut self) {
        if self.demo {
            return;
        }
        if let Err(e) = self.store.save(&self.state) {
            self.toast(false, e);
        }
    }

    pub fn select(&mut self, id: &str) {
        self.selected = Some(id.to_string());
        self.quick = Quick { focus: true, ..Quick::default() };
    }

    // ---- Edits ----

    /// Queues a write, shows it at once and syncs soon.
    fn queue(&mut self, m: Mutation) {
        model::enqueue(&mut self.state.queue, m);
        self.refresh();
        self.persist();
        self.sync_now();
    }

    pub fn add_quick(&mut self) {
        let Some(g) = self.group().cloned() else { return };
        let Some(amount) = money::parse_amount(&self.quick.amount, &g.currency) else {
            self.quick.error = Some(if self.quick.amount.trim().is_empty() { "Type an amount.".into() } else { "That is not an amount.".into() });
            return;
        };
        if self.quick.title.trim().is_empty() {
            self.quick.error = Some("Say what it was for.".into());
            return;
        }
        let Some(payer) = self.quick.payer.clone().or_else(|| g.you().map(|p| p.id.clone())).or_else(|| g.people.first().map(|p| p.id.clone())) else {
            self.quick.error = Some("Add people to the group first.".into());
            return;
        };
        let parts: Vec<Part> = match &self.quick.only {
            Some(id) => vec![Part { person_id: id.clone(), value: amount as f64 }],
            None => g.people.iter().map(|p| Part { person_id: p.id.clone(), value: 1.0 }).collect(),
        };
        let input = EntryInput {
            id: crate::ids::uuid(),
            group_id: g.id.clone(),
            base_revision: None,
            kind: "expense".into(),
            title: self.quick.title.trim().to_string(),
            amount,
            day: crate::days::today(0),
            note: String::new(),
            payers: vec![Payer { person_id: payer, paid: amount }],
            split: SplitInput { mode: if self.quick.only.is_some() { "exact".into() } else { "equal".into() }, parts },
        };
        if let Err(e) = input.to_entry() {
            self.quick.error = Some(e);
            return;
        }
        let title = input.title.clone();
        self.queue(Mutation::save(&input));
        self.quick = Quick { payer: self.quick.payer.clone(), only: self.quick.only.clone(), focus: true, ..Quick::default() };
        self.toast(true, format!("Added \"{title}\" ({}).", money::format_money(amount, &g.currency)));
    }

    fn blank_editor(&self, g: &Group, payment: bool) -> Editor {
        let n = g.people.len();
        let you = g.you().or(g.people.first()).map(|p| p.id.clone()).unwrap_or_default();
        let to = g.people.iter().find(|p| p.id != you).map(|p| p.id.clone()).unwrap_or_default();
        Editor {
            group_id: g.id.clone(),
            id: crate::ids::uuid(),
            existing: false,
            base_revision: None,
            payment,
            title: String::new(),
            amount: String::new(),
            day: crate::days::today(0),
            note: String::new(),
            payer: PayerChoice::One(you),
            paid: vec![String::new(); n],
            mode: Mode::Equal,
            include: vec![true; n],
            values: vec![String::new(); n],
            to,
            error: None,
        }
    }

    pub fn open_expense(&mut self) {
        let Some(g) = self.group().cloned() else { return };
        let mut e = self.blank_editor(&g, false);
        e.title = self.quick.title.trim().to_string();
        e.amount = self.quick.amount.trim().to_string();
        self.editor = Some(e);
    }

    /// A payment form, filled from a settle-up row when there is one.
    pub fn open_payment(&mut self, plan: Option<&money::Transfer>) {
        let Some(g) = self.group().cloned() else { return };
        let mut e = self.blank_editor(&g, true);
        if let Some(t) = plan {
            e.payer = PayerChoice::One(t.from.clone());
            e.to = t.to.clone();
            e.amount = money::amount_text(t.amount, &g.currency);
        }
        self.editor = Some(e);
    }

    pub fn edit_entry(&mut self, id: &str) {
        let Some(g) = self.group().cloned() else { return };
        let Some(entry) = g.entries.iter().find(|e| e.id == id) else { return };
        let mut e = self.blank_editor(&g, entry.kind == "payment");
        let share = |pid: &str| entry.shares.iter().find(|s| s.person_id == pid);
        let payers: Vec<&model::Share> = entry.shares.iter().filter(|s| s.paid > 0).collect();
        e.id = entry.id.clone();
        e.existing = true;
        // The server refuses the edit when another device saved the entry after this revision.
        e.base_revision = entry.revision;
        e.title = entry.title.clone();
        e.amount = money::amount_text(entry.amount, &g.currency);
        e.day = entry.day.clone();
        e.note = entry.note.clone();
        e.payer = if payers.len() == 1 { PayerChoice::One(payers[0].person_id.clone()) } else { PayerChoice::Several };
        e.mode = Mode::from_key(&entry.split_mode);
        for (i, p) in g.people.iter().enumerate() {
            let s = share(&p.id);
            e.paid[i] = s.filter(|s| s.paid > 0).map(|s| money::amount_text(s.paid, &g.currency)).unwrap_or_default();
            e.include[i] = s.is_some_and(|s| s.owed > 0 || s.weight.is_some_and(|w| w > 0.0));
            e.values[i] = match (e.mode, s) {
                (Mode::Exact, Some(s)) if s.owed > 0 => money::amount_text(s.owed, &g.currency),
                (Mode::Percent | Mode::Shares, Some(s)) => s.weight.filter(|w| *w > 0.0).map(fmt_weight).unwrap_or_default(),
                _ => String::new(),
            };
        }
        if e.payment {
            e.to = entry.shares.iter().find(|s| s.owed > 0).map(|s| s.person_id.clone()).unwrap_or_default();
        }
        self.editor = Some(e);
    }

    /// The form as a save, or the first thing that is wrong with it.
    pub fn editor_input(&self, e: &Editor) -> Result<EntryInput, String> {
        let g = self.groups.iter().find(|g| g.id == e.group_id).ok_or("The group is gone.")?;
        let amount = money::parse_amount(&e.amount, &g.currency).ok_or(if e.amount.trim().is_empty() { "Type an amount." } else { "That is not an amount." })?;
        if !crate::days::is_day(e.day.trim()) {
            return Err("Give a date like 2026-12-04.".into());
        }
        let payers: Vec<Payer> = match &e.payer {
            PayerChoice::One(id) => vec![Payer { person_id: id.clone(), paid: amount }],
            PayerChoice::Several => g
                .people
                .iter()
                .zip(&e.paid)
                .filter(|(_, t)| !t.trim().is_empty())
                .map(|(p, t)| Ok(Payer { person_id: p.id.clone(), paid: money::parse_amount(t, &g.currency).ok_or(format!("What {} paid is not an amount.", p.name))? }))
                .collect::<Result<_, String>>()?,
        };
        let (mode, parts) = if e.payment {
            let from = payers.first().map(|p| p.person_id.clone()).unwrap_or_default();
            if e.to.is_empty() || e.to == from {
                return Err("A payment goes from one person to another.".into());
            }
            (Mode::Exact, vec![Part { person_id: e.to.clone(), value: amount as f64 }])
        } else {
            let mut parts = Vec::new();
            for (i, p) in g.people.iter().enumerate() {
                let v = e.values.get(i).map(String::as_str).unwrap_or("").trim();
                match e.mode {
                    Mode::Equal => {
                        if e.include.get(i) == Some(&true) {
                            parts.push(Part { person_id: p.id.clone(), value: 1.0 });
                        }
                    }
                    Mode::Exact if !v.is_empty() => {
                        let m = money::parse_amount(v, &g.currency).ok_or(format!("The amount for {} is not an amount.", p.name))?;
                        parts.push(Part { person_id: p.id.clone(), value: m as f64 });
                    }
                    Mode::Percent | Mode::Shares if !v.is_empty() => {
                        let w = money::parse_weight(v).ok_or(format!("The value for {} is not a number.", p.name))?;
                        if w > 0.0 {
                            parts.push(Part { person_id: p.id.clone(), value: w });
                        }
                    }
                    _ => {}
                }
            }
            (e.mode, parts)
        };
        let title = e.title.trim();
        if title.is_empty() && !e.payment {
            return Err("Say what the expense was for.".into());
        }
        let input = EntryInput {
            id: e.id.clone(),
            group_id: g.id.clone(),
            base_revision: e.base_revision,
            kind: if e.payment { "payment".into() } else { "expense".into() },
            title: if e.payment && title.is_empty() { "Payment".into() } else { title.to_string() },
            amount,
            day: e.day.trim().to_string(),
            note: e.note.trim().to_string(),
            payers,
            split: SplitInput { mode: mode.key().into(), parts },
        };
        input.to_entry()?;
        Ok(input)
    }

    pub fn save_editor(&mut self) {
        let Some(e) = self.editor.clone() else { return };
        match self.editor_input(&e) {
            Ok(input) => {
                self.editor = None;
                self.queue(Mutation::save(&input));
            }
            Err(err) => {
                if let Some(ed) = &mut self.editor {
                    ed.error = Some(err);
                }
            }
        }
    }

    pub fn delete_entry(&mut self, group_id: &str, entry_id: &str) {
        let Some(entry) = self.groups.iter().find(|g| g.id == group_id).and_then(|g| g.entries.iter().find(|e| e.id == entry_id)).cloned() else { return };
        self.editor = None;
        self.trash.retain(|e| e.id != entry.id);
        self.trash.push(entry.clone());
        self.queue(Mutation::new("entry.delete", json!({ "entryId": entry_id })));
        self.toast = Some(Toast { ok: true, text: format!("Deleted \"{}\".", entry.title), at: Instant::now(), undo: Some((group_id.into(), entry_id.into())) });
    }

    pub fn undo_delete(&mut self, group_id: &str, entry_id: &str) {
        self.toast = None;
        let waiting = self.state.queue.iter().position(|m| m.op == "entry.delete" && m.entry_id() == entry_id);
        if let Some(i) = waiting {
            // The delete never left this computer: forget it.
            self.state.queue.remove(i);
            self.refresh();
            self.persist();
        } else if self.trash.iter().any(|e| e.id == entry_id && e.group_id == group_id) {
            self.queue(Mutation::new("entry.restore", json!({ "entryId": entry_id })));
        }
    }

    pub fn export_csv(&mut self, ctx: &egui::Context) {
        let Some(g) = self.group() else { return };
        files::save(crate::csv::file_name(g), crate::csv::entries_csv(g), self.picked_tx.clone(), ctx.clone());
    }

    // ---- Group and people changes: these need the server ----

    fn changes_groups(&mut self) -> bool {
        if self.demo {
            self.toast(false, "The demo does not change groups.");
        }
        !self.demo
    }

    pub fn open_new_group(&mut self) {
        self.new_group = Some(NewGroup { currency: "EUR".into(), ..NewGroup::default() });
    }

    pub fn open_group_settings(&mut self) {
        let Some(g) = self.group() else { return };
        self.group_settings = Some(GroupSettings { group_id: g.id.clone(), name: g.name.clone(), ..GroupSettings::default() });
    }

    /// The workspace members, to link people. Needs the server; without it people join as guests.
    pub fn load_members(&mut self, ctx: &egui::Context) {
        if !self.members.is_empty() || self.loading_members || self.demo {
            return;
        }
        let Some(a) = &self.account else { return };
        let api = Api::new(&a.server, &a.token);
        let tx = self.members_tx.clone();
        let ctx = ctx.clone();
        self.loading_members = true;
        std::thread::spawn(move || {
            let _ = tx.send(api.members());
            ctx.request_repaint();
        });
    }

    fn poll_members(&mut self) {
        while let Ok(r) = self.members_rx.try_recv() {
            self.loading_members = false;
            if let Ok(m) = r {
                let email = self.account.as_ref().map(|a| a.email.clone()).unwrap_or_default();
                if let Some(me) = m.iter().find(|x| x.email.eq_ignore_ascii_case(&email)) {
                    self.state.me = Some(me.user_id.clone());
                }
                self.members = m;
            }
        }
    }

    fn my_name(&self) -> (String, Option<String>) {
        let me = self.state.me.clone().or_else(|| self.state.rows.me());
        let member = me.as_ref().and_then(|id| self.members.iter().find(|m| &m.user_id == id));
        let from_rows = me.as_ref().and_then(|id| self.state.rows.people.iter().find(|p| p.user_id.as_ref() == Some(id))).map(|p| p.name.clone());
        let email = self.account.as_ref().map(|a| a.email.clone()).unwrap_or_default();
        let name = member.map(|m| m.name.clone()).filter(|n| !n.is_empty()).or(from_rows).unwrap_or_else(|| email.split('@').next().unwrap_or("Me").to_string());
        (name, me)
    }

    pub fn create_group(&mut self) {
        let Some(form) = self.new_group.clone() else { return };
        if !self.changes_groups() {
            return;
        }
        let name = form.name.trim().to_string();
        if name.is_empty() {
            self.set_form_error("Give the group a name.");
            return;
        }
        let mut people = vec![self.my_name()];
        for n in form.people.split([',', '\n']).map(str::trim).filter(|n| !n.is_empty()) {
            // A workspace member by name or e-mail is linked, others join as guests.
            let member = self.members.iter().find(|m| m.name.eq_ignore_ascii_case(n) || m.email.eq_ignore_ascii_case(n));
            match member {
                Some(m) if people.iter().any(|p| p.1.as_deref() == Some(m.user_id.as_str())) => {}
                Some(m) => people.push((if m.name.is_empty() { n.to_string() } else { m.name.clone() }, Some(m.user_id.clone()))),
                None => people.push((n.to_string(), None)),
            }
        }
        let id = crate::ids::uuid();
        self.new_group = None;
        self.queue(model::group_create(&id, &name, &form.currency, &people));
        self.select(&id);
        self.toast(true, format!("Made \"{name}\"."));
    }

    fn set_form_error(&mut self, e: &str) {
        if let Some(f) = &mut self.new_group {
            f.error = Some(e.into());
        } else if let Some(f) = &mut self.group_settings {
            f.error = Some(e.into());
        } else {
            self.toast(false, e.to_string());
        }
    }

    pub fn rename_group(&mut self) {
        let Some(f) = self.group_settings.clone() else { return };
        let name = f.name.trim().to_string();
        if name.is_empty() {
            self.set_form_error("Give the group a name.");
            return;
        }
        if self.changes_groups() {
            self.queue(Mutation::new("group.update", json!({ "groupId": f.group_id, "name": name })));
            self.toast(true, "Renamed the group.");
        }
    }

    pub fn add_person(&mut self, name: String, user_id: Option<String>) {
        let Some(f) = self.group_settings.clone() else { return };
        let name = name.trim().to_string();
        if name.is_empty() {
            self.set_form_error("Type a name.");
            return;
        }
        if !self.changes_groups() {
            return;
        }
        if let Some(s) = &mut self.group_settings {
            s.new_person.clear();
            s.error = None;
        }
        let mut input = json!({ "groupId": f.group_id, "id": crate::ids::uuid(), "name": name });
        if let Some(u) = user_id {
            input["userId"] = json!(u);
        }
        self.queue(Mutation::new("person.add", input));
        self.toast(true, format!("Added {name}."));
    }

    pub fn remove_person(&mut self, person_id: String, name: String) {
        if self.changes_groups() {
            self.queue(Mutation::new("person.remove", json!({ "personId": person_id })));
            self.toast(true, format!("Removed {name}."));
        }
    }

    pub fn delete_group(&mut self) {
        let Some(f) = self.group_settings.clone() else { return };
        if self.changes_groups() {
            self.group_settings = None;
            self.queue(Mutation::new("group.delete", json!({ "groupId": f.group_id })));
            self.toast(true, "Deleted the group.");
        }
    }

    // ---- Sync ----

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
                Some(ApiError::Network(e)) => SyncStatus::Offline(e.clone()),
                Some(e) => SyncStatus::Failed(e.to_string()),
            };
            self.apply_sync(outcome);
        }
        let Some(link) = &mut self.link else { return };
        // Offline, try again every 10 seconds too; the queue goes out as soon as the server answers.
        let due = link.last.is_none_or(|l| l.elapsed() >= sync::EVERY);
        if !link.busy && due {
            link.busy = true;
            link.last = Some(Instant::now());
            if matches!(self.sync_status, SyncStatus::Done(_) | SyncStatus::Off) {
                self.sync_status = SyncStatus::Syncing;
            }
            let _ = link.tx.send(Ask::Now { client_id: self.state.client_id.clone(), cursor: self.state.cursor.clone(), writes: self.state.queue.clone() });
        }
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    fn apply_sync(&mut self, outcome: Outcome) {
        self.state.queue.retain(|m| !outcome.done.contains(&m.id));
        for (m, why) in &outcome.refused {
            self.state.queue.retain(|o| o.id != m.id);
            let entry = self.groups.iter().flat_map(|g| &g.entries).find(|e| !m.entry_id().is_empty() && e.id == m.entry_id());
            let what = entry.map(|e| format!("\"{}\"", e.title)).unwrap_or_else(|| "A change".into());
            self.toast(false, format!("{what} was not saved: {why}"));
        }
        if let Some(pull) = outcome.pull {
            self.state.cursor = Some(pull.cursor.clone());
            self.state.rows.merge(pull);
            if self.state.me.is_none() {
                self.state.me = self.state.rows.me();
            }
        }
        self.refresh();
        self.persist();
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
        match signin::start(&server, self.palette(ctx).theme(), ctx.clone(), self.connect.tx.clone()) {
            Ok(p) => self.connect.pending = Some(p),
            Err(e) => self.connect.error = Some(e),
        }
    }

    fn poll_connect(&mut self, ctx: &egui::Context) {
        let Ok(ev) = self.connect.rx.try_recv() else { return };
        self.connect.pending = None;
        match ev {
            signin::Event::Done(account) => {
                if let Err(e) = account.save() {
                    self.connect.error = Some(format!("Cannot save the sign-in: {e}"));
                    return;
                }
                self.state = self.store.load(&owner_of(&account));
                self.refresh();
                self.toast(true, format!("Signed in to {}.", if account.workspace.is_empty() { "Soroi" } else { &account.workspace }));
                self.settings_open = false;
                self.start_sync(ctx, account);
            }
            signin::Event::Failed(e) => self.connect.error = Some(e),
        }
    }

    /// Signs out on this computer and drops the local copy. Edits that wait are lost, so the
    /// Settings button says how many there are.
    pub fn sign_out(&mut self) {
        Account::forget();
        if let Some(l) = self.link.take() {
            let _ = l.tx.send(Ask::Stop);
        }
        self.store.clear();
        self.state = State::default();
        self.trash.clear();
        self.members.clear();
        self.refresh();
        self.account = None;
        self.sync_status = SyncStatus::Off;
        self.settings_open = false;
    }

    // ---- Frame ----

    fn poll_files(&mut self) {
        while let Ok(p) = self.picked_rx.try_recv() {
            match p {
                Picked::Save(path) => self.toast(true, format!("Saved {}", path.display())),
                Picked::Failed(e) => self.toast(false, e),
            }
        }
    }

    fn show_toast(&mut self, ctx: &egui::Context, t: &Theme) {
        let Some(toast) = &self.toast else { return };
        let age = toast.at.elapsed().as_secs_f32();
        let life = if toast.undo.is_some() { 8.0 } else if toast.ok { 3.0 } else { 7.0 };
        if age > life && self.shot.is_none() {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(100));
        let alpha = if self.shot.is_some() { 1.0 } else { ((life - age) / 0.3).clamp(0.0, 1.0) };
        if let Some((g, e)) = views::toast(ctx, t, toast, alpha) {
            self.undo_delete(&g, &e);
        }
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

    fn keys(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};
        if self.editor.is_some() || self.new_group.is_some() || self.group_settings.is_some() || self.settings_open {
            return;
        }
        let cmd = Modifiers::COMMAND;
        if ctx.input_mut(|i| i.consume_key(cmd, Key::N)) {
            self.open_expense();
        }
        if ctx.input_mut(|i| i.consume_key(cmd, Key::P)) {
            self.open_payment(None);
        }
        if ctx.input_mut(|i| i.consume_key(cmd, Key::L)) {
            self.quick.focus = true;
            self.tab = Tab::Expenses;
        }
        if ctx.input_mut(|i| i.consume_key(cmd, Key::E)) {
            self.export_csv(ctx);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5)) {
            self.sync_now();
        }
        let step = ctx.input_mut(|i| {
            if i.consume_key(Modifiers::ALT, Key::ArrowDown) {
                1
            } else if i.consume_key(Modifiers::ALT, Key::ArrowUp) {
                -1
            } else {
                0
            }
        });
        if step != 0 && !self.groups.is_empty() {
            let at = self.selected.as_ref().and_then(|s| self.groups.iter().position(|g| &g.id == s)).unwrap_or(0) as i64;
            let next = (at + step).rem_euclid(self.groups.len() as i64) as usize;
            let id = self.groups[next].id.clone();
            self.select(&id);
        }
    }
}

pub fn fmt_weight(w: f64) -> String {
    let s = format!("{w:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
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
        self.poll_files();
        self.poll_connect(&ctx);
        self.poll_members();
        self.keys(&ctx);
        views::shell(ui, &t, self);
        if self.editor.is_some() {
            views::editor::show(&ctx, &t, self);
        }
        if self.new_group.is_some() {
            views::groups::new_group(&ctx, &t, self);
        }
        if self.group_settings.is_some() {
            views::groups::settings(&ctx, &t, self);
        }
        if self.settings_open {
            views::settings::show(&ctx, &t, self);
        }
        self.tick_sync(&ctx);
        self.show_toast(&ctx, &t);
        self.screenshot(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.persist();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_weights() {
        assert_eq!(fmt_weight(33.3333), "33.3333");
        assert_eq!(fmt_weight(2.0), "2");
    }
}
