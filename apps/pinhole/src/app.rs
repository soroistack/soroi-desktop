use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage, Margin, Rect, Ui, ViewportCommand};

use crate::clip::{self, Copied};
use crate::folder::{self, Folder};
use crate::picture::Loader;
use crate::settings::Settings;
use crate::theme::{self, Choice, Palette, Theme};
use crate::thumbs::Thumbs;
use crate::view::View;
use crate::{overlay, views};

#[derive(Default)]
pub struct Options {
    pub path: Option<PathBuf>,
    pub screenshot: Option<PathBuf>,
    pub theme: Option<Choice>,
    /// Screenshots only: opens the "theme" menu or the "image" menu.
    pub menu: Option<String>,
    /// Screenshots only: shows the details panel.
    pub details: bool,
    /// Screenshots only: starts at this zoom, like 1 for 100 %.
    pub zoom: Option<f32>,
    /// Opens the optimize dialog for these images.
    pub export: Option<Vec<PathBuf>>,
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
                "--menu" => o.menu = Some(value()?),
                "--details" => o.details = true,
                "--export" => {
                    let files: Vec<PathBuf> = it.by_ref().map(PathBuf::from).collect();
                    if files.is_empty() {
                        return Err("--export needs an image".into());
                    }
                    o.path = Some(files[0].clone());
                    o.export = Some(files);
                    break;
                }
                "--zoom" => {
                    o.zoom = Some(
                        value()?
                            .parse()
                            .map_err(|_| "--zoom needs a number like 1")?,
                    )
                }
                s if s.starts_with("--") => return Err(format!("unknown argument {a}")),
                _ => o.path = Some(PathBuf::from(a)),
            }
        }
        Ok(o)
    }
}

pub struct Shot {
    pub path: PathBuf,
    pub frames: usize,
    pub requested: bool,
    pub image: Arc<Mutex<Option<Arc<ColorImage>>>>,
    pub started: Instant,
    pub menu: Option<String>,
    pub zoom: Option<f32>,
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

pub struct App {
    pub settings: Settings,
    pub folder: Folder,
    pub index: usize,
    pub view: View,
    /// The canvas from the last frame. Zoom keys use it.
    pub frame: Option<crate::view::Frame>,
    pub loader: Loader,
    pub thumbs: Thumbs,
    /// Turns per image for this session, so going back keeps them.
    pub turns: HashMap<PathBuf, u8>,
    /// When the shown image appeared. Animations count from here.
    pub shown_at: Instant,
    /// The last slide change while the slideshow runs.
    pub slideshow: Option<Instant>,
    pub fullscreen: bool,
    /// The last pointer move. Fullscreen hides the arrows after a while.
    pub moved_at: Instant,
    /// The grid scrolls to the current image once after it changes.
    pub grid_follow: bool,
    /// The current image's place on the endless filmstrip. Its remainder by the image count is
    /// the index, so going from the last image to the first moves on by one.
    pub strip_slot: i64,
    /// The filmstrip's scroll in pixels. None jumps straight to the current image.
    pub strip_x: Option<f32>,
    /// The user scrolled the filmstrip, so it stops following the current image.
    pub strip_free: bool,
    /// Shows every image of the folder as a grid instead of the one image.
    pub grid: bool,
    /// Grid columns from the last frame. Up and Down move by a row.
    pub grid_cols: usize,
    pub toast: Option<Toast>,
    pub theme_menu: bool,
    pub bug: soroi_desktop_report::BugDialog,
    pub export: Option<crate::export::Dialog>,
    /// Screenshots only: 1 asks for a right click in the image, 2 has pressed the button.
    pub image_menu: u8,
    pub theme_button: Rect,
    pub shot: Option<Shot>,
    copying: Option<Receiver<Result<Copied, String>>>,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    checked: Instant,
    title: String,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        theme::install(&cc.egui_ctx);
        let mut settings = Settings::load();
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        if opts.details {
            settings.details = true;
        }
        let start = opts
            .path
            .clone()
            .or_else(dirs::picture_dir)
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."));
        let shot = opts.screenshot.map(|path| Shot {
            path,
            frames: 0,
            requested: false,
            image: Arc::new(Mutex::new(None)),
            started: Instant::now(),
            menu: opts.menu,
            zoom: opts.zoom,
        });
        let mut app = App {
            settings,
            folder: Folder::read(Path::new("/nonexistent")),
            index: 0,
            view: View::default(),
            frame: None,
            loader: Loader::new(&cc.egui_ctx),
            thumbs: Thumbs::new(&cc.egui_ctx),
            turns: HashMap::new(),
            shown_at: Instant::now(),
            slideshow: None,
            fullscreen: false,
            moved_at: Instant::now(),
            grid_follow: true,
            strip_slot: 0,
            strip_x: None,
            strip_free: false,
            grid: false,
            grid_cols: 1,
            toast: None,
            theme_menu: false,
            bug: Default::default(),
            export: opts.export.map(|files| crate::export::Dialog {
                files: Some(files),
                ..Default::default()
            }),
            image_menu: 0,
            theme_button: Rect::NOTHING,
            shot,
            copying: None,
            system_palette: theme::detect_system(),
            applied: None,
            checked: Instant::now(),
            title: String::new(),
        };
        app.open(&start);
        app
    }

    pub fn current(&self) -> Option<&PathBuf> {
        self.folder.images.get(self.index)
    }

    /// Opens a file with its folder around it, or the first image of a folder.
    pub fn open(&mut self, path: &Path) {
        let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.strip_x = None;
        if path.is_dir() {
            self.folder = Folder::read(&path);
            self.go(0);
            return;
        }
        let dir = path.parent().unwrap_or(Path::new("/"));
        self.folder = Folder::read(dir);
        let i = match self.folder.index_of(&path) {
            Some(i) => i,
            // A file with an odd extension still opens when it is named.
            None if path.is_file() => {
                self.folder.images.insert(0, path.clone());
                0
            }
            None => {
                self.say(&format!("Cannot find {}", path.display()), true);
                0
            }
        };
        self.go(i);
    }

    pub fn go(&mut self, i: usize) {
        if let Some(p) = self.current() {
            self.turns.insert(p.clone(), self.view.turns);
        }
        let i = i.min(self.folder.images.len().saturating_sub(1));
        // Takes the short way round, so the filmstrip goes on from the last image to the first.
        let n = self.folder.images.len() as i64;
        if n > 0 {
            let d = (i as i64 - self.index as i64).rem_euclid(n);
            self.strip_slot += if d > n / 2 { d - n } else { d };
        }
        self.index = i;
        let turns = self
            .current()
            .and_then(|p| self.turns.get(p).copied())
            .unwrap_or(0);
        self.view = View {
            turns,
            ..View::default()
        };
        self.shown_at = Instant::now();
        self.grid_follow = true;
        self.strip_free = false;
        if self.slideshow.is_some() {
            self.slideshow = Some(Instant::now());
        }
    }

    /// Moves `by` images and wraps around at the ends.
    pub fn step(&mut self, by: i64) {
        let n = self.folder.images.len() as i64;
        if n > 0 {
            self.go((self.index as i64 + by).rem_euclid(n) as usize);
        }
    }

    pub fn toggle_slideshow(&mut self) {
        self.slideshow = match self.slideshow {
            Some(_) => None,
            None if self.folder.images.len() > 1 => Some(Instant::now()),
            None => None,
        };
    }

    pub fn toggle_fullscreen(&mut self, ctx: &egui::Context) {
        self.grid = false;
        self.fullscreen = !self.fullscreen;
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.fullscreen));
    }

    pub fn toggle_details(&mut self) {
        self.settings.details = !self.settings.details;
        self.save();
    }

    pub fn toggle_strip(&mut self) {
        self.settings.strip = !self.settings.strip;
        self.strip_x = None;
        self.save();
    }

    pub fn toggle_grid(&mut self) {
        self.grid = !self.grid && !self.folder.images.is_empty();
        self.grid_follow = true;
    }

    pub fn set_slide(&mut self, secs: u32) {
        self.settings.slide = secs;
        self.save();
    }

    pub fn save(&self) {
        if self.shot.is_none() {
            self.settings.save();
        }
    }

    /// Moves the shown image to the trash, then shows the next one.
    pub fn trash(&mut self) {
        let Some(path) = self.current().cloned() else {
            return;
        };
        let name = folder::name(&path);
        match move_to_trash(&path, &name) {
            Ok(()) => {
                self.folder.images.remove(self.index);
                self.loader.forget(&path);
                self.thumbs.forget(&path);
                self.turns.remove(&path);
                let i = self.index;
                self.go(i);
                self.say(&format!("Moved {name} to the trash"), false);
            }
            Err(msg) => self.say(&msg, true),
        }
    }

    /// Puts the image on the clipboard with wl-copy. Without it, copies the path.
    /// Copies the shown image, turned like the view. The work runs on a thread.
    pub fn copy(&mut self, ctx: &egui::Context) {
        let Some(path) = self.current().cloned() else {
            return;
        };
        if self.copying.is_some() {
            return;
        }
        let turns = self.view.turns;
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx2 = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(clip::prepare(&path, turns));
            ctx2.request_repaint();
        });
        self.copying = Some(rx);
        self.say("Copying the image…", false);
    }

    fn copy_done(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.copying else { return };
        let r = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(_) => Err("The copy stopped".to_string()),
        };
        self.copying = None;
        match r {
            Ok(Copied::Done) => self.say("Copied the image", false),
            Ok(Copied::Pixels(img)) => {
                ctx.copy_image(img);
                self.say("Copied the image", false);
            }
            Err(e) => self.say(&format!("Cannot copy the image: {e}"), true),
        }
    }

    pub fn copy_path(&mut self, ctx: &egui::Context) {
        if let Some(p) = self.current() {
            ctx.copy_text(p.display().to_string());
            self.say("Copied the path", false);
        }
    }

    /// Opens the folder in the file manager.
    pub fn show_in_folder(&mut self) {
        let dir = self.folder.dir.clone();
        self.open_folder(&dir);
    }

    pub fn open_folder(&mut self, dir: &Path) {
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        if let Err(e) = std::process::Command::new(opener).arg(dir).spawn() {
            self.say(&format!("Cannot open {}: {e}", dir.display()), true);
        }
    }

    /// Opens the optimize dialog for the shown image.
    pub fn open_export(&mut self) {
        if self.export.is_none() && self.current().is_some() {
            self.export = Some(Default::default());
        }
    }

    pub fn open_url(&mut self, url: &str) {
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        if let Err(e) = std::process::Command::new(opener).arg(url).spawn() {
            self.say(&format!("Cannot open the map: {e}"), true);
        }
    }

    pub fn say(&mut self, text: &str, error: bool) {
        self.toast = Some(Toast {
            text: text.to_string(),
            error,
            at: Instant::now(),
        });
    }

    pub fn palette(&self, ctx: &egui::Context) -> Palette {
        match self.settings.theme {
            Choice::Fixed(p) => p,
            Choice::System => self.system_palette(ctx),
        }
    }

    pub fn system_palette(&self, ctx: &egui::Context) -> Palette {
        self.system_palette.unwrap_or(match ctx.system_theme() {
            Some(egui::Theme::Light) => Palette::RosePineDawn,
            _ => Palette::RosePine,
        })
    }

    pub fn system_detected(&self) -> bool {
        self.system_palette.is_some()
    }

    /// Picks up added, removed and renamed files every two seconds.
    fn refresh(&mut self, ctx: &egui::Context) {
        if self.checked.elapsed() > Duration::from_secs(2) {
            self.checked = Instant::now();
            if self.folder.changed() {
                let current = self.current().cloned();
                let old = self.index;
                let mut f = Folder::read(&self.folder.dir);
                // Keeps a named file with an odd extension in the list.
                if let Some(c) = &current
                    && f.index_of(c).is_none()
                    && c.is_file()
                {
                    f.images.insert(0, c.clone());
                }
                self.folder = f;
                match current.and_then(|c| self.folder.index_of(&c)) {
                    Some(i) => self.index = i,
                    None => self.go(old),
                }
            }
        }
        ctx.request_repaint_after(Duration::from_secs(2));
    }

    /// Loads the shown image first, then its neighbours, so arrow keys feel instant.
    fn preload(&mut self, ctx: &egui::Context) {
        let n = self.folder.images.len();
        if n == 0 {
            self.loader.want(ctx, &[]);
            return;
        }
        let mut want = vec![self.folder.images[self.index].clone()];
        for d in [1, n - 1, 2] {
            let p = &self.folder.images[(self.index + d) % n];
            if !want.contains(p) {
                want.push(p.clone());
            }
        }
        self.loader.want(ctx, &want);
    }

    fn advance_slideshow(&mut self, ctx: &egui::Context) {
        let Some(at) = self.slideshow else { return };
        let every = Duration::from_secs(self.settings.slide as u64);
        if at.elapsed() >= every {
            self.step(1);
        } else {
            ctx.request_repaint_after(every - at.elapsed());
        }
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let title = match self.current() {
            Some(p) => format!("{} · Pinhole", folder::name(p)),
            None => "Pinhole".to_string(),
        };
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    fn drops(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        if let Some(p) = dropped.first() {
            self.open(p);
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
        crate::theme::window::title_bar(ui, &t, "Pinhole");
        self.loader.poll(&ctx);
        self.thumbs.poll(&ctx);
        self.drops(&ctx);
        self.copy_done(&ctx);
        self.refresh(&ctx);
        crate::keys::handle(self, &ctx);
        self.advance_slideshow(&ctx);
        self.preload(&ctx);
        self.update_title(&ctx);
        if ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO) {
            self.moved_at = Instant::now();
        }

        let fill = if self.fullscreen {
            egui::Color32::BLACK
        } else {
            t.base
        };
        egui::Frame::NONE
            .fill(fill)
            .inner_margin(Margin::ZERO)
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                views::show(ui, &t, self);
            });
        if self.theme_menu {
            overlay::theme_menu(self, &ctx, &t);
        }
        views::export::show(self, &ctx, &t);
        self.bug.show(&ctx, &t);
        overlay::drop_hint(&ctx, &t);
        overlay::toast(self, &ctx, &t);
        overlay::screenshot(self, &ctx);
    }

    /// Screenshots only: a right click in the image opens its menu like a real one.
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        // Waits for the image, then presses and releases on separate frames.
        let Some(f) = self.frame.filter(|_| self.image_menu > 0) else {
            return;
        };
        let pos = f.area.center() - egui::vec2(120.0, 80.0);
        raw.events.push(egui::Event::PointerMoved(pos));
        raw.events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed: self.image_menu == 1,
            modifiers: egui::Modifiers::NONE,
        });
        self.image_menu = (self.image_menu + 1) % 3;
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied
            .unwrap_or(Theme::MAIN)
            .base
            .to_normalized_gamma_f32()
    }
}

/// Moves a file to the Trash through Finder, so "Put Back" works.
#[cfg(target_os = "macos")]
fn move_to_trash(path: &Path, name: &str) -> Result<(), String> {
    soroi_desktop_mac::trash(path).map_err(|e| format!("Cannot move {name} to the trash: {e}"))
}

#[cfg(not(target_os = "macos"))]
fn move_to_trash(path: &Path, name: &str) -> Result<(), String> {
    match std::process::Command::new("gio")
        .arg("trash")
        .arg(path)
        .output()
    {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(format!("Cannot move {name} to the trash: {err}"))
        }
        Err(e) => Err(format!("Cannot run gio trash: {e}")),
    }
}
