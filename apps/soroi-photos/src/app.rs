//! The window: the backup's progress, the folders to back up, the files sent lately, and Settings.
//! The backup itself runs in the tray process. This window reads its status file once a second and
//! changes it through the settings file.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Color32, ColorImage, CornerRadius, Frame, Layout, Margin, ProgressBar, RichText, Sense, Ui, vec2,
};

use crate::account::Account;
use crate::settings::Settings;
use crate::status::{Phase, Status};
use crate::theme::{Choice, Palette, Theme, W, font};
use crate::ui::{self, Btn, Icon};
use crate::{engine, instance, pick, signin, tray_menu};

const POLL: Duration = Duration::from_secs(1);

pub struct Options {
    pub demo: bool,
    pub theme: Option<Choice>,
    pub settings: bool,
    pub screenshot: Option<PathBuf>,
}

struct Shot {
    path: PathBuf,
    frames: usize,
    requested: bool,
    image: Arc<Mutex<Option<Arc<ColorImage>>>>,
    started: Instant,
}

pub struct App {
    settings: Settings,
    bug: soroi_desktop_report::BugDialog,
    settings_open: bool,
    system_palette: Option<Palette>,
    applied: Option<Theme>,
    account: Option<Account>,
    /// The tray's status, while the tray runs.
    status: Option<Status>,
    next_poll: Instant,
    connect: Option<signin::Pending>,
    connect_tx: Sender<signin::Event>,
    connect_rx: Receiver<signin::Event>,
    signing_out: Option<JoinHandle<bool>>,
    pick_tx: Sender<pick::Picked>,
    pick_rx: Receiver<pick::Picked>,
    /// The typed folder path, shown when the folder dialog is missing.
    typed: Option<String>,
    error: Option<String>,
    demo: bool,
    shot: Option<Shot>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        crate::theme::install(&cc.egui_ctx);
        let mut settings = if opts.demo { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        if opts.demo {
            settings.folders = crate::demo::folders();
        }
        let (connect_tx, connect_rx) = channel();
        let (pick_tx, pick_rx) = channel();
        let mut app = App {
            settings,
            bug: Default::default(),
            settings_open: opts.settings,
            system_palette: crate::theme::detect_system(),
            applied: None,
            account: if opts.demo { Some(crate::demo::account()) } else { Account::load() },
            status: None,
            next_poll: Instant::now(),
            connect: None,
            connect_tx,
            connect_rx,
            signing_out: None,
            pick_tx,
            pick_rx,
            typed: None,
            error: None,
            demo: opts.demo,
            shot: opts.screenshot.map(|path| Shot {
                path,
                frames: 0,
                requested: false,
                image: Arc::new(Mutex::new(None)),
                started: Instant::now(),
            }),
        };
        if !opts.demo {
            crate::autostart::migrate();
        }
        app.refresh();
        app
    }

    fn palette(&self, ctx: &egui::Context) -> Palette {
        match self.settings.theme {
            Choice::Fixed(p) => p,
            Choice::System => self.system_palette.unwrap_or(match ctx.system_theme() {
                Some(egui::Theme::Light) => Palette::RosePineDawn,
                _ => Palette::RosePine,
            }),
        }
    }

    /// Reads the tray's status and the files the tray may have changed.
    fn refresh(&mut self) {
        self.next_poll = Instant::now() + POLL;
        if self.demo {
            self.status = Some(crate::demo::status(crate::now_ms()));
            return;
        }
        self.status = Status::load().filter(Status::engine_runs);
        let saved = Settings::load();
        self.settings.paused = saved.paused;
        self.account = Account::load();
    }

    fn save(&self) {
        if !self.demo {
            self.settings.save();
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if signin::sign_out_failed(&mut self.signing_out) {
            self.error = Some(signin::NOT_SIGNED_OUT.into());
        }
        while let Ok(event) = self.connect_rx.try_recv() {
            self.connect = None;
            match event {
                signin::Event::Done(account) => match account.save() {
                    Ok(()) => {
                        self.account = Some(account);
                        self.error = None;
                        self.settings_open = false;
                        // A backup app backs up in the background. The person can turn this off in Settings.
                        #[cfg(target_os = "linux")]
                        if let Err(e) = crate::autostart::set(true) {
                            self.error = Some(e);
                        }
                        instance::start_tray();
                    }
                    Err(e) => self.error = Some(e),
                },
                signin::Event::Failed(e) => self.error = Some(e),
            }
        }
        while let Ok(picked) = self.pick_rx.try_recv() {
            match picked {
                pick::Picked::Folder(p) => self.add_folder(&p),
                pick::Picked::Failed(e) => {
                    self.error = Some(e);
                    self.typed.get_or_insert_with(String::new);
                }
            }
        }
        if Instant::now() >= self.next_poll {
            self.refresh();
        }
        ctx.request_repaint_after(POLL);
    }

    fn add_folder(&mut self, p: &Path) {
        match self.settings.add_folder(p) {
            Ok(()) => {
                self.error = None;
                self.save();
                if self.account.is_some() && !self.demo {
                    instance::start_tray();
                }
            }
            Err(e) => self.error = Some(e),
        }
    }

    fn set_paused(&mut self, paused: bool) {
        self.settings.paused = paused;
        if !self.demo {
            engine::set_paused(paused);
        }
    }

    fn start_connect(&mut self, ctx: &egui::Context) {
        if self.demo {
            return;
        }
        self.save();
        match signin::start(&self.settings.server, ctx.clone(), self.connect_tx.clone()) {
            Ok(p) => self.connect = Some(p),
            Err(e) => self.error = Some(e),
        }
    }
}

fn accent(t: &Theme) -> Color32 {
    t.iris
}

/// Cards stand apart by their tone, not by a border.
fn card(t: &Theme) -> Frame {
    Frame::new().fill(t.surface).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(16))
}

fn primary(ui: &mut Ui, t: &Theme, label: &str) -> egui::Response {
    ui::button(ui, t, label, Btn::Primary, None)
}

fn quiet_button(ui: &mut Ui, t: &Theme, label: &str) -> egui::Response {
    ui::button(ui, t, label, Btn::Secondary, None)
}

/// 4812 as "4,812".
pub fn count(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// 2150000 as "2.2 MB".
pub fn size(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else {
        format!("{:.0} kB", (b / 1e3).max(1.0))
    }
}

/// A path with the home folder as `~`.
fn short(p: &Path) -> String {
    match dirs::home_dir().and_then(|h| p.strip_prefix(&h).ok().map(Path::to_path_buf)) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => p.display().to_string(),
    }
}

impl App {
    fn status_card(&mut self, ui: &mut Ui, t: &Theme) {
        let a = accent(t);
        card(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let Some(account) = self.account.clone() else {
                ui.label(RichText::new("Back up your photos").font(font(W::SemiBold, 18.0)));
                ui.add_space(2.0);
                ui.label(
                    RichText::new(
                        "Photos sends the photos and videos in the folders below to Soroi Photos, as they are. It never deletes anything.",
                    )
                    .color(t.subtle),
                );
                ui.add_space(10.0);
                if let Some(p) = &self.connect {
                    ui.label("Finish in the browser. It asks you to confirm.");
                    let url = p.url.clone();
                    ui.horizontal(|ui| {
                        ui.hyperlink_to(RichText::new("Open the page again").color(a), url);
                        if ui::button(ui, t, "Cancel", Btn::Ghost, None).clicked() {
                            self.connect = None;
                        }
                    });
                } else if primary(ui, t, "Connect to Soroi").clicked() {
                    self.start_connect(ui.ctx());
                }
                return;
            };
            let status = self.status.clone();
            let Some(s) = status else {
                let text = if self.settings.folders.is_empty() { "Add a folder to start" } else { "The backup is not running" };
                ui.label(RichText::new(text).font(font(W::SemiBold, 18.0)));
                ui.label(
                    RichText::new(format!("Connected as {}. New photos are backed up while the backup runs.", account.email)).color(t.subtle),
                );
                if !self.settings.folders.is_empty() {
                    ui.add_space(10.0);
                    if primary(ui, t, "Start backup").clicked() && !self.demo {
                        instance::start_tray();
                    }
                }
                return;
            };
            let paused = self.settings.paused;
            let headline = if paused { "Paused".to_string() } else { s.headline() };
            ui.label(RichText::new(headline).font(font(W::SemiBold, 18.0)));
            ui.add_space(4.0);
            if s.phase == Phase::Uploading && !paused {
                if let Some(file) = &s.current {
                    let frac = if s.current_size == 0 { 0.0 } else { s.current_sent as f32 / s.current_size as f32 };
                    ui.add(ProgressBar::new(frac.min(1.0)).desired_height(6.0).fill(a));
                    ui.label(
                        RichText::new(format!(
                            "{file} · {} of {}",
                            size(s.current_sent.min(s.current_size)),
                            size(s.current_size)
                        ))
                        .font(font(W::Regular, 12.0))
                        .color(t.subtle),
                    );
                }
                ui.add_space(4.0);
            }
            if s.found > 0 {
                ui.label(format!("{} of {} photos and videos are in Soroi Photos.", count(s.on_server), count(s.found)));
            }
            ui.label(RichText::new(tray_menu::last_synced(&s, crate::now_ms())).color(t.subtle));
            if let Some(p) = &s.problem {
                ui.colored_label(t.love, p);
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let (text, next) = if paused { ("Resume", false) } else { ("Pause", true) };
                if primary(ui, t, text).clicked() {
                    self.set_paused(next);
                }
                if quiet_button(ui, t, "Sync now").clicked() && !self.demo {
                    engine::request_sync_now();
                }
                if quiet_button(ui, t, "Open library").clicked() && !self.demo {
                    signin::open_url(&account.server);
                }
            });
        });
    }

    fn folders_card(&mut self, ui: &mut Ui, t: &Theme) {
        card(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(ui::heading("Folders to back up", t));
            ui.add_space(4.0);
            if self.settings.folders.is_empty() {
                ui.label(RichText::new("No folders yet. Subfolders are backed up too.").color(t.subtle));
            }
            let mut remove = None;
            for (i, f) in self.settings.folders.iter().enumerate() {
                let missing = !self.demo && !f.is_dir();
                Frame::new().fill(t.base).corner_radius(CornerRadius::same(8)).inner_margin(Margin::symmetric(12, 4)).show(
                    ui,
                    |ui| {
                        let size = vec2(ui.available_width(), 30.0);
                        ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
                            if ui::icon_button(ui, t, Icon::Trash, "Stop backing it up. The library keeps its photos.").clicked()
                            {
                                remove = Some(i);
                            }
                            if missing {
                                ui.label(RichText::new("not found").color(t.love).font(font(W::Medium, 12.0)));
                            }
                            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                                ui.add(egui::Label::new(RichText::new(short(f)).font(font(W::Mono, 13.0))).truncate())
                                    .on_hover_text(f.display().to_string());
                            });
                        });
                    },
                );
            }
            if let Some(i) = remove {
                self.settings.folders.remove(i);
                self.save();
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui::button(ui, t, "Add folder…", Btn::Secondary, Some(Icon::Plus)).clicked() && !self.demo {
                    pick::folder(self.pick_tx.clone(), ui.ctx().clone());
                }
                let pictures = dirs::picture_dir().filter(|p| p.is_dir());
                if let Some(p) = pictures
                    && !self.settings.folders.iter().any(|f| p.starts_with(f))
                    && quiet_button(ui, t, &format!("Add {}", short(&p))).clicked()
                {
                    self.add_folder(&p);
                }
            });
            if let Some(typed) = &mut self.typed {
                let mut add = None;
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let w = ui.available_width() - 88.0;
                    let edit = ui::field(ui, t, egui::Id::unique("photos-typed-folder"), typed, "/home/you/Pictures", w);
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if quiet_button(ui, t, "Add").clicked() || enter {
                        add = Some(PathBuf::from(typed.trim()));
                    }
                });
                if let Some(p) = add {
                    self.add_folder(&p);
                    if self.error.is_none() {
                        self.typed = None;
                    }
                }
            }
        });
    }

    fn recent_card(&mut self, ui: &mut Ui, t: &Theme) {
        let Some(s) = self.status.clone() else { return };
        if s.recent.is_empty() && s.refused.is_empty() {
            return;
        }
        ui.add_space(8.0);
        card(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !s.recent.is_empty() {
                ui.label(ui::heading("Sent lately", t));
                for f in &s.recent {
                    ui.add(egui::Label::new(RichText::new(short(Path::new(f))).font(font(W::Mono, 12.0))).truncate());
                }
            }
            if !s.refused.is_empty() {
                if !s.recent.is_empty() {
                    ui.add_space(8.0);
                }
                ui.label(ui::heading("Not backed up", t));
                for (f, why) in &s.refused {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("{}: {why}", short(Path::new(f)))).font(font(W::Regular, 12.0)).color(t.subtle),
                        )
                        .truncate(),
                    );
                }
            }
        });
    }

    fn settings_view(&mut self, ui: &mut Ui, t: &Theme) {
        ui.label(RichText::new("Settings").font(font(W::SemiBold, 20.0)));
        ui.add_space(4.0);
        card(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(ui::heading("Soroi Photos", t));
            if let Some(a) = self.account.clone() {
                ui.label(format!("Connected to {} as {}.", a.server, a.email));
                ui.label(
                    RichText::new("Disconnect stops the backup on this computer. The library keeps every photo.").color(t.subtle),
                );
                ui.add_space(4.0);
                if quiet_button(ui, t, "Disconnect").clicked() && !self.demo {
                    Account::forget();
                    self.account = None;
                    self.signing_out = Some(signin::sign_out(a, ui.ctx().clone()));
                }
            } else if let Some(p) = &self.connect {
                ui.label("Finish in the browser. It asks you to confirm.");
                let url = p.url.clone();
                ui.hyperlink_to(RichText::new("Open the page again").color(accent(t)), url);
                if ui::button(ui, t, "Cancel", Btn::Ghost, None).clicked() {
                    self.connect = None;
                }
            } else {
                ui.label(RichText::new("The server to back up to.").color(t.subtle));
                let w = ui.available_width();
                let id = egui::Id::unique("photos-server");
                ui::field(ui, t, id, &mut self.settings.server, "https://photos.soroi.dev", w);
                ui.add_space(4.0);
                if primary(ui, t, "Connect to Soroi").clicked() {
                    self.start_connect(ui.ctx());
                }
            }
        });
        ui.add_space(8.0);
        card(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            self.background(ui, t);
        });
        ui.add_space(8.0);
        card(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(ui::heading("Theme", t));
            let system = self.system_palette.unwrap_or(Palette::RosePine).theme();
            let mut choices = vec![(Choice::System, "System".to_string(), system)];
            choices.extend(Palette::ALL.map(|p| (Choice::Fixed(p), p.label().to_string(), p.theme())));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                for (choice, name, look) in choices {
                    let on = self.settings.theme == choice;
                    if ui::swatch(ui, t, &name, [look.rose, look.foam, look.iris], on).clicked() && !on {
                        self.settings.theme = choice;
                        self.save();
                    }
                }
            });
        });
        ui.add_space(8.0);
        card(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(ui::heading("Reports", t));
            let w = ui.available_width();
            let r = soroi_desktop_report::rows(ui, t, &mut self.settings.crash_reports, w);
            if r.toggled {
                self.save();
            }
            if r.report {
                self.bug.open();
            }
        });
    }

    /// Whether the backup runs now, the start at login and how often it looks for new photos.
    fn background(&mut self, ui: &mut Ui, t: &Theme) {
        let mac = cfg!(target_os = "macos");
        ui.label(ui::heading("Background backup", t));
        let runs = self.status.is_some();
        let state = match (runs, mac) {
            (true, false) => "Runs now. Its icon is in the tray of the top bar.",
            (true, true) => "Runs now. Its icon is in the menu bar.",
            (false, _) => "Does not run now. New photos are not backed up.",
        };
        ui::state_line(ui, t, runs, state);
        if !runs && self.account.is_some() && !self.settings.folders.is_empty() {
            ui.add_space(2.0);
            if ui::button(ui, t, "Start backup", Btn::Primary, Some(Icon::Play)).clicked() && !self.demo {
                instance::start_tray();
            }
        }
        ui.add_space(4.0);
        if mac {
            ui.label(
                RichText::new(
                    "The backup keeps running when this window closes. Keep it running at login with `brew services start soroi-photos`.",
                )
                .color(t.subtle),
            );
        } else {
            let mut on = crate::autostart::is_on() || self.demo;
            let note = if on {
                "Starts with the desktop, and again after a crash"
            } else {
                "Start it from this window after each login"
            };
            if ui::switch_row(ui, t, &mut on, "Start at login", note)
                && !self.demo
                && let Err(e) = crate::autostart::set(on)
            {
                self.error = Some(e);
            }
            ui.label(
                RichText::new(
                    "The backup keeps running when this window closes. Quit in its tray menu stops it until the next login.",
                )
                .color(t.subtle),
            );
        }
        ui.add_space(6.0);
        ui.label(RichText::new("Look for new photos every").font(font(W::Medium, 13.0)));
        let mut minutes = vec![5, 15, 30, 60];
        if !minutes.contains(&self.settings.scan_minutes) {
            minutes.push(self.settings.scan_minutes);
            minutes.sort_unstable();
        }
        let labels: Vec<String> = minutes.iter().map(|m| if *m == 60 { "1 h".into() } else { format!("{m} min") }).collect();
        let active = minutes.iter().position(|m| *m == self.settings.scan_minutes);
        if let Some(i) = ui::segmented(ui, t, "scan", &labels, active) {
            self.settings.scan_minutes = minutes[i];
            self.save();
        }
    }
}

impl App {
    /// `--screenshot`: renders a few frames, saves the window as a PNG and closes.
    fn screenshot(&mut self, ctx: &egui::Context) {
        let Some(shot) = &mut self.shot else { return };
        ctx.request_repaint();
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
        shot.frames += 1;
        if !shot.requested && shot.frames >= 30 {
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
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if shot.started.elapsed() > Duration::from_secs(40) {
            eprintln!("screenshot timed out");
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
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

impl eframe::App for App {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(t) = self.signing_out.take() {
            let _ = t.join();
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
        crate::theme::window::title_bar(ui, &t, "Photos");
        self.poll(&ctx);
        egui::CentralPanel::default().frame(Frame::new().fill(t.base).inner_margin(Margin::same(18))).show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                crate::icon::paint_logo(ui.painter(), rect);
                ui.label(RichText::new("Photos").font(font(W::SemiBold, 16.0)));
                let mode = self.account.as_ref().map_or("Not connected".to_string(), |a| format!("Soroi · {}", a.email));
                ui.label(RichText::new(mode).color(t.muted).font(font(W::Regular, 12.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let clicked = if self.settings_open {
                        ui::button(ui, &t, "Done", Btn::Primary, Some(Icon::Check)).clicked()
                    } else {
                        ui::button(ui, &t, "Settings", Btn::Secondary, Some(Icon::Gear)).clicked()
                    };
                    if clicked {
                        self.settings_open = !self.settings_open;
                    }
                });
            });
            ui.add_space(10.0);
            if let Some(e) = &self.error {
                ui.colored_label(t.love, e);
                ui.add_space(4.0);
            }
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                if self.settings_open {
                    self.settings_view(ui, &t);
                    return;
                }
                self.status_card(ui, &t);
                ui.add_space(8.0);
                self.folders_card(ui, &t);
                self.recent_card(ui, &t);
            });
        });
        self.bug.show(&ctx, &t);
        self.screenshot(&ctx);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_counts_and_sizes() {
        assert_eq!(count(4812), "4,812");
        assert_eq!(count(1_234_567), "1,234,567");
        assert_eq!(count(12), "12");
        assert_eq!(size(2_400_000), "2.4 MB");
        assert_eq!(size(4_000_000_000), "4.0 GB");
        assert_eq!(size(10), "1 kB");
    }
}
