//! The window: the backup's progress, the folders to back up, the files sent lately, and Settings.
//! The backup itself runs in the tray process. This window reads its status file once a second and
//! changes it through the settings file.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Layout, Margin, ProgressBar, RichText, Sense, Stroke, TextEdit, Ui, vec2,
};

use crate::account::Account;
use crate::settings::Settings;
use crate::status::{Phase, Status};
use crate::theme::{Choice, Palette, Theme, W, font};
use crate::{engine, instance, pick, signin, tray_menu};

const POLL: Duration = Duration::from_secs(1);

pub struct Options {
    pub demo: bool,
    pub theme: Option<Choice>,
    pub settings: bool,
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
    pick_tx: Sender<pick::Picked>,
    pick_rx: Receiver<pick::Picked>,
    /// The typed folder path, shown when the folder dialog is missing.
    typed: Option<String>,
    error: Option<String>,
    demo: bool,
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
            pick_tx,
            pick_rx,
            typed: None,
            error: None,
            demo: opts.demo,
        };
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
    t.foam
}

/// Cards stand apart by their tone, not by a border.
fn card(t: &Theme) -> Frame {
    Frame::new().fill(t.surface).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(14))
}

fn button(ui: &mut Ui, label: &str, fill: Color32, text: Color32) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).font(font(W::SemiBold, 14.0)).color(text))
            .fill(fill)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(8))
            .min_size(vec2(88.0, 34.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn quiet_button(ui: &mut Ui, t: &Theme, label: &str) -> egui::Response {
    button(ui, label, t.overlay, t.text)
}

fn label(text: &str, t: &Theme) -> RichText {
    RichText::new(text).font(font(W::Medium, 12.0)).color(t.subtle)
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
                        if ui.button("Cancel").clicked() {
                            self.connect = None;
                        }
                    });
                } else if button(ui, "Connect to Soroi", a, t.on_accent(a)).clicked() {
                    self.start_connect(ui.ctx());
                }
                return;
            };
            let status = self.status.clone();
            let Some(s) = status else {
                let text = if self.settings.folders.is_empty() { "Add a folder to start" } else { "The backup is not running" };
                ui.label(RichText::new(text).font(font(W::SemiBold, 18.0)));
                ui.label(
                    RichText::new(format!("Connected as {}. The backup runs in the tray.", account.email)).color(t.subtle),
                );
                if !self.settings.folders.is_empty() {
                    ui.add_space(10.0);
                    if button(ui, "Start backup", a, t.on_accent(a)).clicked() && !self.demo {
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
                if button(ui, text, a, t.on_accent(a)).clicked() {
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
            ui.label(label("Folders to back up", t));
            ui.add_space(4.0);
            if self.settings.folders.is_empty() {
                ui.label(RichText::new("No folders yet. Subfolders are backed up too.").color(t.subtle));
            }
            let mut remove = None;
            for (i, f) in self.settings.folders.iter().enumerate() {
                ui.horizontal(|ui| {
                    let missing = !self.demo && !f.is_dir();
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("Remove").on_hover_text("Stops backing it up. The library keeps its photos.").clicked() {
                            remove = Some(i);
                        }
                        if missing {
                            ui.label(RichText::new("not found").color(t.love).font(font(W::Regular, 12.0)));
                        }
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Label::new(RichText::new(short(f)).font(font(W::Mono, 13.0))).truncate())
                                .on_hover_text(f.display().to_string());
                        });
                    });
                });
            }
            if let Some(i) = remove {
                self.settings.folders.remove(i);
                self.save();
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if quiet_button(ui, t, "Add folder…").clicked() && !self.demo {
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
                    let edit = ui.add(TextEdit::singleline(typed).hint_text("/home/you/Pictures").desired_width(ui.available_width() - 70.0));
                    let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.button("Add").clicked() || enter {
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
                ui.label(label("Sent lately", t));
                for f in &s.recent {
                    ui.add(egui::Label::new(RichText::new(short(Path::new(f))).font(font(W::Mono, 12.0))).truncate());
                }
            }
            if !s.refused.is_empty() {
                if !s.recent.is_empty() {
                    ui.add_space(8.0);
                }
                ui.label(label("Not backed up", t));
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
        ui.add_space(8.0);
        card(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(label("Soroi Photos", t));
            if let Some(a) = self.account.clone() {
                ui.label(format!("Connected to {} as {}.", a.server, a.email));
                ui.label(
                    RichText::new("Disconnect stops the backup on this computer. The library keeps every photo.")
                        .color(t.subtle),
                );
                if ui.button("Disconnect").clicked() && !self.demo {
                    Account::forget();
                    self.account = None;
                }
            } else if let Some(p) = &self.connect {
                ui.label("Finish in the browser. It asks you to confirm.");
                let url = p.url.clone();
                ui.hyperlink_to(RichText::new("Open the page again").color(accent(t)), url);
                if ui.button("Cancel").clicked() {
                    self.connect = None;
                }
            } else {
                ui.label(RichText::new("The server to back up to.").color(t.subtle));
                ui.add(TextEdit::singleline(&mut self.settings.server).desired_width(f32::INFINITY));
                let a = accent(t);
                if button(ui, "Connect to Soroi", a, t.on_accent(a)).clicked() {
                    self.start_connect(ui.ctx());
                }
            }
        });
        ui.add_space(8.0);
        card(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(label(if cfg!(target_os = "macos") { "Menu bar" } else { "Tray" }, t));
            crate::autostart::settings(ui, t, self.demo);
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Look for new photos every");
                let before = self.settings.scan_minutes;
                ui.add(egui::DragValue::new(&mut self.settings.scan_minutes).range(1..=1440).suffix(" min"));
                if before != self.settings.scan_minutes {
                    self.save();
                }
            });
        });
        ui.add_space(8.0);
        card(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(label("Theme", t));
            let current = match self.settings.theme {
                Choice::System => "System".to_string(),
                Choice::Fixed(p) => p.label().to_string(),
            };
            let before = self.settings.theme;
            egui::ComboBox::from_id_salt("theme").selected_text(current).width(ui.available_width()).show_ui(ui, |ui| {
                ui.selectable_value(&mut self.settings.theme, Choice::System, "System");
                for p in Palette::ALL {
                    ui.selectable_value(&mut self.settings.theme, Choice::Fixed(p), p.label());
                }
            });
            if before != self.settings.theme {
                self.save();
            }
        });
        // Reports need the app's Soroi Errors project.
        if crate::ERRORS_DSN.is_empty() {
            return;
        }
        ui.add_space(8.0);
        card(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(label("Reports", t));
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
                    let text = if self.settings_open { "Done" } else { "Settings" };
                    if ui.button(text).clicked() {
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
