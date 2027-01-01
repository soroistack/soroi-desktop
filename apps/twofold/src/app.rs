use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Pos2, Rect, Ui, pos2, vec2};
use eframe::glow;
use soroi_desktop_report::BugDialog;

use crate::desk::Desk;
use crate::gl::{Canvas, Gpu};
use crate::pages::{Event, Pages, Style, View as PageView};
use crate::pictures::{self, Picture, Pictures};
use crate::programs::Program;
use crate::recent::{self, Recent};
use crate::review::{Change, Mark, PROGRAM_SIZE, ProgramSpec, Review, Shows, Side, View};
use crate::settings::Settings;
use crate::theme::{self, Choice, Palette, Theme};
use crate::views;

/// Pages that stay loaded, so going back to them takes no time. More of them would fill the memory.
const LIVE_PAGES: usize = 8;
const LIVE_PROGRAMS: usize = 2;
/// The next page starts to load this long after you came to a change.
const PRELOAD: Duration = Duration::from_millis(1200);
/// A window without changes for this time has finished drawing.
const QUIET: Duration = Duration::from_millis(700);
pub const SERVER_START: Duration = Duration::from_secs(60);
const TOAST: Duration = Duration::from_secs(3);

pub struct Start {
    pub review: Option<Review>,
    /// Without a window, for an agent.
    pub is_check: bool,
    pub change: usize,
    pub theme: Option<Choice>,
}

/// What runs in a slot of a `Desk`. Changes with the same command share one program.
#[derive(Clone, PartialEq, Eq, Hash)]
enum What {
    Page(usize),
    Program(ProgramSpec),
}

pub struct Half {
    pub desk: Arc<Desk>,
    pub canvas: Arc<Mutex<Canvas>>,
    pub pages: Option<Result<Pages, String>>,
    pub programs: HashMap<u32, Result<Program, String>>,
    slots: HashMap<What, u32>,
    /// The most recent one is at the end.
    used: Vec<What>,
    /// The room for a window, from the last frame.
    pub body: Rect,
    pub shown: Option<Placed>,
    /// The mouse is over the window.
    pub inside: bool,
}

/// Where a window is on the screen.
#[derive(Clone, Copy, PartialEq)]
pub struct Placed {
    pub slot: u32,
    pub rect: Rect,
    /// In the units of the app in it.
    pub size: (i32, i32),
}

impl Placed {
    pub fn zoom(&self) -> f32 {
        self.rect.width() / self.size.0 as f32
    }

    pub fn to_app(self, pos: Pos2) -> (f64, f64) {
        let at = (pos - self.rect.min) / self.zoom();
        (at.x.into(), at.y.into())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Loading,
    /// The page shows, and its steps still run.
    Playing,
    Ready,
    /// It shows, but a selector or a step found nothing.
    Doubt(String),
    Broken(String),
    /// There is nothing to show on this side.
    Absent,
}

pub struct Zoom {
    pub factor: f32,
    /// The middle of the view, as a part of the picture.
    pub center: Pos2,
}

impl Default for Zoom {
    fn default() -> Self {
        Zoom { factor: 1.0, center: pos2(0.5, 0.5) }
    }
}

pub struct App {
    pub settings: Settings,
    is_check: bool,
    pub review: Option<Review>,
    server: Option<(Result<Program, String>, Instant)>,
    pub at: usize,
    came: Instant,
    pub halves: [Half; 2],
    pub pictures: Pictures,
    pub zoom: Zoom,
    next_slot: u32,
    /// The pane that has the keyboard.
    pub focus: Option<Side>,
    pub mouse_is_held: bool,
    /// The person's choice for acting on both sides at once. Without one, programs do and pages do not.
    pub both: Option<bool>,
    /// One large pane that flips between the sides.
    pub flip: Option<Side>,
    pub design: bool,
    pub list_open: bool,
    /// What differs between two pictures without a marked place, as parts of the picture from 0 to 1.
    pub found: HashMap<usize, Vec<[f32; 4]>>,
    comparing: Option<(usize, Receiver<Vec<[f32; 4]>>)>,
    toast: Option<(String, Instant)>,
    /// Input for the focused pane that egui must not see.
    pub queue: Vec<egui::Event>,
    /// A key that the focused page did not use, so it is one for Twofold.
    pub page_key: Option<egui::Key>,
    pub recent: Vec<Recent>,
    pub error: Option<String>,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    title: String,
    pub bug: BugDialog,
}

impl App {
    /// Needs the current OpenGL context, to learn what the graphics driver can share.
    pub fn new(ctx: &egui::Context, start: Start) -> Result<App, String> {
        theme::install(ctx);
        let mut settings = if start.is_check { Settings::default() } else { Settings::load() };
        settings.theme = start.theme.unwrap_or(settings.theme);
        let gpu = Gpu::detect().map(Arc::new);
        let keymap = crate::keymap::of_the_desktop();
        let half = |side: Side| {
            let ctx = ctx.clone();
            let formats = gpu.as_ref().map(|g| g.formats.clone());
            let desk = Desk::new(side.key(), formats, keymap.clone(), move || ctx.request_repaint())?;
            Ok::<_, String>(Half {
                desk: Arc::new(desk),
                canvas: Arc::new(Mutex::new(Canvas::new(gpu.clone()))),
                pages: None,
                programs: HashMap::new(),
                slots: HashMap::new(),
                used: Vec::new(),
                body: Rect::from_min_size(Pos2::ZERO, vec2(780.0, 780.0)),
                shown: None,
                inside: false,
            })
        };
        let mut app = App {
            settings,
            is_check: start.is_check,
            review: None,
            server: None,
            at: 0,
            came: Instant::now(),
            halves: [half(Side::Before)?, half(Side::After)?],
            pictures: Pictures::default(),
            zoom: Zoom::default(),
            next_slot: 1,
            focus: None,
            mouse_is_held: false,
            both: None,
            flip: None,
            design: false,
            list_open: false,
            found: HashMap::new(),
            comparing: None,
            toast: None,
            queue: Vec::new(),
            page_key: None,
            recent: recent::load(),
            error: None,
            system_palette: theme::detect_system(),
            applied: None,
            title: String::new(),
            bug: BugDialog::default(),
        };
        if let Some(review) = start.review {
            app.open(review, start.change);
        }
        Ok(app)
    }

    pub fn open(&mut self, review: Review, change: usize) {
        self.close_all();
        if !self.is_check {
            recent::add(&review);
        }
        (self.found, self.comparing, self.error) = (HashMap::new(), None, None);
        let folder = review.file.parent().unwrap_or(std::path::Path::new("/"));
        self.server = review.serve.as_ref().map(|run| (Program::serve(run, folder), Instant::now() + SERVER_START));
        self.review = Some(review);
        self.go(change);
    }

    pub fn open_file(&mut self, file: &std::path::Path) {
        match Review::load(file) {
            Ok(review) => self.open(review, 0),
            Err(e) => self.error = Some(e),
        }
    }

    pub fn change(&self) -> Option<&Change> {
        self.review.as_ref()?.changes.get(self.at)
    }

    pub fn count(&self) -> usize {
        self.review.as_ref().map_or(0, |r| r.changes.len())
    }

    pub fn go(&mut self, change: usize) {
        if change >= self.count() {
            return;
        }
        self.leave_pane();
        self.close_wandered_pages();
        self.at = change;
        self.came = Instant::now();
        self.zoom = Zoom::default();
    }

    fn close_wandered_pages(&mut self) {
        let page = What::Page(self.at);
        for half in &mut self.halves {
            if let (Some(slot), Some(Ok(pages))) = (half.slots.get(&page), &half.pages)
                && pages.has_left_home(*slot)
            {
                half.close(&page);
            }
        }
    }

    pub fn step(&mut self, by: isize) {
        if let Some(to) = self.at.checked_add_signed(by) {
            self.go(to);
        }
    }

    pub fn view_of(&self, change: usize, side: Side) -> Option<&View> {
        self.review.as_ref()?.changes.get(change)?.sides[side as usize].as_ref()
    }

    /// The keyboard goes back to Twofold.
    pub fn leave_pane(&mut self) {
        self.focus = None;
        self.queue.clear();
        for half in &self.halves {
            half.desk.release_keys();
        }
    }

    /// True when a key or a click in one pane also goes to the other.
    pub fn on_both(&self) -> bool {
        let program = |side| matches!(self.view_of(self.at, side), Some(View { shows: Shows::Program(_), .. }));
        self.both.unwrap_or_else(|| Side::BOTH.into_iter().all(program))
    }

    pub fn sides_for(&self, side: Side) -> Vec<Side> {
        if self.on_both() { vec![side, side.other()] } else { vec![side] }
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.toast = Some((text.into(), Instant::now()));
    }

    pub fn toast(&self) -> Option<(&str, f32)> {
        let (text, since) = self.toast.as_ref()?;
        let left = TOAST.checked_sub(since.elapsed())?.as_secs_f32();
        Some((text, (left / 0.2).min(1.0)))
    }

    pub fn set_boxes(&mut self, on: bool) {
        self.settings.boxes = on;
        self.settings.save();
        for half in &mut self.halves {
            if let Some(Ok(pages)) = &mut half.pages {
                pages.show_boxes(on);
            }
        }
    }

    /// Goes back (-1) or forward (1) in the pages of these sides.
    pub fn turn_page(&mut self, sides: &[Side], by: i32) {
        for side in sides {
            let half = &mut self.halves[*side as usize];
            if let (Some(placed), Some(Ok(pages))) = (half.shown, &mut half.pages) {
                pages.turn(placed.slot, by);
            }
        }
    }

    /// Starts the pages and programs of this change again, and reads its pictures again.
    pub fn reload(&mut self) {
        for side in Side::BOTH {
            let what = self.view_of(self.at, side).and_then(|v| what(self.at, v));
            if let Some(what) = what {
                self.halves[side as usize].close(&what);
            }
        }
        self.pictures.forget();
        self.found.remove(&self.at);
        self.go(self.at);
    }

    fn close_all(&mut self) {
        for half in &mut self.halves {
            for what in std::mem::take(&mut half.used) {
                half.close(&what);
            }
        }
        self.server = None;
    }

    fn server_trouble(&mut self) -> Option<String> {
        let (server, _) = self.server.as_mut()?;
        match server {
            Err(e) => Some(e.clone()),
            Ok(server) => server.ended().filter(|end| !end.success()).map(|_| server.last_words()),
        }
    }

    /// Stops everything that runs in the panes.
    pub fn end(&mut self) {
        self.close_all();
        for half in &mut self.halves {
            half.pages = None;
        }
    }

    fn style(&self, side: Side) -> Style {
        let t = self.applied.unwrap_or(Theme::MAIN);
        let hex = |c: Color32| format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b());
        let color = side_color(&t, side);
        Style { show: self.settings.boxes, color: hex(color), ink: hex(t.on_accent(color)) }
    }

    /// Starts what this side of a change shows. Does nothing when it runs already.
    pub fn start(&mut self, ctx: &egui::Context, change: usize, side: Side) -> Option<u32> {
        let style = self.style(side);
        let item = self.review.as_ref()?.changes.get(change)?;
        let view = item.sides[side as usize].as_ref()?;
        let what = what(change, view)?;
        let half = &mut self.halves[side as usize];
        half.used.retain(|w| *w != what);
        half.used.push(what.clone());
        if let Some(slot) = half.slots.get(&what) {
            return Some(*slot);
        }
        let slot = self.next_slot;
        self.next_slot += 1;
        half.slots.insert(what, slot);
        let place = place(view, item.width.or(self.settings.width), half.body);
        half.desk.resize(slot, place.size, scale(ctx, &place), place.page.map_or(1.0, PageView::zoom));
        match &view.shows {
            Shows::Page(page) => {
                let pages = half.pages.get_or_insert_with(|| {
                    let (ctx, forget) = (ctx.clone(), self.is_check);
                    Pages::start(side, &half.desk, forget, Arc::new(move || ctx.request_repaint()))
                });
                if let Ok(pages) = pages {
                    pages.server_due = self.server.as_ref().map(|(_, due)| *due);
                    pages.open(slot, page, &view.marks, &item.title, &style, place.page);
                }
            }
            Shows::Program(program) => {
                let started = half.desk.open(slot).and_then(|display| Program::start(program, &display));
                half.programs.insert(slot, started);
            }
            Shows::Picture(_) => {}
        }
        half.close_old();
        Some(slot)
    }

    /// Puts the window of this change on the screen. Returns nothing for pictures and empty sides.
    pub fn place(&mut self, ctx: &egui::Context, side: Side, body: Rect) -> Option<Placed> {
        let slot = self.start(ctx, self.at, side);
        let half = &mut self.halves[side as usize];
        half.body = body;
        half.desk.show(slot);
        let item = &self.review.as_ref()?.changes[self.at];
        let place = place(item.sides[side as usize].as_ref()?, item.width.or(self.settings.width), body);
        let slot = slot?;
        half.desk.resize(slot, place.size, scale(ctx, &place), place.page.map_or(1.0, PageView::zoom));
        if let Some(Ok(pages)) = &mut half.pages {
            pages.view(slot, place.page);
        }
        half.shown = Some(Placed { slot, rect: place.rect, size: place.size });
        half.shown
    }

    pub fn status(&mut self, ctx: &egui::Context, side: Side) -> Status {
        let trouble = self.server_trouble();
        let Some(view) = self.review.as_ref().and_then(|r| r.changes[self.at].sides[side as usize].as_ref()) else {
            return Status::Absent;
        };
        let half = &mut self.halves[side as usize];
        let slot = what(self.at, view).and_then(|w| half.slots.get(&w)).copied();
        match (&view.shows, slot) {
            (Shows::Picture(file), _) => match self.pictures.get(ctx, file) {
                Picture::Loading => Status::Loading,
                Picture::Ready(_) => Status::Ready,
                Picture::Failed(e) => Status::Broken(format!("This picture does not open: {e}")),
            },
            (_, None) => Status::Loading,
            (Shows::Program(_), Some(slot)) => match half.programs.get_mut(&slot) {
                Some(Err(e)) => Status::Broken(e.clone()),
                Some(Ok(program)) => match program.ended() {
                    Some(_) if !half.desk.has_window(slot) => {
                        let words = program.last_words();
                        let words = if words.is_empty() { "It ended without a window.".into() } else { words };
                        Status::Broken(format!("The program ended. Press R to run it again.\n\n{words}"))
                    }
                    _ if half.desk.has_window(slot) => Status::Ready,
                    _ => Status::Loading,
                },
                None => Status::Loading,
            },
            (Shows::Page(_), Some(slot)) => match &half.pages {
                Some(Err(e)) => Status::Broken(e.clone()),
                Some(Ok(pages)) => match (page_status(pages, slot, view, half.desk.has_window(slot)), trouble) {
                    (Status::Broken(e), Some(words)) => {
                        Status::Broken(format!("{e}\n\nThe \"serve\" command of the review failed.\n{words}"))
                    }
                    (status, _) => status,
                },
                None => Status::Loading,
            },
        }
    }

    /// Both sides show their change and nothing is on its way.
    pub fn is_settled(&mut self, ctx: &egui::Context) -> bool {
        let quiet = Side::BOTH.into_iter().all(|side| {
            let status = self.status(ctx, side);
            let half = &self.halves[side as usize];
            let quiet = half.shown.is_none_or(|p| half.desk.quiet(p.slot).is_some_and(|q| q >= QUIET));
            !matches!(status, Status::Loading | Status::Playing)
                && (quiet || matches!(status, Status::Broken(_) | Status::Absent))
        });
        quiet && self.comparing.is_none() && (self.found.contains_key(&self.at) || self.unmarked_pictures().is_none())
    }

    fn unmarked_pictures(&self) -> Option<[PathBuf; 2]> {
        let [Some(before), Some(after)] = Side::BOTH.map(|side| self.view_of(self.at, side)) else { return None };
        match (&before.shows, &after.shows) {
            (Shows::Picture(a), Shows::Picture(b)) if before.marks.is_empty() && after.marks.is_empty() => {
                Some([a.clone(), b.clone()])
            }
            _ => None,
        }
    }

    /// Marks what differs between two pictures when the review does not say it.
    fn compare(&mut self, ctx: &egui::Context) {
        if let Some((change, receive)) = &self.comparing {
            if let Ok(parts) = receive.try_recv() {
                self.found.insert(*change, parts);
                self.comparing = None;
            }
            return;
        }
        if self.found.contains_key(&self.at) {
            return;
        }
        let Some([before, after]) = self.unmarked_pictures() else { return };
        let (send, receive) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            // The pane says what is wrong with a picture that does not open.
            let _ = send.send(pictures::compare(&before, &after).unwrap_or_default());
            ctx.request_repaint();
        });
        self.comparing = Some((self.at, receive));
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let server_failed = self.server_trouble().is_some();
        for side in Side::BOTH {
            let half = &mut self.halves[side as usize];
            if let Some(text) = half.desk.take_copied() {
                ctx.copy_text(text);
            }
            let Some(Ok(pages)) = &mut half.pages else { continue };
            if server_failed {
                pages.server_due = None;
            }
            let events = pages.poll();
            if let Some(e) = pages.failed.take() {
                half.pages = Some(Err(e));
                continue;
            }
            let shown = half.shown.map(|p| p.slot);
            for event in events {
                match event {
                    Event::Scroll { slot, at, place } => {
                        let other = &mut self.halves[side.other() as usize];
                        if let (true, Some(to), Some(Ok(pages))) =
                            (self.settings.scroll_together, other.shown, &mut other.pages)
                            && shown == Some(slot)
                        {
                            pages.scroll(to.slot, at, &place);
                        }
                    }
                    // With "Act on both" the other page gets the same key.
                    Event::Key { slot, key } if shown == Some(slot) && self.focus == Some(side) => {
                        self.page_key = egui::Key::from_name(&key);
                    }
                    Event::Key { .. } => {}
                }
            }
        }
    }

    /// Loads the next page, so the step to it takes no time. Programs start only when you come to them.
    fn preload(&mut self, ctx: &egui::Context) {
        let next = self.at + 1;
        if next >= self.count() {
            return;
        }
        if let Some(left) = PRELOAD.checked_sub(self.came.elapsed()) {
            ctx.request_repaint_after(left);
            return;
        }
        for side in Side::BOTH {
            let view = self.view_of(next, side).map(|v| v.shows.clone());
            let has = self.halves[side as usize].slots.contains_key(&What::Page(next));
            match view {
                // The steps of a change wait for the person: they click, and what they open can close again.
                Some(Shows::Page(page)) if !has && page.steps.as_array().is_none_or(Vec::is_empty) => {
                    self.start(ctx, next, side);
                    // The page on the screen stays the most recent one.
                    self.start(ctx, self.at, side);
                }
                Some(Shows::Picture(file)) => {
                    self.pictures.get(ctx, &file);
                }
                _ => {}
            }
        }
    }

    fn palette(&self, ctx: &egui::Context) -> Palette {
        match self.settings.theme {
            Choice::Fixed(palette) => palette,
            Choice::System => self.system_palette.unwrap_or(match ctx.system_theme() {
                Some(egui::Theme::Light) => Palette::RosePineDawn,
                _ => Palette::RosePine,
            }),
        }
    }

    /// One frame. It runs in the window and also without one, for the pictures of `--check`.
    pub fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let t = self.palette(&ctx).theme();
        if self.applied != Some(t) {
            let visuals = t.visuals();
            ctx.set_visuals_of(egui::Theme::Dark, visuals.clone());
            ctx.set_visuals_of(egui::Theme::Light, visuals);
            self.applied = Some(t);
        }
        let title = self.review.as_ref().map_or("Twofold".into(), |r| r.title.clone());
        theme::window::title_bar(ui, &t, &title);
        if self.title != title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        self.poll(&ctx);
        self.compare(&ctx);
        if !self.bug.is_open() {
            self.keys(&ctx);
        }
        self.dropped(&ctx);
        egui::Frame::NONE.fill(t.base).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            views::show(ui, &t, self);
        });
        self.bug.show(&ctx, &t);
        self.hold_mouse(&ctx);
        if self.review.is_some() {
            self.preload(&ctx);
        }
        if self.toast().is_some() {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
    }

    fn dropped(&mut self, ctx: &egui::Context) {
        let files: Vec<String> =
            ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().display().to_string()).collect());
        match &files[..] {
            [] => {}
            [one] => self.open_file(std::path::Path::new(one)),
            [before, after, ..] => match Review::of_two(before, after, false) {
                Ok(review) => self.open(review, 0),
                Err(e) => self.error = Some(e),
            },
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.take_input(ctx, raw);
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.frame(ui);
    }

    fn on_exit(&mut self, _: Option<&glow::Context>) {
        self.end();
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
}

impl Half {
    fn close(&mut self, what: &What) {
        self.used.retain(|w| w != what);
        let Some(slot) = self.slots.remove(what) else { return };
        if let Some(Ok(pages)) = &mut self.pages {
            pages.close(slot);
        }
        self.programs.remove(&slot);
        self.desk.close(slot);
        if self.shown.is_some_and(|p| p.slot == slot) {
            self.shown = None;
        }
    }

    fn close_old(&mut self) {
        for (is_page, most) in [(true, LIVE_PAGES), (false, LIVE_PROGRAMS)] {
            let kind: Vec<What> = self.used.iter().filter(|w| matches!(w, What::Page(_)) == is_page).cloned().collect();
            for what in &kind[..kind.len().saturating_sub(most)] {
                self.close(what);
            }
        }
    }
}

pub fn side_color(t: &Theme, side: Side) -> Color32 {
    match side {
        Side::Before => t.rose,
        Side::After => t.foam,
    }
}

fn what(change: usize, view: &View) -> Option<What> {
    match &view.shows {
        Shows::Page(_) => Some(What::Page(change)),
        Shows::Program(program) => Some(What::Program(program.clone())),
        Shows::Picture(_) => None,
    }
}

struct Place {
    rect: Rect,
    size: (i32, i32),
    page: Option<PageView>,
}

/// The place of a window in the room of its pane.
fn place(view: &View, width: Option<i32>, body: Rect) -> Place {
    let room = (body.width().max(50.0), body.height().max(50.0));
    let whole = |rect: Rect| (rect.width().round() as i32, rect.height().round() as i32);
    match &view.shows {
        Shows::Program(program) => {
            let marked = view.marks.iter().any(|m| matches!(m, Mark::Area { .. }));
            let Some(size) = program.size.or(marked.then_some(PROGRAM_SIZE)) else {
                return Place { rect: body, size: whole(body), page: None };
            };
            let zoom = (room.0 / size.0 as f32).min(room.1 / size.1 as f32).min(1.0);
            let rect = Rect::from_center_size(body.center(), vec2(size.0 as f32, size.1 as f32) * zoom);
            Place { rect, size, page: None }
        }
        _ => {
            let narrow = width.map_or(room.0, |w| room.0.min(w as f32));
            let rect = Rect::from_center_size(body.center(), vec2(narrow, room.1));
            let size = whole(rect);
            Place { rect, size, page: width.map(|width| PageView { width, room: size }) }
        }
    }
}

/// How many real pixels one unit of the app gets.
fn scale(ctx: &egui::Context, place: &Place) -> f64 {
    let zoom = place.rect.width() / place.size.0 as f32;
    f64::from(ctx.pixels_per_point() * zoom).max(1.0)
}

fn page_status(pages: &Pages, slot: u32, view: &View, has_window: bool) -> Status {
    let Some(page) = pages.get(slot) else { return Status::Loading };
    if let Some(e) = &page.error {
        let hint = if e.contains("CONNECTION_REFUSED") {
            "Nothing answers at this address. Does its server run?"
        } else {
            "The page did not load."
        };
        return Status::Broken(format!("{hint}\n\n{e}"));
    }
    if !page.ready || !has_window {
        return if page.painted && has_window { Status::Playing } else { Status::Loading };
    }
    if let Some(css) = &page.missing {
        return Status::Doubt(format!("A step found no {css}"));
    }
    let css = view.marks.iter().filter_map(|m| match m {
        Mark::Css { css, .. } => Some(css),
        Mark::Area { .. } => None,
    });
    match css.zip(&page.found).find(|(_, n)| **n <= 0) {
        Some((css, -1)) => Status::Doubt(format!("Not a valid selector: {css}")),
        Some((css, _)) => Status::Doubt(format!("Not found: {css}")),
        None => Status::Ready,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(json: serde_json::Value) -> View {
        let file =
            std::env::temp_dir().join(format!("twofold-test-{}-{}.json", std::process::id(), json.to_string().len()));
        std::fs::write(&file, serde_json::json!({ "items": [{ "before": json, "after": false }] }).to_string())
            .unwrap();
        let review = Review::load(&file);
        let _ = std::fs::remove_file(file);
        review.unwrap().changes.remove(0).sides[0].take().unwrap()
    }

    #[test]
    fn a_window_fits_in_its_pane() {
        let body = Rect::from_min_size(pos2(10.0, 50.0), vec2(800.0, 700.0));
        let page = view("http://localhost/".into());
        let wide = place(&page, Some(1280), body);
        assert_eq!((wide.rect, wide.size, wide.page.unwrap().width), (body, (800, 700), 1280));
        let phone = place(&page, Some(390), body);
        assert_eq!((phone.rect.center().x, phone.size), (410.0, (390, 700)));

        let game = view(serde_json::json!({ "run": "game", "region": [0, 0, 10, 10] }));
        let game = place(&game, Some(1280), body);
        assert_eq!((game.rect.size(), game.size), (vec2(800.0, 500.0), PROGRAM_SIZE));
        let placed = Placed { slot: 1, rect: game.rect, size: game.size };
        assert_eq!(placed.to_app(game.rect.max), (1280.0, 800.0));
    }
}
