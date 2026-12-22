use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align2, ColorImage, CornerRadius, CursorIcon, Frame, Id, Key, Margin, Modifiers, Order, Rect, Sense, Stroke,
    StrokeKind, Ui, ViewportCommand, pos2, vec2,
};

use crate::actions;
use crate::cache;
use crate::format;
use crate::mounts::{self, Mount};
use crate::scan::{self, Scan};
use crate::settings::Settings;
use crate::sunburst::{self, Seg};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{self, Choice, Palette, Theme, W};
use crate::tree::{self, Tree};
use crate::views;

#[derive(Default)]
pub struct Options {
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    pub path: Option<PathBuf>,
    pub focus: Option<String>,
    pub select: Option<String>,
    pub confirm: bool,
    pub theme_menu: bool,
    pub disks: bool,
    pub demo: bool,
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
                "--focus" => o.focus = Some(value()?),
                "--select" => o.select = Some(value()?),
                "--confirm" => o.confirm = true,
                "--theme-menu" => o.theme_menu = true,
                "--disks" => o.disks = true,
                "--demo" => o.demo = true,
                s if s.starts_with('-') => return Err(format!("unknown argument {a}")),
                _ => o.path = Some(PathBuf::from(a)),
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

struct Shot {
    path: PathBuf,
    frames: usize,
    requested: bool,
    image: Arc<Mutex<Option<Arc<ColorImage>>>>,
    started: Instant,
}

/// A finished scan and where the user looks in it.
pub struct View {
    pub tree: Tree,
    pub focus: tree::Id,
    pub selected: Option<tree::Id>,
    /// What the pointer is over: `hover` is this frame, `hover_prev` the last one, which the views paint.
    pub hover: Option<tree::Id>,
    pub hover_prev: Option<tree::Id>,
    pub segs: Vec<Seg>,
    segs_for: Option<(tree::Id, u64)>,
    version: u64,
    pub zoomed_at: Instant,
    pub scanned_in: f64,
    /// Set while the view shows a saved scan: when that scan finished, in seconds since the epoch.
    pub saved_at: Option<u64>,
    pub scroll_to_selected: bool,
    pub list_offset: f32,
}

impl View {
    fn new(tree: Tree, scanned_in: f64) -> View {
        View {
            tree,
            focus: tree::ROOT,
            selected: None,
            hover: None,
            hover_prev: None,
            segs: Vec::new(),
            segs_for: None,
            version: 0,
            zoomed_at: Instant::now(),
            scanned_in,
            saved_at: None,
            scroll_to_selected: false,
            list_offset: 0.0,
        }
    }

    pub fn segs(&mut self) -> &[Seg] {
        let key = (self.focus, self.version);
        if self.segs_for != Some(key) {
            self.segs = sunburst::layout(&self.tree, self.focus);
            self.segs_for = Some(key);
        }
        &self.segs
    }

    pub fn set_focus(&mut self, id: tree::Id) {
        if id != self.focus && self.tree.get(id).is_dir() {
            self.focus = id;
            self.selected = None;
            self.zoomed_at = Instant::now();
        }
    }

    pub fn up(&mut self) {
        if self.focus != tree::ROOT {
            let from = self.focus;
            self.set_focus(self.tree.get(from).parent);
            self.selected = Some(from);
            self.scroll_to_selected = true;
        }
    }

    /// The selected item, or the focused folder when nothing is selected.
    pub fn subject(&self) -> tree::Id {
        self.selected.unwrap_or(self.focus)
    }

    fn remove(&mut self, id: tree::Id) {
        self.tree.detach(id);
        if self.tree.is_under(self.focus, id) {
            self.focus = self.tree.get(id).parent;
        }
        self.selected = None;
        self.version += 1;
    }

    fn move_selection(&mut self, step: isize) {
        let kids = self.tree.children(self.focus);
        if kids.is_empty() {
            return;
        }
        let cur = self.selected.and_then(|s| kids.iter().position(|&k| k == s));
        let next = match cur {
            None if step < 0 => kids.len() - 1,
            None => 0,
            Some(i) => (i as isize).saturating_add(step).clamp(0, kids.len() as isize - 1) as usize,
        };
        self.selected = Some(kids[next]);
        self.scroll_to_selected = true;
    }
}

pub enum Screen {
    Disks,
    Scanning(Scan),
    Result,
}

pub struct App {
    pub screen: Screen,
    pub view: Option<View>,
    /// A new scan of the shown folder. The view stays usable and swaps when it ends.
    pub background: Option<Scan>,
    pub mounts: Vec<Mount>,
    pub path_input: String,
    pub focus_path_input: bool,
    pub host: String,
    pub settings: Settings,
    pub demo: bool,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    pub theme_menu: bool,
    pub bug: soroi_desktop_report::BugDialog,
    pub theme_button: Rect,
    pub confirm: Option<tree::Id>,
    toast: Option<Toast>,
    shot: Option<Shot>,
    /// `--focus` and `--select`, or the place to come back to after a rescan.
    pending: (Option<String>, Option<String>),
    /// Paths below the root that went to the trash while a background scan ran.
    trashed: Vec<String>,
    /// The disk that holds the shown folder, for the free space in the top bar.
    pub disk: Option<Mount>,
    disk_for: PathBuf,
    disk_at: Instant,
}

/// How often the top bar reads the free space again. Other programs fill and free the disk meanwhile.
const DISK_EVERY: Duration = Duration::from_secs(5);

pub const PATH_ID: &str = "headroom-path";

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
        let mounts = if opts.demo { crate::demo::mounts() } else { mounts::list() };
        let mut app = App {
            screen: Screen::Disks,
            view: None,
            background: None,
            mounts,
            path_input: String::new(),
            focus_path_input: false,
            host: if opts.demo { crate::demo::HOST.to_string() } else { hostname() },
            settings,
            demo: opts.demo,
            system_palette: theme::detect_system(),
            applied: None,
            theme_menu: opts.theme_menu,
            bug: Default::default(),
            theme_button: Rect::NOTHING,
            confirm: None,
            toast: None,
            shot,
            pending: (opts.focus, opts.select),
            trashed: Vec::new(),
            disk: None,
            disk_for: PathBuf::new(),
            disk_at: Instant::now(),
        };
        if opts.demo && !opts.disks {
            app.show_tree(crate::demo::tree(), 3.4, None);
        } else if let Some(p) = opts.path {
            app.scan(&cc.egui_ctx, p);
        } else if !opts.disks && !opts.demo {
            let disk = mounts::default_disk(&app.mounts);
            app.scan(&cc.egui_ctx, disk);
        }
        if opts.confirm
            && let Some(v) = &app.view
        {
            app.confirm = Some(v.subject());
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

    /// Shows the folder at once when it was scanned before, and scans it again behind the view.
    /// A folder with no saved scan gets the progress screen.
    pub fn scan(&mut self, ctx: &egui::Context, path: PathBuf) {
        let path = std::fs::canonicalize(&path).unwrap_or(path);
        if self.demo {
            self.show_tree(crate::demo::tree(), 3.4, None);
            return;
        }
        self.theme_menu = false;
        let save = self.shot.is_none();
        if let Screen::Scanning(s) = &self.screen {
            s.cancel();
        }
        let shown = self.view.as_ref().is_some_and(|v| v.tree.root_path == path);
        if !shown
            && let Some(saved) = cache::load(&path)
        {
            self.show_tree(saved.tree, saved.took, Some(saved.at));
        }
        let shown = self.view.as_ref().is_some_and(|v| v.tree.root_path == path);
        let scan = scan::start(path, ctx.clone(), save);
        if shown {
            self.background = Some(scan);
            self.screen = Screen::Result;
        } else {
            self.background = None;
            self.screen = Screen::Scanning(scan);
        }
    }

    /// Scans the same folder again and comes back to the same place.
    pub fn rescan(&mut self, ctx: &egui::Context) {
        let Some(v) = &self.view else { return };
        if self.background.is_some() {
            return;
        }
        let path = v.tree.root_path.clone();
        self.scan(ctx, path);
    }

    /// Ctrl R: reads the disk list again, and scans the shown folder again on the result screen.
    pub fn refresh(&mut self, ctx: &egui::Context) {
        if !self.demo {
            self.mounts = mounts::list();
        }
        self.disk_for = PathBuf::new();
        if matches!(self.screen, Screen::Result) {
            self.rescan(ctx);
        }
    }

    /// The folder the screen is about. The start screen shows the default disk until a scan exists.
    fn shown_path(&self) -> PathBuf {
        match (&self.screen, &self.view) {
            (Screen::Scanning(s), _) => s.path.clone(),
            (_, Some(v)) => v.tree.root_path.clone(),
            _ => mounts::default_disk(&self.mounts),
        }
    }

    fn watch_disk(&mut self, ctx: &egui::Context) {
        ctx.request_repaint_after(DISK_EVERY);
        let path = self.shown_path();
        let moved = path != self.disk_for;
        if !moved && self.disk_at.elapsed() < DISK_EVERY {
            return;
        }
        if moved {
            self.disk = mounts::holding(&self.mounts, &path).cloned();
            self.disk_for = path;
        }
        self.disk_at = Instant::now();
        if !self.demo
            && let Some(d) = &mut self.disk
            && let Some((total, free)) = mounts::statvfs(&d.path)
        {
            d.total = total;
            d.free = free;
        }
    }

    pub fn open_disks(&mut self) {
        if let Screen::Scanning(s) = &self.screen {
            s.cancel();
        }
        if !self.demo {
            self.mounts = mounts::list();
        }
        self.screen = Screen::Disks;
    }

    /// Shows a scan. A new scan of the shown folder keeps the place the user looks at.
    fn show_tree(&mut self, tree: Tree, secs: f64, saved_at: Option<u64>) {
        let mut v = View::new(tree, secs);
        v.saved_at = saved_at;
        if let Some(old) = &self.view
            && old.tree.root_path == v.tree.root_path
        {
            self.pending = (Some(old.tree.rel(old.focus)), old.selected.map(|s| old.tree.rel(s)));
            v.zoomed_at = old.zoomed_at;
        }
        let (focus, select) = std::mem::take(&mut self.pending);
        if let Some(id) = focus.and_then(|f| v.tree.find(&f)) {
            let at = v.zoomed_at;
            v.set_focus(id);
            v.zoomed_at = at;
        }
        if let Some(id) = select.and_then(|s| v.tree.find(&s)) {
            v.selected = Some(id);
            v.scroll_to_selected = true;
        }
        self.view = Some(v);
        self.screen = Screen::Result;
    }

    pub fn scanning(&self) -> bool {
        matches!(self.screen, Screen::Scanning(_))
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(bg) = &self.background {
            ctx.request_repaint_after(Duration::from_millis(250));
            if let Ok(out) = bg.rx.try_recv() {
                let secs = bg.started.elapsed().as_secs_f64();
                self.background = None;
                match out {
                    Ok(mut tree) => {
                        for rel in std::mem::take(&mut self.trashed) {
                            if let Some(id) = tree.find(&rel) {
                                tree.detach(id);
                            }
                        }
                        self.show_tree(tree, secs, None);
                    }
                    Err(e) => self.toast(false, "Scan failed", &e),
                }
            }
        }
        let Screen::Scanning(s) = &self.screen else { return };
        ctx.request_repaint_after(Duration::from_millis(100));
        let Ok(out) = s.rx.try_recv() else { return };
        let secs = s.started.elapsed().as_secs_f64();
        match out {
            Ok(tree) => self.show_tree(tree, secs, None),
            Err(e) => {
                self.toast(false, "Scan failed", &e);
                self.screen = if self.view.is_some() { Screen::Result } else { Screen::Disks };
            }
        }
    }

    fn keys(&mut self, ctx: &egui::Context) {
        if self.bug.is_open() {
            return;
        }
        if self.confirm.is_some() {
            return;
        }
        let press = |k: Key, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        let typing = ctx.memory(|m| m.focused().is_some());
        if typing {
            if press(Key::Escape, Modifiers::NONE) {
                ctx.memory_mut(|m| m.surrender_focus(Id::unique(PATH_ID)));
            }
            return;
        }
        if press(Key::Escape, Modifiers::NONE) && self.theme_menu {
            self.theme_menu = false;
            return;
        }
        if !self.scanning() && (press(Key::F5, Modifiers::NONE) || press(Key::R, Modifiers::COMMAND)) {
            self.refresh(ctx);
            return;
        }
        match &self.screen {
            Screen::Scanning(_) => {
                if press(Key::Escape, Modifiers::NONE) {
                    self.open_disks();
                    if self.view.is_some() {
                        self.screen = Screen::Result;
                    }
                }
            }
            Screen::Disks => {
                if press(Key::Slash, Modifiers::NONE) || press(Key::L, Modifiers::COMMAND) {
                    self.focus_path_input = true;
                }
                if press(Key::Escape, Modifiers::NONE) && self.view.is_some() {
                    self.screen = Screen::Result;
                }
            }
            Screen::Result => self.result_keys(ctx),
        }
    }

    fn result_keys(&mut self, ctx: &egui::Context) {
        let press = |k: Key, m: Modifiers| ctx.input_mut(|i| i.consume_key(m, k));
        if press(Key::D, Modifiers::COMMAND) {
            self.open_disks();
            return;
        }
        let Some(v) = &mut self.view else { return };
        if press(Key::Backspace, Modifiers::NONE) || press(Key::ArrowLeft, Modifiers::ALT) {
            v.up();
        }
        if press(Key::Escape, Modifiers::NONE) {
            if v.selected.is_some() {
                v.selected = None;
            } else {
                v.up();
            }
        }
        if press(Key::Enter, Modifiers::NONE)
            && let Some(s) = v.selected
        {
            v.set_focus(s);
        }
        for (k, step) in [(Key::ArrowDown, 1), (Key::ArrowUp, -1), (Key::Home, isize::MIN / 2), (Key::End, isize::MAX / 2)] {
            if press(k, Modifiers::NONE) {
                v.move_selection(step);
            }
        }
        if press(Key::O, Modifiers::COMMAND) {
            self.reveal();
        }
        if press(Key::C, Modifiers::COMMAND) || ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))) {
            self.copy_path(ctx);
        }
        if press(Key::Delete, Modifiers::NONE) {
            self.ask_trash();
        }
    }

    pub fn reveal(&mut self) {
        let Some(v) = &self.view else { return };
        if self.shot.is_some() || self.demo {
            return;
        }
        let path = v.tree.path(v.subject());
        if let Err(e) = actions::reveal(&path) {
            self.toast(false, "Cannot open the file manager", &e);
        }
    }

    pub fn copy_path(&mut self, ctx: &egui::Context) {
        let Some(v) = &self.view else { return };
        let path = v.tree.path(v.subject()).to_string_lossy().into_owned();
        ctx.copy_text(path.clone());
        self.toast(true, "Copied", &path);
    }

    /// The scanned folder cannot go to the trash: the scan would show nothing. Merged entries
    /// of a saved scan and other filesystems have no one path to trash.
    pub fn ask_trash(&mut self) {
        if let Some(v) = &self.view
            && v.subject() != tree::ROOT
            && !matches!(v.tree.get(v.subject()).kind, tree::Kind::Rest | tree::Kind::Mount)
        {
            self.confirm = Some(v.subject());
        }
    }

    fn trash(&mut self, id: tree::Id) {
        let shot = self.shot.is_some();
        let demo = self.demo;
        let Some(v) = &mut self.view else { return };
        let path = v.tree.path(id);
        let node = v.tree.get(id);
        let detail = format!("{} · {}", v.tree.name(id), format::size(node.size));
        if !demo
            && !shot
            && let Err(e) = actions::trash(&path)
        {
            self.toast(false, "Cannot move it to the trash", &e);
            return;
        }
        let rel = v.tree.rel(id);
        v.remove(id);
        if !demo && !shot {
            // A running scan may have read the item before it left. Its result drops it again.
            if self.background.is_some() {
                self.trashed.push(rel);
            }
            let bytes = cache::encode(&v.tree, v.scanned_in);
            let root = v.tree.root_path.clone();
            std::thread::spawn(move || cache::write(&root, &bytes));
        }
        self.toast(true, "Moved to the trash", &detail);
    }

    pub fn change(&mut self, f: impl FnOnce(&mut Settings)) {
        f(&mut self.settings);
        self.settings.save();
    }

    pub fn toast(&mut self, ok: bool, title: &str, detail: &str) {
        self.toast = Some(Toast { ok, title: title.into(), detail: detail.into(), at: Instant::now() });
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
        let Some(id) = self.confirm else { return };
        let Some(v) = &self.view else {
            self.confirm = None;
            return;
        };
        let node = v.tree.get(id);
        let what = if node.is_dir() { "folder" } else { "file" };
        let title = format!("Move this {what} to the trash?");
        let path = format::tilde(&v.tree.path(id));
        let mut facts = vec![format::size(node.size)];
        if node.is_dir() {
            facts.push(format::count(node.files.into(), "file", "files"));
        }
        let body = "You can restore it from the trash. The space comes back when you empty the trash.";
        let mut run = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
        let mut cancel = false;
        let modal = egui::Modal::new(Id::unique("confirm"))
            .backdrop_color(t.shade(110))
            .frame(parts::float_frame(t).fill(t.surface).corner_radius(12).inner_margin(Margin::same(20)).shadow(t.shadow()))
            .show(ctx, |ui| {
                ui.set_width(theme::layout::dialog_width(ctx, 460.0));
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.label(egui::RichText::new(title).font(theme::font(W::SemiBold, 16.0)).color(t.text));
                ui.label(egui::RichText::new(body).font(theme::font(W::Regular, 13.0)).color(t.subtle));
                ui.add_space(4.0);
                views::code_line(ui, t, &path, &facts.join(" · "));
                ui.add_space(12.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if parts::button(ui, t, "Move to trash", Btn::Danger, Some(Icon::Trash), Some("Enter")).clicked() {
                        run = true;
                    }
                    if parts::button(ui, t, "Cancel", Btn::Ghost, None, Some("Esc")).clicked() {
                        cancel = true;
                    }
                });
            });
        if modal.should_close() {
            cancel = true;
        }
        if run {
            self.confirm = None;
            self.trash(id);
        } else if cancel {
            self.confirm = None;
        }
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
        let lift = 8.0 * (1.0 - enter);
        egui::Area::new(Id::unique("toast"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0 + lift))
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
                        let detail = egui::RichText::new(&toast.detail).font(theme::font(W::Medium, 12.0)).color(t.subtle);
                        ui.add(egui::Label::new(detail).truncate());
                    });
                });
            });
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        let ready = !self.scanning();
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        ctx.send_viewport_cmd(ViewportCommand::RequestPaintWhileHidden);
        if ready {
            shot.frames += 1;
        }
        // The zoom sweep runs for a third of a second. Wait it out.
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
        } else if shot.started.elapsed() > Duration::from_secs(300) {
            eprintln!("screenshot timed out");
            ctx.send_viewport_cmd(ViewportCommand::Close);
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
        crate::theme::window::title_bar(ui, &t, "Headroom");
        self.poll(&ctx);
        self.keys(&ctx);
        self.watch_disk(&ctx);
        if let Some(v) = &mut self.view {
            v.hover_prev = v.hover.take();
        }

        Frame::NONE.fill(t.base).inner_margin(theme::layout::page_margin(ui)).show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            match self.screen {
                Screen::Disks => views::disks::show(ui, &t, self),
                Screen::Scanning(_) => views::scanning::show(ui, &t, self),
                Screen::Result => views::result::show(ui, &t, self),
            }
        });
        if self.theme_menu {
            self.theme_popup(&ctx, &t);
        }
        self.bug.show(&ctx, &t);
        self.show_confirm(&ctx, &t);
        self.show_toast(&ctx, &t);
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
