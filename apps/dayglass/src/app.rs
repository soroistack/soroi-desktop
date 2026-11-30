use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration as StdDuration, Instant, SystemTime};

use chrono::{Datelike, Duration, Local, Months, NaiveDate, NaiveDateTime};
use eframe::egui::{self, ColorImage, Frame, Key, Margin, Modifiers, Ui, ViewportCommand};

use crate::expand::Instance;
use crate::settings::{Calendar, Settings};
use crate::store::Store;
use crate::sync::{self, Done};
use crate::theme::{self, Choice, Palette, Theme};
use crate::{demo, local, notes, remind, single, tz, views};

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
}

#[derive(Default)]
pub struct AddForm {
    pub url: String,
    pub name: String,
    pub error: Option<String>,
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
    /// Index of the calendar whose remove button waits for a second click.
    pub confirm_remove: Option<usize>,
    /// Occurrences for the grid and the agenda, and the key they were made for.
    list: Vec<Instance>,
    list_key: Option<(NaiveDate, NaiveDate, u64, u64)>,
    settings_rev: u64,
    popover: bool,
    full: bool,
    had_focus: bool,
    demo: bool,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    shot: Option<Shot>,
    last_round: Instant,
    /// When the built-in calendars changed on disk, so a change made in Notes shows at once.
    disk: notes::Stamps,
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
        let store = Store::from_cache(&settings.calendars);
        let now = now();
        let day = opts.date.unwrap_or(now.date());
        let mut app = App {
            settings,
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
            confirm_remove: None,
            list: Vec::new(),
            list_key: None,
            settings_rev: 0,
            popover: opts.popover && opts.screenshot.is_none(),
            full: opts.full,
            had_focus: false,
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
    }

    pub fn add_calendar(&mut self, ctx: &egui::Context) {
        let url = sync::normalize(&self.add.url);
        if url.is_empty() {
            self.add.error = Some("Paste a calendar link first".into());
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

    pub fn remove_calendar(&mut self, i: usize) {
        let Some(c) = self.settings.calendars.get(i).cloned() else {
            return;
        };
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

    pub fn new_event(&mut self) {
        if self.local_index().is_none() {
            return;
        }
        self.event = local::Form::new(self.selected, self.now);
        self.view = View::Event;
    }

    /// What a click on the event does, for its hover card. None when nothing happens.
    pub fn click_hint(&self, i: &Instance) -> Option<&'static str> {
        if Some(i.cal) == self.local_index() {
            Some("Click to edit")
        } else {
            notes::page_id(&i.uid).map(|_| "Click to open in Notes")
        }
    }

    pub fn click_event(&mut self, uid: &str) {
        match notes::page_id(uid) {
            Some(id) => notes::open(id),
            None => self.edit_event(uid),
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
        match local::delete(&uid) {
            Ok(()) => self.after_local_change(),
            Err(e) => self.event.error = Some(e),
        }
    }

    /// Shows the built-in calendar again, even when it was hidden, so the change is visible.
    fn after_local_change(&mut self) {
        self.store.load_cache(local::URL);
        remind::ensure(&self.store, &self.settings.calendars);
        if let Some(i) = self
            .local_index()
            .filter(|i| !self.settings.calendars[*i].on)
        {
            self.change(|s| s.calendars[i].on = true);
        }
        self.event = local::Form::default();
        self.view = View::Month;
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

    /// A popover closes when focus moves elsewhere, but not while the user copies a link for the calendar form.
    fn close_on_blur(&mut self, ctx: &egui::Context) {
        if !self.popover {
            return;
        }
        match ctx.input(|i| i.viewport().focused) {
            Some(true) => self.had_focus = true,
            Some(false) if self.had_focus && self.view == View::Month => {
                ctx.send_viewport_cmd(ViewportCommand::Close)
            }
            _ => {}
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
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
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
        self.watch_disk();
        if self.last_round.elapsed() > sync::STALE {
            let stale = self.store.stale(&self.settings.calendars);
            self.sync(&ctx, stale);
            self.last_round = Instant::now();
        }
        self.keys(&ctx);
        self.close_on_blur(&ctx);
        self.update_list();

        let list = std::mem::take(&mut self.list);
        Frame::NONE
            .fill(t.base)
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                if self.full {
                    views::full::show(ui, &t, self, &list);
                    return;
                }
                match self.view {
                    View::Month => views::month::show(ui, &t, self, &list),
                    View::Calendars => views::calendars::show(ui, &t, self),
                    View::Event => views::event::show(ui, &t, self),
                }
            });
        self.list = list;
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
