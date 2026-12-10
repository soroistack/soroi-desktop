//! The main page: the running timer, the start field, the work to start again and today's entries.

use chrono::{DateTime, Utc};
use eframe::egui::{
    self, Align, Align2, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, Popup, RichText, Sense, Ui, pos2,
    vec2,
};

use super::{Lead, card, field, menu_frame, menu_row, section_head};
use crate::app::App;
use crate::backend::Cmd;
use crate::model::{Entry, State, Work, clock, hours, local_time, project_color};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font, motion};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let Some(state) = app.state.clone() else {
        ui.label(RichText::new("Loading…").font(font(W::Medium, 13.0)).color(t.muted));
        return;
    };
    if let Some(run) = &state.running {
        running(ui, t, app, &state, run);
    }
    start(ui, t, app, &state);
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        recent(ui, t, app, &state);
        today(ui, t, app, &state);
        week(ui, t, app, &state);
    });
}

fn work_name(description: &str) -> &str {
    if description.is_empty() { "No description" } else { description }
}

fn project_name(state: &State, id: Option<&str>) -> String {
    match state.project(id) {
        Some(p) => match &p.client {
            Some(c) => format!("{} · {c}", p.name),
            None => p.name.clone(),
        },
        None => "No project".to_string(),
    }
}

fn dot_color(t: &Theme, state: &State, id: Option<&str>) -> egui::Color32 {
    state.project(id).map_or(t.muted, |p| project_color(&p.color))
}

/// The running timer on a foam-tinted card: what, which project, since when, the clock and Stop.
fn running(ui: &mut Ui, t: &Theme, app: &mut App, state: &State, run: &Entry) {
    let fill = t.surface.lerp_to_gamma(t.foam, if t.dark { 0.09 } else { 0.14 });
    let foam = t.readable(t.foam, fill);
    card(t).fill(fill).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 4.0;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
        let p = ui.painter();
        let tag = parts::tag(p, t, r.right_center(), "Running", t.foam);
        let what = work_name(&run.description);
        parts::line(p, r.left_center(), what, W::SemiBold, 17.0, t.text, tag.min.x - r.min.x - 10.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
        let p = ui.painter();
        p.circle_filled(pos2(r.min.x + 4.0, r.center().y), 4.0, dot_color(t, state, run.project_id.as_deref()));
        let line = format!("{} · since {}", project_name(state, run.project_id.as_deref()), local_time(run.started_at));
        parts::line(p, pos2(r.min.x + 14.0, r.center().y), &line, W::Medium, 12.0, t.subtle, r.width() - 14.0);
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let now = app.now();
            ui.label(RichText::new(clock(run.length_ms(now))).font(font(W::MonoMedium, 30.0)).color(foam));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if parts::sized_button(ui, t, "Stop", Btn::Danger, Some(Icon::Stop), Some("Ctrl S"), 34.0).clicked() {
                    app.send(Cmd::Stop);
                }
            });
        });
    });
}

/// The description field, the project picker and Start. While a timer runs, Start switches to the new work.
fn start(ui: &mut Ui, t: &Theme, app: &mut App, state: &State) {
    card(t).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 10.0;
        let hint = if state.running.is_some() { "Switch to something else" } else { "What are you working on?" };
        let mut focus = std::mem::take(&mut app.focus_field) && app.new_project.is_none();
        let desc = field(ui, t, Id::unique("description"), &mut app.description, hint, &mut focus);
        let enter = desc.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if app.new_project.is_some() {
            new_project(ui, t, app);
            return;
        }
        ui.horizontal(|ui| {
            project_picker(ui, t, app, state);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let primary = parts::sized_button(ui, t, "Start", Btn::Primary, Some(Icon::Play), Some("Enter"), 34.0);
                if primary.clicked() || enter {
                    app.start_typed();
                }
            });
        });
        if app.soroi && state.projects.is_empty() {
            ui.label(RichText::new("Your workspace has no projects yet.").font(font(W::Medium, 12.0)).color(t.muted));
        }
    });
}

/// A chip with the chosen project. A click opens the list.
fn project_picker(ui: &mut Ui, t: &Theme, app: &mut App, state: &State) {
    let name = state.project(app.project.as_deref()).map_or("No project".to_string(), |p| p.name.clone());
    let color = dot_color(t, state, app.project.as_deref());
    let p = ui.painter().clone();
    let max = ui.available_width() - 130.0;
    let tw = parts::text_size(&p, &name, W::Medium, 13.0).x.min(max - 52.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(tw + 52.0, 34.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&resp));
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered() || open);
    p.rect_filled(rect, CornerRadius::same(8), t.overlay.lerp_to_gamma(t.hl_med, hover));
    p.circle_filled(pos2(rect.min.x + 16.0, rect.center().y), 4.0, color);
    parts::line(&p, pos2(rect.min.x + 28.0, rect.center().y), &name, W::Medium, 13.0, t.text, tw);
    parts::icon(&p, pos2(rect.max.x - 14.0, rect.center().y), Icon::Chevron, 12.0, t.subtle);
    let mut make_new = false;
    Popup::menu(&resp).frame(menu_frame(t)).gap(6.0).width(260.0).show(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
            if menu_row(ui, t, Lead::Dot(t.muted), "No project", None, app.project.is_none()).clicked() {
                app.project = None;
            }
            for pr in &state.projects {
                let chosen = app.project.as_deref() == Some(pr.id.as_str());
                if menu_row(ui, t, Lead::Dot(project_color(&pr.color)), &pr.name, pr.client.as_deref(), chosen).clicked() {
                    app.project = Some(pr.id.clone());
                }
            }
            if !app.soroi && menu_row(ui, t, Lead::Icon(Icon::Plus), "New project…", None, false).clicked() {
                make_new = true;
            }
        });
    });
    if make_new {
        app.new_project = Some(String::new());
    }
}

/// Names a project on this computer. Enter or Add saves it, Esc goes back.
fn new_project(ui: &mut Ui, t: &Theme, app: &mut App) {
    let mut done = None;
    ui.horizontal(|ui| {
        let w = ui.available_width();
        ui.allocate_ui_with_layout(vec2(w - 150.0, 38.0), Layout::left_to_right(Align::Center), |ui| {
            let name = app.new_project.get_or_insert_default();
            let mut focus = name.is_empty() && !ui.memory(|m| m.has_focus(Id::unique("new-project")));
            let r = field(ui, t, Id::unique("new-project"), name, "New project name", &mut focus);
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                done = Some(true);
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if parts::sized_button(ui, t, "Add", Btn::Primary, Some(Icon::Plus), None, 34.0).clicked() {
                done = Some(true);
            }
            if parts::sized_button(ui, t, "Cancel", Btn::Ghost, None, None, 34.0).clicked() {
                done = Some(false);
            }
        });
    });
    if let Some(add) = done {
        let name = app.new_project.take().unwrap_or_default();
        if add && !name.trim().is_empty() {
            app.send(Cmd::AddProject(name.trim().to_string()));
        }
        app.focus_field = true;
    }
}

/// The latest work, one click (or Ctrl and its number) each.
fn recent(ui: &mut Ui, t: &Theme, app: &mut App, state: &State) {
    let list: Vec<Work> = crate::tray_menu::startable(state);
    if list.is_empty() {
        return;
    }
    ui.add_space(6.0);
    section_head(ui, t, "Start again", None);
    ui.spacing_mut().item_spacing.y = 2.0;
    for (n, work) in list.iter().enumerate() {
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
        let p = ui.painter();
        if hover > 0.0 {
            p.rect_filled(rect, CornerRadius::same(8), t.surface.gamma_multiply(hover));
        }
        let cy = rect.center().y;
        p.circle_filled(pos2(rect.min.x + 12.0, cy), 4.0, dot_color(t, state, work.project_id.as_deref()));
        let w = rect.width() - 28.0 - 64.0;
        parts::line(p, pos2(rect.min.x + 26.0, cy - 8.0), work_name(&work.description), W::Medium, 13.5, t.text, w);
        let project = project_name(state, work.project_id.as_deref());
        parts::line(p, pos2(rect.min.x + 26.0, cy + 9.0), &project, W::Regular, 11.5, t.subtle, w);
        if resp.hovered() {
            parts::icon(p, pos2(rect.max.x - 18.0, cy), Icon::Play, 13.0, t.iris);
        } else {
            parts::kbd(p, t, pos2(rect.max.x - 8.0, cy), &parts::key_hint(&format!("Ctrl {}", n + 1)));
        }
        if resp.clicked() {
            app.start(work.description.clone(), work.project_id.clone());
        }
    }
    ui.spacing_mut().item_spacing.y = 8.0;
}

fn today(ui: &mut Ui, t: &Theme, app: &mut App, state: &State) {
    let now = app.now();
    ui.add_space(10.0);
    section_head(ui, t, "Today", Some(&hours(state.today_ms(now))));
    if state.today.is_empty() {
        ui.label(RichText::new("Nothing yet today.").font(font(W::Medium, 12.5)).color(t.muted));
        return;
    }
    ui.spacing_mut().item_spacing.y = 2.0;
    for e in &state.today {
        entry_row(ui, t, state, e, now);
    }
    ui.spacing_mut().item_spacing.y = 8.0;
}

fn entry_row(ui: &mut Ui, t: &Theme, state: &State, e: &Entry, now: DateTime<Utc>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 42.0), Sense::hover());
    let p = ui.painter();
    let cy = rect.center().y;
    p.circle_filled(pos2(rect.min.x + 12.0, cy), 4.0, dot_color(t, state, e.project_id.as_deref()));
    let w = rect.width() - 26.0 - 110.0;
    parts::line(p, pos2(rect.min.x + 26.0, cy - 8.0), work_name(&e.description), W::Medium, 13.0, t.text, w);
    let project = project_name(state, e.project_id.as_deref());
    parts::line(p, pos2(rect.min.x + 26.0, cy + 9.0), &project, W::Regular, 11.5, t.subtle, w);
    let len = if e.ended_at.is_none() { t.readable(t.foam, t.base) } else { t.text };
    parts::text(p, pos2(rect.max.x - 8.0, cy - 8.0), Align2::RIGHT_CENTER, &hours(e.length_ms(now)), W::MonoMedium, 13.0, len);
    let end = e.ended_at.map_or("now".to_string(), local_time);
    let span = format!("{}–{end}", local_time(e.started_at));
    parts::text(p, pos2(rect.max.x - 8.0, cy + 9.0), Align2::RIGHT_CENTER, &span, W::Mono, 11.0, t.muted);
}

/// The week's total, the billed total when it differs, and Fix times.
fn week(ui: &mut Ui, t: &Theme, app: &mut App, state: &State) {
    let now = app.now();
    ui.add_space(10.0);
    Frame::NONE.fill(t.surface).corner_radius(10).inner_margin(Margin::symmetric(14, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            stat(ui, t, "This week", &hours(state.week_ms(now)), t.text);
            if let Some(billed) = state.billed_ms(now).filter(|b| *b != state.week_ms(now)) {
                ui.add_space(14.0);
                stat(ui, t, "Billed", &hours(billed), t.readable(t.iris, t.surface));
            }
            if state.rule.is_set() && !app.confirm_fix {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let tip = format!("{}. Ends of this week's short entries move later. Starts stay.", state.rule.text());
                    if parts::button(ui, t, "Fix times", Btn::Secondary, Some(Icon::Wand), None).on_hover_text(tip).clicked() {
                        app.confirm_fix = true;
                        app.notice = None;
                    }
                });
            }
        });
        if app.confirm_fix {
            ui.add_space(4.0);
            super::note(ui, t, &format!("{}. Make this week's short entries that long? Starts stay.", state.rule.text()));
            ui.horizontal(|ui| {
                if parts::button(ui, t, "Fix times", Btn::Primary, Some(Icon::Check), None).clicked() {
                    app.fix_times();
                }
                if parts::button(ui, t, "Cancel", Btn::Ghost, None, Some("Esc")).clicked() {
                    app.confirm_fix = false;
                }
            });
        }
        if let Some(n) = &app.notice {
            ui.label(RichText::new(n).font(font(W::Medium, 12.0)).color(t.readable(t.foam, t.surface)));
        }
    });
}

fn stat(ui: &mut Ui, t: &Theme, name: &str, value: &str, color: egui::Color32) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.label(RichText::new(name).font(font(W::Medium, 11.5)).color(t.subtle));
        ui.label(RichText::new(value).font(font(W::MonoMedium, 19.0)).color(color));
    });
}
