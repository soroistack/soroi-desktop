//! The window: the timer, start-again shortcuts, today's entries and the week's total, plus Settings.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Frame, Layout, Margin, RichText, Sense, Stroke, TextEdit, Ui, vec2,
};

use crate::account::Account;
use crate::backend::{self, Backend, Cmd, Failure, Job, Reply};
use crate::model::{Entry, MAX_MIN_MINUTES, ROUND_STEPS, Rule, State, Work, clock, hours, local_time, project_color};
use crate::settings::Settings;
use crate::signin;
use crate::theme::{Choice, Palette, Theme, W, font};

const LOCAL_REFRESH: Duration = Duration::from_secs(5);
const SOROI_REFRESH: Duration = Duration::from_secs(30);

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
    jobs: Sender<Job>,
    replies: Receiver<Reply>,
    state: Option<State>,
    soroi: bool,
    account: Option<Account>,
    waiting: usize,
    error: Option<String>,
    signed_out: bool,
    description: String,
    project: Option<String>,
    new_project: Option<String>,
    connect: Option<signin::Pending>,
    connect_tx: Sender<signin::Event>,
    connect_rx: Receiver<signin::Event>,
    next_refresh: Instant,
    demo: bool,
    /// Moves the clock for `--demo`, so screenshots show a working afternoon at any hour.
    shift: chrono::Duration,
    /// "Fix times" waits for a second click.
    confirm_fix: bool,
    /// The week's finished time before "Fix times", to say how much it added.
    fix_from: Option<i64>,
    notice: Option<String>,
    /// Settings' billing form: the rule and each project's multiplier, saved with one button.
    billing: Option<Billing>,
}

#[derive(Clone, Debug, PartialEq)]
struct Billing {
    rule: Rule,
    /// Project id, name and multiplier.
    multipliers: Vec<(String, String, f64)>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: Options) -> App {
        crate::theme::install(&cc.egui_ctx);
        let mut settings = if opts.demo { Settings::default() } else { Settings::load() };
        if let Some(c) = opts.theme {
            settings.theme = c;
        }
        let (backend, shift, error) = if opts.demo {
            let (data, shift) = crate::demo::data();
            (Backend::Memory(data, shift), shift, None)
        } else {
            match Backend::from_saved() {
                Ok(b) => (b, chrono::Duration::zero(), None),
                Err(e) => (Backend::Memory(Default::default(), chrono::Duration::zero()), chrono::Duration::zero(), Some(e)),
            }
        };
        let ctx = cc.egui_ctx.clone();
        let (jobs, replies) = backend::spawn(backend, move || ctx.request_repaint());
        let _ = jobs.send(Job::Run(Cmd::Refresh));
        let (connect_tx, connect_rx) = channel();
        App {
            settings,
            bug: Default::default(),
            settings_open: opts.settings,
            system_palette: crate::theme::detect_system(),
            applied: None,
            jobs,
            replies,
            state: None,
            soroi: false,
            account: if opts.demo { None } else { Account::load() },
            waiting: 1,
            error,
            signed_out: false,
            description: String::new(),
            project: None,
            new_project: None,
            connect: None,
            connect_tx,
            connect_rx,
            next_refresh: Instant::now() + LOCAL_REFRESH,
            demo: opts.demo,
            shift,
            confirm_fix: false,
            fix_from: None,
            notice: None,
            billing: None,
        }
    }

    fn now(&self) -> DateTime<Utc> {
        Utc::now() + self.shift
    }

    fn send(&mut self, cmd: Cmd) {
        self.waiting += 1;
        let _ = self.jobs.send(Job::Run(cmd));
    }

    fn start(&mut self, description: String, project_id: Option<String>) {
        self.send(Cmd::Start { description, project_id });
        self.description.clear();
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(reply) = self.replies.try_recv() {
            self.waiting = self.waiting.saturating_sub(1);
            self.soroi = reply.soroi;
            match reply.result {
                Ok(state) => {
                    if let Some(p) = &self.project
                        && !state.projects.iter().any(|x| &x.id == p)
                    {
                        self.project = None;
                    }
                    if let Some(before) = self.fix_from.take() {
                        let added = state.week_closed_ms - before;
                        self.notice = Some(if added > 0 {
                            format!("Fix times added {} to this week.", hours(added))
                        } else {
                            "Nothing to fix this week.".to_string()
                        });
                    }
                    self.state = Some(state);
                    self.error = None;
                    self.signed_out = false;
                }
                Err(Failure::SignedOut) => self.signed_out = true,
                Err(Failure::Other(e)) => self.error = Some(e),
            }
        }
        while let Ok(event) = self.connect_rx.try_recv() {
            self.connect = None;
            match event {
                signin::Event::Done(account) => match account.save() {
                    Ok(()) => {
                        let _ = self.jobs.send(Job::Switch(Backend::Soroi(crate::remote::Api::new(&account.server, &account.token))));
                        self.waiting += 1;
                        self.account = Some(account);
                        self.settings_open = false;
                    }
                    Err(e) => self.error = Some(format!("Cannot save the account: {e}")),
                },
                signin::Event::Failed(e) => self.error = Some(e),
            }
        }
        if Instant::now() >= self.next_refresh {
            if self.waiting == 0 {
                self.send(Cmd::Refresh);
            }
            self.next_refresh = Instant::now() + if self.soroi { SOROI_REFRESH } else { LOCAL_REFRESH };
        }
        let running = self.state.as_ref().is_some_and(|s| s.running.is_some());
        ctx.request_repaint_after(if running { Duration::from_millis(500) } else { self.next_refresh - Instant::now() });
    }

    fn disconnect(&mut self) {
        Account::forget();
        self.account = None;
        if let Some(path) = crate::local::default_path() {
            let _ = self.jobs.send(Job::Switch(Backend::Local(path)));
            self.waiting += 1;
        }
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
}

fn accent(t: &Theme) -> Color32 {
    t.foam
}

fn card(t: &Theme) -> Frame {
    Frame::new()
        .fill(t.surface)
        .stroke(Stroke::new(1.0, t.hl_low))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(14))
}

fn button(ui: &mut Ui, label: &str, fill: Color32, text: Color32) -> egui::Response {
    ui.add(
        egui::Button::new(RichText::new(label).font(font(W::SemiBold, 14.0)).color(text))
            .fill(fill)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(8))
            .min_size(vec2(88.0, 36.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn label(text: &str, t: &Theme) -> RichText {
    RichText::new(text).font(font(W::Medium, 12.0)).color(t.subtle)
}

fn dot(ui: &mut Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(8.0, 16.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.0, color);
}

fn project_line(ui: &mut Ui, t: &Theme, state: &State, id: Option<&str>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        match state.project(id) {
            Some(p) => {
                dot(ui, project_color(&p.color));
                let name = match &p.client {
                    Some(c) => format!("{} · {c}", p.name),
                    None => p.name.clone(),
                };
                ui.add(egui::Label::new(RichText::new(name).color(t.subtle).font(font(W::Regular, 13.0))).truncate());
            }
            None => {
                ui.label(RichText::new("No project").color(t.muted).font(font(W::Regular, 13.0)));
            }
        }
    });
}

impl App {
    fn timer_card(&mut self, ui: &mut Ui, t: &Theme, state: &State) {
        let now = self.now();
        card(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(run) = &state.running {
                ui.label(RichText::new("Running").font(font(W::Medium, 12.0)).color(accent(t)));
                ui.add(
                    egui::Label::new(
                        RichText::new(if run.description.is_empty() { "No description" } else { &run.description })
                            .font(font(W::SemiBold, 17.0)),
                    )
                    .truncate(),
                );
                project_line(ui, t, state, run.project_id.as_deref());
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(clock(run.length_ms(now))).font(font(W::MonoMedium, 30.0)));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if button(ui, "Stop", t.love.gamma_multiply(0.18), t.readable(t.love, t.surface)).clicked() {
                            self.send(Cmd::Stop);
                        }
                    });
                });
                return;
            }
            let field = ui.add(
                TextEdit::singleline(&mut self.description)
                    .hint_text("What are you working on?")
                    .font(font(W::Regular, 15.0))
                    .desired_width(f32::INFINITY)
                    .margin(Margin::symmetric(10, 8)),
            );
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(2.0);
            self.project_picker(ui, t, state);
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("0:00:00").font(font(W::MonoMedium, 30.0)).color(t.muted));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let a = accent(t);
                    if button(ui, "Start", a, t.on_accent(a)).clicked() || enter {
                        let d = std::mem::take(&mut self.description);
                        self.start(d, self.project.clone());
                    }
                });
            });
        });
    }

    fn project_picker(&mut self, ui: &mut Ui, t: &Theme, state: &State) {
        if let Some(name) = &mut self.new_project {
            let mut done = None;
            ui.horizontal(|ui| {
                let r = ui.add(
                    TextEdit::singleline(name).hint_text("New project name").desired_width(ui.available_width() - 80.0),
                );
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    done = Some(true);
                }
                if ui.button("Add").clicked() {
                    done = Some(true);
                }
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    done = Some(false);
                }
            });
            if let Some(add) = done {
                let name = self.new_project.take().unwrap_or_default();
                if add && !name.trim().is_empty() {
                    self.send(Cmd::AddProject(name));
                }
            }
            return;
        }
        let selected = state.project(self.project.as_deref()).map_or("No project".to_string(), |p| p.name.clone());
        let mut make_new = false;
        egui::ComboBox::from_id_salt("project")
            .selected_text(RichText::new(selected).font(font(W::Regular, 14.0)))
            .width(ui.available_width())
            .height(320.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.project, None, "No project");
                for p in &state.projects {
                    let name = match &p.client {
                        Some(c) => format!("{} · {c}", p.name),
                        None => p.name.clone(),
                    };
                    ui.selectable_value(&mut self.project, Some(p.id.clone()), RichText::new(name).color(t.text));
                }
                if !self.soroi && ui.selectable_label(false, RichText::new("New project…").color(accent(t))).clicked() {
                    make_new = true;
                }
            });
        if make_new {
            self.new_project = Some(String::new());
        }
        if self.soroi && state.projects.is_empty() {
            ui.label(RichText::new("Your workspace has no projects yet.").color(t.muted).font(font(W::Regular, 12.0)));
        }
    }

    fn recent(&mut self, ui: &mut Ui, t: &Theme, state: &State) {
        let list: Vec<Work> = state
            .recent
            .iter()
            .filter(|w| {
                state.running.as_ref().is_none_or(|r| r.description != w.description || r.project_id != w.project_id)
            })
            .take(4)
            .cloned()
            .collect();
        if list.is_empty() {
            return;
        }
        ui.add_space(6.0);
        ui.label(label("Start again", t));
        for work in list {
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if resp.hovered() {
                ui.painter().rect_filled(rect, CornerRadius::same(8), t.hl_low);
            }
            let p = ui.painter();
            let color = state.project(work.project_id.as_deref()).map_or(t.muted, |x| project_color(&x.color));
            p.circle_filled(rect.left_center() + vec2(12.0, 0.0), 4.0, color);
            let what = if work.description.is_empty() { "No description" } else { &work.description };
            p.text(rect.left_top() + vec2(24.0, 4.0), Align2::LEFT_TOP, what, font(W::Medium, 14.0), t.text);
            let project = state.project(work.project_id.as_deref()).map_or("No project", |x| x.name.as_str());
            p.text(rect.left_top() + vec2(24.0, 22.0), Align2::LEFT_TOP, project, font(W::Regular, 12.0), t.subtle);
            let play = rect.right_center() - vec2(14.0, 0.0);
            let c = if resp.hovered() { accent(t) } else { t.muted };
            p.add(egui::Shape::convex_polygon(
                vec![play + vec2(-4.0, -6.0), play + vec2(6.0, 0.0), play + vec2(-4.0, 6.0)],
                c,
                Stroke::NONE,
            ));
            if resp.clicked() {
                self.start(work.description.clone(), work.project_id.clone());
            }
        }
    }

    fn today(&mut self, ui: &mut Ui, t: &Theme, state: &State) {
        let now = self.now();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(label("Today", t));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(hours(state.today_ms(now))).font(font(W::MonoMedium, 13.0)));
            });
        });
        if state.today.is_empty() {
            ui.label(RichText::new("Nothing yet today.").color(t.muted));
        }
        for e in &state.today {
            self.entry_row(ui, t, state, e, now);
        }
        ui.add_space(8.0);
        ui.separator();
        ui.horizontal(|ui| {
            ui.label(RichText::new("This week").color(t.subtle));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(hours(state.week_ms(now))).font(font(W::MonoMedium, 14.0)));
            });
        });
        if let Some(billed) = state.billed_ms(now).filter(|b| *b != state.week_ms(now)) {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Billed").color(t.subtle));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(RichText::new(hours(billed)).font(font(W::MonoMedium, 14.0)).color(accent(t)));
                });
            });
        }
        self.fix_row(ui, t, state);
    }

    fn fix_row(&mut self, ui: &mut Ui, t: &Theme, state: &State) {
        ui.add_space(6.0);
        if !state.rule.is_set() {
            let hint = if self.soroi {
                "Fix times: set your rule with Fix times on the web first."
            } else {
                "Fix times: set a billing rule in Settings first."
            };
            ui.label(RichText::new(hint).color(t.muted).font(font(W::Regular, 12.0)));
            return;
        }
        if let Some(n) = &self.notice {
            ui.label(RichText::new(n).color(accent(t)).font(font(W::Regular, 12.0)));
        }
        ui.horizontal(|ui| {
            if self.confirm_fix {
                ui.label(RichText::new("Make this week's short entries longer?").font(font(W::Regular, 13.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let a = accent(t);
                    if button(ui, "Fix", a, t.on_accent(a)).clicked() {
                        self.confirm_fix = false;
                        self.fix_from = Some(state.week_closed_ms);
                        self.notice = None;
                        self.send(Cmd::FixTimes);
                    }
                    if ui.button("Cancel").clicked() {
                        self.confirm_fix = false;
                    }
                });
            } else {
                ui.label(RichText::new(state.rule.text()).color(t.subtle).font(font(W::Regular, 12.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if button(ui, "Fix times", t.hl_low, t.text)
                        .on_hover_text("Ends of this week's short entries move later. Starts stay.")
                        .clicked()
                    {
                        self.confirm_fix = true;
                        self.notice = None;
                    }
                });
            }
        });
    }

    fn entry_row(&self, ui: &mut Ui, t: &Theme, state: &State, e: &Entry, now: DateTime<Utc>) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        let p = ui.painter();
        let color = state.project(e.project_id.as_deref()).map_or(t.muted, |x| project_color(&x.color));
        p.circle_filled(rect.left_center() + vec2(4.0, 0.0), 4.0, color);
        let what = if e.description.is_empty() { "No description" } else { &e.description };
        let right = 170.0;
        let galley = p.layout(what.to_string(), font(W::Regular, 14.0), t.text, rect.width() - right - 16.0);
        p.galley(rect.left_top() + vec2(16.0, 3.0), galley, t.text);
        let project = state.project(e.project_id.as_deref()).map_or("No project", |x| x.name.as_str());
        p.text(rect.left_top() + vec2(16.0, 22.0), Align2::LEFT_TOP, project, font(W::Regular, 12.0), t.subtle);
        let end = e.ended_at.map_or("now".to_string(), local_time);
        p.text(
            rect.right_center() - vec2(56.0, 0.0),
            Align2::RIGHT_CENTER,
            format!("{} to {end}", local_time(e.started_at)),
            font(W::Mono, 12.0),
            t.subtle,
        );
        let len_color = if e.ended_at.is_none() { accent(t) } else { t.text };
        p.text(rect.right_center(), Align2::RIGHT_CENTER, hours(e.length_ms(now)), font(W::MonoMedium, 14.0), len_color);
    }

    fn settings_view(&mut self, ui: &mut Ui, t: &Theme) {
        ui.label(RichText::new("Settings").font(font(W::SemiBold, 20.0)));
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
            if before != self.settings.theme && !self.demo {
                self.settings.save();
            }
        });
        ui.add_space(8.0);
        card(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(label("Reports", t));
            let w = ui.available_width();
            let r = soroi_desktop_report::rows(ui, t, &mut self.settings.crash_reports, w);
            if r.toggled && !self.demo {
                self.settings.save();
            }
            if r.report {
                self.bug.open();
            }
        });
        ui.add_space(8.0);
        card(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(label("Billing", t));
            self.billing_settings(ui, t);
        });
        ui.add_space(8.0);
        card(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(label("Soroi Time", t));
            if let Some(a) = self.account.clone() {
                ui.label(format!("Connected to {} as {} in {}.", a.server, a.email, a.workspace));
                ui.label(
                    RichText::new("The timer is your Soroi Time timer. The web app and the browser extension see it too.")
                        .color(t.subtle),
                );
                if ui.button("Disconnect").clicked() {
                    self.disconnect();
                }
            } else if let Some(p) = &self.connect {
                ui.label("Finish in the browser. It asks you to confirm.");
                ui.hyperlink_to(RichText::new("Open the page again").color(accent(t)), &p.url);
                if ui.button("Cancel").clicked() {
                    self.connect = None;
                }
            } else {
                ui.label(
                    RichText::new(
                        "Your hours stay on this computer. Connect to use the timer of your Soroi Time workspace instead. Hours on this computer stay here.",
                    )
                    .color(t.subtle),
                );
                ui.add(TextEdit::singleline(&mut self.settings.server).desired_width(f32::INFINITY));
                let a = accent(t);
                if button(ui, "Connect to Soroi", a, t.on_accent(a)).clicked() && !self.demo {
                    self.settings.save();
                    match signin::start(&self.settings.server, ui.ctx().clone(), self.connect_tx.clone()) {
                        Ok(p) => self.connect = Some(p),
                        Err(e) => self.error = Some(e),
                    }
                }
            }
        });
        ui.add_space(8.0);
        card(t).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(label(if cfg!(target_os = "macos") { "Menu bar" } else { "Tray" }, t));
            crate::autostart::settings(ui, t, self.demo);
        });
    }
}

impl App {
    fn billing_settings(&mut self, ui: &mut Ui, t: &Theme) {
        let Some(state) = self.state.clone() else {
            return;
        };
        if self.soroi {
            ui.label(
                RichText::new(
                    "Owners and admins set billed time and project multipliers in Soroi Time on the web. Fix times uses your own rule from the web.",
                )
                .color(t.subtle),
            );
            ui.label(format!("Your Fix times rule: {}", state.rule.text()));
            return;
        }
        let saved = Billing {
            rule: state.rule,
            multipliers: state
                .projects
                .iter()
                .map(|p| (p.id.clone(), p.name.clone(), p.bill_percent as f64 / 100.0))
                .collect(),
        };
        let form = self.billing.get_or_insert_with(|| saved.clone());
        ui.label(
            RichText::new(
                "Billed hours count each entry at least this long. Fix times makes the entries this long too.",
            )
            .color(t.subtle),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("Minimum per entry");
            ui.add(egui::DragValue::new(&mut form.rule.min_minutes).range(0..=MAX_MIN_MINUTES).suffix(" min"));
        });
        ui.horizontal(|ui| {
            ui.label("Round up to");
            let text = |m: u32| {
                if m == 0 { "No rounding".to_string() } else { format!("{m} min") }
            };
            egui::ComboBox::from_id_salt("round").selected_text(text(form.rule.round_minutes)).show_ui(ui, |ui| {
                for step in ROUND_STEPS {
                    ui.selectable_value(&mut form.rule.round_minutes, step, text(step));
                }
            });
        });
        if !form.multipliers.is_empty() {
            ui.add_space(6.0);
            ui.label(label("Billed hours per worked hour", t));
            for (_, name, value) in &mut form.multipliers {
                ui.horizontal(|ui| {
                    ui.add(egui::Label::new(name.as_str()).truncate());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add(
                            egui::DragValue::new(value).range(0.1..=10.0).speed(0.05).fixed_decimals(2).prefix("× "),
                        );
                    });
                });
            }
        }
        let changed = *form != saved;
        let form = form.clone();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let a = accent(t);
            let save = ui.add_enabled(changed, egui::Button::new(RichText::new("Save").color(t.on_accent(a))).fill(a));
            if save.clicked() {
                if form.rule != saved.rule {
                    self.send(Cmd::SetRule(form.rule));
                }
                for ((id, _, value), (_, _, before)) in form.multipliers.iter().zip(&saved.multipliers) {
                    if value != before {
                        self.send(Cmd::SetMultiplier(id.clone(), (value * 100.0).round() as u32));
                    }
                }
                self.billing = None;
            }
            let examples: Vec<String> =
                [10, 40].iter().map(|m| format!("{m} min is billed {}", hours(form.rule.apply(m * 60_000)))).collect();
            ui.label(RichText::new(examples.join(", ")).color(t.muted).font(font(W::Regular, 12.0)));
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
        crate::theme::window::title_bar(ui, &t, "Time");
        self.poll(&ctx);
        egui::CentralPanel::default().frame(Frame::new().fill(t.base).inner_margin(Margin::same(18))).show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                crate::icon::paint_logo(ui.painter(), rect);
                ui.label(RichText::new("Time").font(font(W::SemiBold, 16.0)));
                let mode = if self.demo || self.account.is_none() {
                    "On this computer".to_string()
                } else {
                    self.account.as_ref().map_or(String::new(), |a| format!("Soroi · {}", a.workspace))
                };
                ui.label(RichText::new(mode).color(t.muted).font(font(W::Regular, 12.0)));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let text = if self.settings_open { "Done" } else { "Settings" };
                    if ui.button(text).clicked() {
                        self.settings_open = !self.settings_open;
                        self.billing = None;
                    }
                });
            });
            ui.add_space(10.0);
            if self.signed_out {
                ui.colored_label(t.love, "Soroi Time refused this computer's token. Connect again in Settings.");
            }
            if let Some(e) = &self.error {
                ui.colored_label(t.love, e);
            }
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                if self.settings_open {
                    self.settings_view(ui, &t);
                    return;
                }
                let Some(state) = self.state.clone() else {
                    ui.label(RichText::new("Loading…").color(t.muted));
                    return;
                };
                self.timer_card(ui, &t, &state);
                self.recent(ui, &t, &state);
                self.today(ui, &t, &state);
            });
        });
        self.bug.show(&ctx, &t);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.applied.unwrap_or(Theme::MAIN).base.to_normalized_gamma_f32()
    }
}
