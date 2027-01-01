use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration as StdDuration, Instant, SystemTime};

use chrono::{Datelike, Duration, Local, Months, NaiveDate, NaiveDateTime};
use eframe::egui::{self, ColorImage, Frame, Key, Margin, Modifiers, Ui, ViewportCommand};
use soroi_desktop_popover::Popover;

use crate::account::Account;
use crate::expand::Instance;
use crate::settings::{Calendar, Settings};
use crate::soroi::{self, ApiError, Snapshot};
use crate::store::Store;
use crate::sync::{self, Done};
use crate::theme::{self, Choice, Palette, Theme};
use crate::{demo, local, notes, remind, signin, single, tz, views};

#[derive(Default)]
pub struct Options {
    pub theme: Option<Choice>,
    pub demo: bool,
    /// Opened from the bar: closes when it loses focus, like a menu.
    pub popover: bool,
    /// The large window with events in the day cells.
    pub full: bool,
    pub screenshot: Option<PathBuf>,
    pub calendars: bool,
    /// Opens the form for a new event in the built-in calendar.
    pub new_event: bool,
    pub date: Option<NaiveDate>,
    /// Top-left corner of the window in points. The macOS menu bar item puts the popover under itself.
    pub at: Option<[f32; 2]>,
}

impl Options {
    pub fn parse(args: &[String]) -> Result<Options, String> {
        let mut o = Options::default();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            let mut value = || it.next().cloned().ok_or(format!("{a} needs a value"));
            match a.as_str() {
                "--theme" => {
                    let v = value()?;
                    o.theme = Some(Choice::from_key(&v).ok_or(format!("unknown theme {v}"))?);
                }
                "--demo" => o.demo = true,
                "--popover" | "--toggle" => o.popover = true,
                "--window" => o.full = true,
                "--screenshot" => o.screenshot = Some(PathBuf::from(value()?)),
                "--calendars" => o.calendars = true,
                "--new-event" => o.new_event = true,
                "--at" => {
                    let v = value()?;
                    o.at = Some(parse_at(&v).ok_or(format!("--at needs x,y, not {v}"))?);
                }
                "--date" => {
                    let v = value()?;
                    o.date = Some(
                        NaiveDate::parse_from_str(&v, "%Y-%m-%d")
                            .map_err(|_| format!("--date needs YYYY-MM-DD, not {v}"))?,
                    );
                }
                other => return Err(format!("unknown option {other}")),
            }
        }
        Ok(o)
    }
}

fn parse_at(v: &str) -> Option<[f32; 2]> {
    let (x, y) = v.split_once(',')?;
    let (x, y) = (x.trim().parse::<f32>().ok()?, y.trim().parse::<f32>().ok()?);
    (x.is_finite() && y.is_finite()).then_some([x, y])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Month,
    Calendars,
    /// The form for a new or changed event in the built-in calendar.
    Event,
    /// A Soroi Notes task: done, open in Notes, or make it an event.
    Task,
}

#[derive(Default)]
pub struct AddForm {
    pub url: String,
    pub name: String,
    pub error: Option<String>,
    /// The link is on its way to Soroi.
    pub busy: bool,
}

/// Answers from Soroi Calendar, sent by background threads.
enum Remote {
    Synced(Result<Snapshot, ApiError>),
    /// A save or delete. The day to show after a save.
    Saved(Result<Option<NaiveDate>, ApiError>),
    /// Built-in events and web feeds moved to Soroi: the feed links Soroi took, and the
    /// first error, if any.
    Moved(Vec<String>, Result<(), String>),
    /// A link added in Calendars went to Soroi.
    Subscribed(Result<(), ApiError>),
    /// A calendar from a link was removed on Soroi.
    Removed(Result<(), ApiError>),
}

struct Shot {
    path: PathBuf,
    frames: u32,
    requested: bool,
    image: Arc<Mutex<Option<Arc<ColorImage>>>>,
    started: Instant,
}

pub struct App {
    pub settings: Settings,
    pub bug: soroi_desktop_report::BugDialog,
    pub store: Store,
    tx: Sender<Done>,
    rx: Receiver<Done>,
    pub now: NaiveDateTime,
    /// First day of the month on screen.
    pub month: NaiveDate,
    pub selected: NaiveDate,
    pub view: View,
    pub add: AddForm,
    pub event: local::Form,
    /// The Soroi Notes page that the task view shows.
    pub task: String,
    /// Index of the calendar whose remove button waits for a second click.
    pub confirm_remove: Option<usize>,
    /// Occurrences for the grid and the agenda, and the key they were made for.
    list: Vec<Instance>,
    list_key: Option<(NaiveDate, NaiveDate, u64, u64)>,
    settings_rev: u64,
    popover: bool,
    full: bool,
    outside: Popover,
    demo: bool,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    shot: Option<Shot>,
    last_round: Instant,
    /// When the built-in calendars changed on disk, so a change made in Notes shows at once.
    disk: notes::Stamps,
    pub account: Option<Account>,
    pub signin: Option<signin::Pending>,
    signin_tx: Sender<signin::Event>,
    signin_rx: Receiver<signin::Event>,
    signing_out: Option<JoinHandle<bool>>,
    /// The last Soroi download: calendar roles and the stored events for edits.
    pub soroi: Snapshot,
    remote_tx: Sender<Remote>,
    remote_rx: Receiver<Remote>,
    soroi_busy: bool,
    pub soroi_error: Option<String>,
    /// A Soroi save or delete is on its way.
    pub saving: bool,
    /// Built-in events are on their way to Soroi.
    moving: bool,
    /// Feeds sent to Soroi in this run. A link Soroi refused is not sent again every minute.
    tried_feeds: Vec<String>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        let demo = opts.demo;
        let mut settings = if demo {
            Settings::default()
        } else {
            Settings::load()
        };
        if demo {
            settings.calendars = demo::calendars();
        }
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let (tx, rx) = channel();
        let (signin_tx, signin_rx) = channel();
        let (remote_tx, remote_rx) = channel();
        let account = if demo { None } else { Account::load() };
        let soroi = if account.is_some() {
            soroi::read_cache()
        } else {
            Snapshot::default()
        };
        let store = Store::from_cache(&settings.calendars);
        let now = now();
        let day = opts.date.unwrap_or(now.date());
        let mut app = App {
            settings,
            bug: Default::default(),
            store,
            tx,
            rx,
            now,
            month: first_of_month(day),
            selected: day,
            view: if opts.calendars {
                View::Calendars
            } else {
                View::Month
            },
            add: AddForm::default(),
            event: local::Form::default(),
            task: String::new(),
            confirm_remove: None,
            list: Vec::new(),
            list_key: None,
            settings_rev: 0,
            popover: opts.popover && opts.screenshot.is_none(),
            full: opts.full,
            outside: Popover::default(),
            demo,
            system_palette: theme::detect_system(),
            applied: None,
            shot: opts.screenshot.map(|path| Shot {
                path,
                frames: 0,
                requested: false,
                image: Arc::new(Mutex::new(None)),
                started: Instant::now(),
            }),
            last_round: Instant::now(),
            disk: notes::stamps(),
            account,
            signin: None,
            signin_tx,
            signin_rx,
            signing_out: None,
            soroi,
            remote_tx,
            remote_rx,
            soroi_busy: false,
            soroi_error: None,
            saving: false,
            moving: false,
            tried_feeds: Vec::new(),
        };
        // macOS does not activate an app without a Dock icon on its own. Without focus the popover
        // would also never close on blur.
        #[cfg(target_os = "macos")]
        if app.popover {
            cc.egui_ctx.send_viewport_cmd(ViewportCommand::Focus);
        }
        if !demo && app.shot.is_none() {
            remind::ensure(&app.store, &app.settings.calendars);
        }
        if opts.new_event {
            app.new_event();
        }
        app.name_from_feeds();
        let stale = app.store.stale(&app.settings.calendars);
        app.sync(&cc.egui_ctx, stale);
        app.sync_soroi_if_empty(&cc.egui_ctx);
        app
    }

    pub fn palette(&self, ctx: &egui::Context) -> Palette {
        match self.settings.theme {
            Choice::Fixed(p) => p,
            Choice::System => self.system_palette.unwrap_or(match ctx.system_theme() {
                Some(egui::Theme::Light) => Palette::RosePineDawn,
                _ => Palette::RosePine,
            }),
        }
    }

    /// Changes the settings and saves them. Demo runs never save.
    pub fn change(&mut self, f: impl FnOnce(&mut Settings)) {
        f(&mut self.settings);
        self.settings_rev += 1;
        if !self.demo {
            self.settings.save();
        }
    }

    pub fn sync(&mut self, ctx: &egui::Context, urls: Vec<String>) {
        let (remote, urls): (Vec<String>, Vec<String>) =
            urls.into_iter().partition(|u| soroi::is_soroi(u));
        if !remote.is_empty() {
            self.sync_soroi(ctx);
        }
        if urls.is_empty() {
            return;
        }
        for u in &urls {
            self.store.mark_loading(u);
        }
        let ctx = ctx.clone();
        sync::spawn(urls, self.tx.clone(), move || ctx.request_repaint());
        self.last_round = Instant::now();
    }

    pub fn sync_all(&mut self, ctx: &egui::Context) {
        let urls = self
            .settings
            .calendars
            .iter()
            .map(|c| c.url.clone())
            .collect();
        self.sync(ctx, urls);
        self.sync_soroi(ctx);
    }

    /// Downloads the Soroi list and events on a background thread. One download at a time.
    pub fn sync_soroi(&mut self, ctx: &egui::Context) {
        let Some(account) = self.account.clone() else {
            return;
        };
        if self.soroi_busy {
            return;
        }
        self.soroi_busy = true;
        for c in &self.settings.calendars {
            if soroi::is_soroi(&c.url) {
                self.store.mark_loading(&c.url);
            }
        }
        let (tx, ctx) = (self.remote_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let r = soroi::Api::new(&account).fetch();
            let _ = tx.send(Remote::Synced(r));
            ctx.request_repaint();
        });
    }

    /// Soroi calendars sync with the feeds when stale. Without any yet, nothing would ask for the list.
    fn sync_soroi_if_empty(&mut self, ctx: &egui::Context) {
        if !self
            .settings
            .calendars
            .iter()
            .any(|c| soroi::is_soroi(&c.url))
        {
            self.sync_soroi(ctx);
        }
    }

    fn apply_soroi(&mut self, result: Result<Snapshot, ApiError>) {
        let snap = match result {
            Ok(snap) => snap,
            Err(e) => {
                if e == ApiError::Unauthorized && self.account.is_some() {
                    self.soroi_error = Some(e.to_string());
                }
                for c in self.settings.calendars.clone() {
                    if soroi::is_soroi(&c.url) {
                        self.store.apply(Done {
                            url: c.url,
                            result: Err(e.to_string()),
                        });
                    }
                }
                return;
            }
        };
        self.soroi_error = None;
        let mut next = self.settings.clone();
        let removed = soroi::reconcile(&mut next, &snap.calendars);
        if next != self.settings {
            self.change(|s| *s = next);
        }
        for url in removed {
            self.store.remove(&url);
            sync::remove_cache(&url);
        }
        let zone = tz::local();
        for cal in &snap.calendars {
            let url = soroi::url_of(&cal.id);
            let text = snap.feed(cal, zone);
            sync::write_cache(&url, &text);
            self.store.apply(Done {
                url,
                result: Ok(text),
            });
        }
        if !snap.tasks.is_empty() {
            self.add_notes_calendar();
        }
        self.soroi = snap;
    }

    /// Puts the Notes calendar on the list for Soroi tasks, also without the Notes app here.
    fn add_notes_calendar(&mut self) {
        if self.demo
            || self
                .settings
                .calendars
                .iter()
                .any(|c| notes::is_notes(&c.url))
        {
            return;
        }
        let cal = Calendar {
            name: notes::NAME.into(),
            url: notes::URL.into(),
            hue: self.settings.free_hue(),
            on: true,
        };
        self.change(|s| s.calendars.push(cal));
        self.store.load_cache(notes::URL);
    }

    fn take_remote(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.remote_rx.try_recv() {
            match msg {
                Remote::Synced(r) => {
                    self.soroi_busy = false;
                    self.apply_soroi(r);
                    self.move_local(ctx);
                }
                Remote::Moved(feeds, r) => {
                    self.moving = false;
                    self.store.load_cache(local::URL);
                    self.drop_local_feeds(&feeds);
                    if let Err(e) = r {
                        self.soroi_error = Some(format!("Cannot move to Soroi: {e}"));
                    }
                    self.sync_soroi(ctx);
                }
                Remote::Subscribed(r) => {
                    self.add.busy = false;
                    match r {
                        Ok(()) => {
                            self.add = AddForm::default();
                            self.sync_soroi(ctx);
                        }
                        Err(e) => self.add.error = Some(e.to_string()),
                    }
                }
                Remote::Removed(r) => {
                    self.confirm_remove = None;
                    if let Err(e) = r {
                        self.soroi_error = Some(e.to_string());
                    }
                    self.sync_soroi(ctx);
                }
                Remote::Saved(r) => {
                    self.saving = false;
                    match r {
                        Ok(day) => {
                            let cal = std::mem::take(&mut self.event).cal;
                            self.show_calendar(&cal);
                            self.view = View::Month;
                            if let Some(d) = day {
                                self.go(d);
                            }
                            self.sync_soroi(ctx);
                        }
                        // The form shows its own error. Elsewhere the footer does.
                        Err(e) => {
                            if e == ApiError::Unauthorized || self.view != View::Event {
                                self.soroi_error = Some(e.to_string());
                            }
                            self.event.error = Some(e.to_string());
                        }
                    }
                }
            }
        }
        if signin::sign_out_failed(&mut self.signing_out) {
            self.soroi_error = Some(signin::NOT_SIGNED_OUT.into());
        }
        while let Ok(ev) = self.signin_rx.try_recv() {
            self.signin = None;
            match ev {
                signin::Event::Done(a) => {
                    if let Err(e) = a.save() {
                        eprintln!("dayglass: cannot save the Soroi account: {e}");
                    }
                    self.account = Some(a);
                    self.soroi_error = None;
                    self.sync_soroi(ctx);
                }
                signin::Event::Failed(e) => self.soroi_error = Some(e),
            }
        }
    }

    /// Opens the browser to connect this computer to Soroi Calendar.
    pub fn connect_soroi(&mut self, ctx: &egui::Context) {
        let server = std::env::var("DAYGLASS_SOROI_URL")
            .unwrap_or_else(|_| crate::account::DEFAULT_SERVER.to_string());
        match signin::start(
            &server,
            self.palette(ctx).theme(),
            ctx.clone(),
            self.signin_tx.clone(),
        ) {
            Ok(p) => {
                self.signin = Some(p);
                self.soroi_error = None;
            }
            Err(e) => self.soroi_error = Some(e),
        }
    }

    /// Ends the sign-in here and on the server, and drops the Soroi calendars from this computer.
    /// Soroi keeps them.
    pub fn disconnect_soroi(&mut self, ctx: &egui::Context) {
        Account::forget();
        self.signing_out = self
            .account
            .take()
            .map(|a| signin::sign_out(a, ctx.clone()));
        self.signin = None;
        self.soroi_error = None;
        let urls: Vec<String> = self
            .settings
            .calendars
            .iter()
            .filter(|c| soroi::is_soroi(&c.url))
            .map(|c| c.url.clone())
            .collect();
        self.change(|s| s.calendars.retain(|c| !soroi::is_soroi(&c.url)));
        for url in urls {
            self.store.remove(&url);
            sync::remove_cache(&url);
        }
        soroi::remove_cache();
        self.soroi = Snapshot::default();
    }

    /// The Soroi calendar that replaces the built-in one while connected. See `Snapshot::home`.
    pub fn home(&self) -> Option<String> {
        self.account.as_ref()?;
        let url = soroi::url_of(&self.soroi.home()?.id);
        self.settings
            .calendars
            .iter()
            .any(|c| c.url == url)
            .then_some(url)
    }

    /// The built-in calendar steps aside while Soroi has a home for its events. It shows again
    /// when it still holds events, for example when moving them failed.
    pub fn local_hidden(&self) -> bool {
        self.home().is_some()
            && self
                .store
                .get(local::URL)
                .is_none_or(|e| e.feed.events.is_empty())
    }

    /// Moves what only this computer has to Soroi, so the web and the phone show it too: the
    /// built-in events go into the home calendar, web feeds become calendars from a link.
    /// Each event leaves the file, and each feed the list, only after the server took it.
    fn move_local(&mut self, ctx: &egui::Context) {
        if self.moving || self.demo {
            return;
        }
        let (Some(account), Some(home)) = (self.account.clone(), self.soroi.home().cloned()) else {
            return;
        };
        let events = local::events();
        // A feed Soroi reads already only leaves the list. The others are added there first.
        let on_server: Vec<String> = self
            .soroi
            .calendars
            .iter()
            .filter_map(|c| c.feed_url.clone())
            .collect();
        let (known, feeds): (Vec<Calendar>, Vec<Calendar>) = self
            .settings
            .calendars
            .iter()
            .filter(|c| soroi::is_web_feed(&c.url))
            .cloned()
            .partition(|c| on_server.contains(&c.url));
        let known: Vec<String> = known.into_iter().map(|c| c.url).collect();
        self.drop_local_feeds(&known);
        let feeds: Vec<Calendar> = feeds
            .into_iter()
            .filter(|c| !self.tried_feeds.contains(&c.url))
            .collect();
        self.tried_feeds.extend(feeds.iter().map(|c| c.url.clone()));
        if events.is_empty() && feeds.is_empty() {
            return;
        }
        self.moving = true;
        let (tx, ctx) = (self.remote_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let api = soroi::Api::new(&account);
            let zone = tz::local();
            let mut result = Ok(());
            for e in events {
                let moved = soroi::draft_of_local(&e, &home.id, zone)
                    .and_then(|d| api.save(&d).map_err(|e| e.to_string()))
                    .and_then(|()| local::delete(&e.uid));
                if let Err(err) = moved {
                    eprintln!("dayglass: cannot move {} to Soroi: {err}", e.uid);
                    result = result.and(Err(err));
                }
            }
            let mut taken = Vec::new();
            for c in feeds {
                match api.subscribe(&c.url, &c.name) {
                    Ok(()) => taken.push(c.url),
                    Err(ApiError::Server(m)) if m.contains("already") => taken.push(c.url),
                    Err(err) => {
                        eprintln!("dayglass: cannot add {} to Soroi: {err}", c.url);
                        result = result.and(Err(format!("{}: {err}", c.name)));
                    }
                }
            }
            let _ = tx.send(Remote::Moved(taken, result));
            ctx.request_repaint();
        });
    }

    /// Takes feeds that Soroi now reads off this computer's list.
    fn drop_local_feeds(&mut self, urls: &[String]) {
        if urls.is_empty() {
            return;
        }
        self.change(|s| s.calendars.retain(|c| !urls.contains(&c.url)));
        for url in urls {
            self.store.remove(url);
            sync::remove_cache(url);
        }
    }

    /// A calendar from a link that this person owns on Soroi. They may remove it.
    pub fn removable_feed(&self, url: &str) -> bool {
        self.soroi.calendar(url).is_some_and(|c| c.feed && c.owner)
    }

    /// Calendars a new event can go to: the built-in one, then Soroi calendars the person may change.
    pub fn writable_calendars(&self) -> Vec<(String, String)> {
        let hidden = self.local_hidden();
        self.settings
            .calendars
            .iter()
            .filter(|c| {
                (local::is_local(&c.url) && !hidden)
                    || self.soroi.calendar(&c.url).is_some_and(|r| r.writable)
            })
            .map(|c| (c.url.clone(), self.display_name(c)))
            .collect()
    }

    pub fn add_calendar(&mut self, ctx: &egui::Context) {
        let url = sync::normalize(&self.add.url);
        if url.is_empty() {
            self.add.error = Some("Paste a calendar link first".into());
            return;
        }
        // Connected: Soroi reads the link, so the web and the phone show it too.
        if let Some(account) = self.account.clone().filter(|_| soroi::is_web_feed(&url)) {
            if self.add.busy {
                return;
            }
            self.add.busy = true;
            self.add.error = None;
            let name = self.add.name.clone();
            let (tx, ctx) = (self.remote_tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                let r = soroi::Api::new(&account).subscribe(&url, &name);
                let _ = tx.send(Remote::Subscribed(r));
                ctx.request_repaint();
            });
            return;
        }
        let known = url.starts_with("https://")
            || url.starts_with("http://")
            || url.starts_with("file://")
            || url.starts_with('/');
        if !known && !demo::is_demo(&url) {
            self.add.error = Some("The link must start with https://, webcal:// or /".into());
            return;
        }
        if self.settings.calendars.iter().any(|c| c.url == url) {
            self.add.error = Some("This calendar is already in the list".into());
            return;
        }
        let cal = Calendar {
            name: self.add.name.trim().to_string(),
            url: url.clone(),
            hue: self.settings.free_hue(),
            on: true,
        };
        self.change(|s| s.calendars.push(cal));
        self.add = AddForm::default();
        self.sync(ctx, vec![url]);
    }

    pub fn remove_calendar(&mut self, ctx: &egui::Context, i: usize) {
        let Some(c) = self.settings.calendars.get(i).cloned() else {
            return;
        };
        if self.removable_feed(&c.url) {
            let (Some(account), Some(id)) = (
                self.account.clone(),
                c.url.strip_prefix(soroi::PREFIX).map(str::to_string),
            ) else {
                return;
            };
            let (tx, ctx) = (self.remote_tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(Remote::Removed(
                    soroi::Api::new(&account).remove_calendar(&id),
                ));
                ctx.request_repaint();
            });
            return;
        }
        if notes::is_builtin(&c.url) {
            return;
        }
        self.change(|s| {
            s.calendars.remove(i);
        });
        self.store.remove(&c.url);
        if !self.demo {
            sync::remove_cache(&c.url);
        }
        self.confirm_remove = None;
    }

    /// The built-in calendar's index, when it is on the list. Demo runs have none.
    pub fn local_index(&self) -> Option<usize> {
        self.settings
            .calendars
            .iter()
            .position(|c| local::is_local(&c.url))
    }

    /// True when a new event has a calendar to go to.
    pub fn can_add(&self) -> bool {
        self.local_index().is_some() || self.home().is_some()
    }

    pub fn new_event(&mut self) {
        if !self.can_add() {
            return;
        }
        self.event = local::Form::new(self.selected, self.now);
        if let Some(home) = self.home() {
            self.event.cal = home;
        }
        self.view = View::Event;
    }

    /// What a click on the event does, for its hover card. None when nothing happens.
    pub fn click_hint(&self, i: &Instance) -> Option<&'static str> {
        let url = &self.settings.calendars.get(i.cal)?.url;
        if soroi::is_soroi(url) {
            let writable = self.soroi.calendar(url).is_some_and(|c| c.writable);
            let birthday = self.soroi.event(&i.uid).is_none_or(|e| e.birthday);
            (writable && !birthday).then_some("Click to edit")
        } else if Some(i.cal) == self.local_index() {
            Some("Click to edit")
        } else if notes::soroi_page_id(&i.uid).is_some() {
            Some("Click for the task")
        } else {
            notes::page_id(&i.uid).map(|_| "Click to open in Notes")
        }
    }

    pub fn click_event(&mut self, uid: &str) {
        if let Some(id) = notes::soroi_page_id(uid) {
            self.task = id.to_string();
            self.event = local::Form::default();
            self.view = View::Task;
            return;
        }
        match notes::page_id(uid) {
            Some(id) => notes::open(id),
            None => match self.soroi.event(uid) {
                Some(e) => {
                    self.event = soroi::form_of(e, tz::local());
                    self.view = View::Event;
                }
                None => self.edit_event(uid),
            },
        }
    }

    /// Reads the built-in calendars again when their files changed.
    fn watch_disk(&mut self) {
        let disk = notes::stamps();
        if self.demo || disk == self.disk {
            return;
        }
        self.disk = disk;
        for c in self.settings.calendars.clone() {
            if notes::is_builtin(&c.url) {
                self.store.load_cache(&c.url);
            }
        }
    }

    pub fn edit_event(&mut self, uid: &str) {
        if let Some(e) = local::events().into_iter().find(|e| e.uid == uid) {
            self.event = local::Form::from_event(&e);
            self.view = View::Event;
        }
    }

    pub fn save_event(&mut self) {
        if soroi::is_soroi(&self.event.cal) {
            return self.save_soroi();
        }
        let result = self.event.event(tz::local().name()).and_then(|e| {
            let day = match &e.start {
                Some(crate::ics::Stamp::Date(d)) => *d,
                Some(crate::ics::Stamp::Zoned(d, _) | crate::ics::Stamp::Utc(d)) => d.date(),
                None => self.selected,
            };
            local::put(e).map(|()| day)
        });
        match result {
            Ok(day) => {
                self.after_local_change();
                self.go(day);
            }
            Err(e) => self.event.error = Some(e),
        }
    }

    pub fn delete_event(&mut self) {
        let Some(uid) = self.event.uid.clone() else {
            return;
        };
        if soroi::is_soroi(&self.event.cal) {
            return self.send_soroi(move |api| api.delete(&uid).map(|()| None));
        }
        match local::delete(&uid) {
            Ok(()) => self.after_local_change(),
            Err(e) => self.event.error = Some(e),
        }
    }

    /// Ticks a task off, or opens it again, in Notes here or on Soroi.
    pub fn set_task_done(&mut self, uid: &str, done: bool) {
        if let Some(id) = notes::page_id(uid) {
            return notes::set_done(id, done);
        }
        let Some(t) = notes::soroi_page_id(uid)
            .and_then(|id| self.soroi.task(id))
            .cloned()
        else {
            return;
        };
        self.send_soroi(move |api| api.set_task_done(&t, done).map(|()| None));
    }

    /// True when the event in the form can become a Notes task: a single event saved on Soroi.
    pub fn can_make_task(&self) -> bool {
        let e = self
            .event
            .uid
            .as_deref()
            .and_then(|uid| self.soroi.event(uid));
        e.is_some_and(|e| e.repeat == "none" && !e.birthday)
    }

    pub fn make_task(&mut self) {
        let Some(uid) = self.event.uid.clone() else {
            return;
        };
        self.show_calendar(notes::URL);
        self.send_soroi(move |api| api.event_to_task(&uid, tz::local()).map(|()| None));
    }

    /// Makes the task in the task view an event in the home calendar.
    pub fn make_event(&mut self) {
        let Some(home) = self.soroi.home().map(|c| c.id.clone()) else {
            self.soroi_error = Some("You have no own calendar on Soroi".into());
            return;
        };
        self.show_calendar(&soroi::url_of(&home));
        let page = self.task.clone();
        self.send_soroi(move |api| api.task_to_event(&page, &home, tz::local()).map(|()| None));
    }

    /// Opens the task's page in Soroi Notes in the browser.
    pub fn open_task(&self) {
        if let Some(a) = &self.account {
            signin::open_url(&soroi::notes_page_url(&a.server, &self.task));
        }
    }

    fn save_soroi(&mut self) {
        let zone = tz::local();
        match soroi::draft_of(&self.event, zone) {
            Ok(d) => {
                let day = d.starts_at.with_timezone(&zone).date_naive();
                let day = if d.all_day {
                    d.starts_at.date_naive()
                } else {
                    day
                };
                self.send_soroi(move |api| api.save(&d).map(|()| Some(day)));
            }
            Err(e) => self.event.error = Some(e),
        }
    }

    /// Runs one change against Soroi on a background thread. The form waits for the answer.
    fn send_soroi(
        &mut self,
        call: impl FnOnce(&soroi::Api) -> Result<Option<NaiveDate>, ApiError> + Send + 'static,
    ) {
        let Some(account) = self.account.clone() else {
            self.event.error = Some("Connect to Soroi in Calendars".into());
            return;
        };
        if self.saving {
            return;
        }
        self.saving = true;
        self.event.error = None;
        let tx = self.remote_tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Remote::Saved(call(&soroi::Api::new(&account))));
        });
    }

    /// Shows the built-in calendar again, even when it was hidden, so the change is visible.
    fn after_local_change(&mut self) {
        self.store.load_cache(local::URL);
        remind::ensure(&self.store, &self.settings.calendars);
        self.show_calendar(local::URL);
        self.event = local::Form::default();
        self.view = View::Month;
    }

    /// Turns a hidden calendar on, so an event just saved in it does not vanish from view.
    fn show_calendar(&mut self, url: &str) {
        if let Some(i) = self
            .settings
            .calendars
            .iter()
            .position(|c| c.url == url && !c.on)
        {
            self.change(|s| s.calendars[i].on = true);
        }
    }

    /// Name to show: the user's name, then the feed's own name, then the host.
    pub fn display_name(&self, c: &Calendar) -> String {
        if !c.name.is_empty() {
            return c.name.clone();
        }
        if let Some(n) = self.store.get(&c.url).and_then(|e| e.feed.name.clone()) {
            return n;
        }
        let rest = c.url.split("://").nth(1).unwrap_or(&c.url);
        rest.split('/').next().unwrap_or(rest).to_string()
    }

    pub fn go(&mut self, day: NaiveDate) {
        self.selected = day;
        self.month = first_of_month(day);
    }

    pub fn shift_month(&mut self, months: i32) {
        let m = if months >= 0 {
            self.month.checked_add_months(Months::new(months as u32))
        } else {
            self.month
                .checked_sub_months(Months::new(months.unsigned_abs()))
        };
        let Some(m) = m else { return };
        self.month = m;
        // Keeps the same day number, or the last day of a shorter month.
        let last = last_of_month(m).day();
        self.selected = m.with_day(self.selected.day().min(last)).unwrap_or(m);
    }

    /// The first day of the six-week grid.
    pub fn grid_start(&self) -> NaiveDate {
        self.month - Duration::days(self.month.weekday().num_days_from_monday() as i64)
    }

    /// Expands again only when the range, the feeds or the settings changed.
    fn update_list(&mut self) {
        let from = self.grid_start();
        // Two months past the selected day, so the agenda can name the next event.
        let to = (from + Duration::days(42)).max(self.selected + Duration::days(62));
        let key = (from, to, self.store.version, self.settings_rev);
        if self.list_key != Some(key) {
            self.list = self
                .store
                .instances(&self.settings.calendars, from, to, tz::local());
            self.list_key = Some(key);
        }
    }

    fn take_done(&mut self) {
        let mut any = false;
        while let Ok(done) = self.rx.try_recv() {
            self.store.apply(done);
            any = true;
        }
        if any {
            self.name_from_feeds();
        }
    }

    /// A calendar added without a name takes the name from its feed.
    fn name_from_feeds(&mut self) {
        let names: Vec<(usize, String)> = self
            .settings
            .calendars
            .iter()
            .enumerate()
            .filter(|(_, c)| c.name.is_empty())
            .filter_map(|(i, c)| Some((i, self.store.get(&c.url)?.feed.name.clone()?)))
            .collect();
        if !names.is_empty() {
            self.change(|s| names.into_iter().for_each(|(i, n)| s.calendars[i].name = n));
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.bug.is_open() {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.view != View::Month {
                self.view = View::Month;
            } else if self.popover {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            return;
        }
        if ctx.egui_wants_keyboard_input() || self.view != View::Month {
            return;
        }
        let pressed = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        let day = self.selected;
        if pressed(Key::ArrowLeft) || pressed(Key::H) {
            self.go(day - Duration::days(1));
        } else if pressed(Key::ArrowRight) || pressed(Key::L) {
            self.go(day + Duration::days(1));
        } else if pressed(Key::ArrowUp) || pressed(Key::K) {
            self.go(day - Duration::days(7));
        } else if pressed(Key::ArrowDown) || pressed(Key::J) {
            self.go(day + Duration::days(7));
        } else if pressed(Key::PageUp) {
            self.shift_month(-1);
        } else if pressed(Key::PageDown) {
            self.shift_month(1);
        } else if pressed(Key::T) || pressed(Key::Home) {
            self.go(self.now.date());
        } else if pressed(Key::R) {
            self.sync_all(ctx);
        } else if pressed(Key::Comma) {
            self.view = View::Calendars;
        } else if pressed(Key::N) {
            self.new_event();
        }
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        let loading = self
            .settings
            .calendars
            .iter()
            .any(|c| self.store.get(&c.url).is_some_and(|e| e.loading));
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        shot.frames += 1;
        if !shot.requested && !loading && shot.frames >= 10 {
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
        } else if shot.started.elapsed() > StdDuration::from_secs(30) {
            eprintln!("screenshot timed out");
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    /// Short sync state for the footer, and whether it is an error.
    pub fn status(&self) -> (String, bool) {
        if let Some(e) = &self.soroi_error {
            return (e.clone(), true);
        }
        if self.settings.calendars.iter().all(|c| !c.on) {
            return ("All calendars are hidden".into(), false);
        }
        // The built-in calendar has nothing to sync. Only feeds count here.
        let cals: Vec<&Calendar> = self
            .settings
            .calendars
            .iter()
            .filter(|c| c.on && !notes::is_builtin(&c.url))
            .collect();
        if cals.is_empty() {
            return ("Saved on this computer".into(), false);
        }
        let entries: Vec<_> = cals.iter().filter_map(|c| self.store.get(&c.url)).collect();
        if entries.iter().any(|e| e.loading) {
            return ("Syncing…".into(), false);
        }
        let failed = entries.iter().filter(|e| e.error.is_some()).count();
        if failed > 0 {
            let s = if failed == 1 { "" } else { "s" };
            return (format!("{failed} calendar{s} failed to sync"), true);
        }
        let oldest = entries.iter().filter_map(|e| e.synced).min();
        match oldest {
            Some(t) => (format!("Synced {}", ago(t)), false),
            None => ("Not synced yet".into(), false),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let t = self.palette(&ctx).theme();
        if self.applied != Some(t) {
            let v = t.visuals();
            ctx.set_visuals_of(egui::Theme::Dark, v.clone());
            ctx.set_visuals_of(egui::Theme::Light, v);
            self.applied = Some(t);
        }
        let now = now();
        // After midnight the selection follows today, unless the user picked another day.
        if now.date() != self.now.date() && self.selected == self.now.date() {
            self.go(now.date());
        }
        self.now = now;
        self.take_done();
        self.take_remote(&ctx);
        self.watch_disk();
        if self.last_round.elapsed() > sync::SOROI_STALE {
            let stale = self.store.stale(&self.settings.calendars);
            self.sync(&ctx, stale);
            self.sync_soroi_if_empty(&ctx);
            self.last_round = Instant::now();
        }
        self.keys(&ctx);
        if self.popover {
            // The user can copy a link elsewhere for the calendar form.
            let keep_open = self.view != View::Month;
            if self.outside.clicked_outside(&ctx, frame, keep_open) {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
        self.update_list();

        let list = std::mem::take(&mut self.list);
        Frame::NONE
            .fill(t.base)
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                // A narrow window has the layout of the popover.
                if self.full && ui.ctx().content_rect().width() >= 900.0 {
                    views::full::show(ui, &t, self, &list);
                    return;
                }
                match self.view {
                    View::Month => views::month::show(ui, &t, self, &list),
                    View::Calendars => views::calendars::show(ui, &t, self),
                    View::Event => views::event::show(ui, &t, self),
                    View::Task => views::task::show(ui, &t, self),
                }
            });
        self.list = list;
        self.bug.show(&ctx, &t);
        self.screenshot(&ctx);
        // Moves the "now" marks and the sync age along.
        ctx.request_repaint_after(StdDuration::from_secs(30));
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied
            .unwrap_or(Theme::MAIN)
            .base
            .to_normalized_gamma_f32()
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(t) = self.signing_out.take() {
            let _ = t.join();
        }
        single::release();
    }
}

pub fn now() -> NaiveDateTime {
    Local::now().with_timezone(&tz::local()).naive_local()
}

pub fn first_of_month(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

pub fn last_of_month(first: NaiveDate) -> NaiveDate {
    first
        .checked_add_months(Months::new(1))
        .map(|n| n - Duration::days(1))
        .unwrap_or(first)
}

pub fn ago(t: SystemTime) -> String {
    let secs = SystemTime::now()
        .duration_since(t)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    match secs {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", secs / 60),
        3600..86400 => format!("{} h ago", secs / 3600),
        _ => format!("{} d ago", secs / 86400),
    }
}

fn save_png(path: &std::path::Path, img: &ColorImage) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let [w, h] = img.size;
    let bytes: Vec<u8> = img
        .pixels
        .iter()
        .flat_map(|c| c.to_srgba_unmultiplied())
        .collect();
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
    fn at_takes_two_numbers() {
        assert_eq!(parse_at("812,30"), Some([812.0, 30.0]));
        assert_eq!(parse_at(" 6.5 , 31 "), Some([6.5, 31.0]));
        assert_eq!(parse_at("812"), None);
        assert_eq!(parse_at("a,b"), None);
        assert_eq!(parse_at("inf,3"), None);
    }

    #[test]
    fn at_and_window_parse() {
        let args = ["--popover", "--at", "10,20", "--window"].map(String::from);
        let o = Options::parse(&args).unwrap();
        assert!(o.popover);
        assert!(o.full);
        assert_eq!(o.at, Some([10.0, 20.0]));
        assert!(Options::parse(&["--at".to_string()]).is_err());
    }
}
