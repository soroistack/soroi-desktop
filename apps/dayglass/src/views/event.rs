use eframe::egui::{Align, Key, Layout, RichText, ScrollArea, Sense, TextEdit, Ui, vec2};

use crate::app::{App, View};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};
use crate::views;

/// Minutes before the start. A whole day reminds at 09:00.
const LEADS: [(u32, &str); 4] = [
    (0, "At start"),
    (10, "10 min"),
    (60, "1 hour"),
    (1440, "1 day"),
];
const DAY_LEADS: [(u32, &str); 2] = [(0, "On the day, 09:00"), (1440, "The day before")];

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let editing = app.event.uid.is_some();
    let remote = crate::soroi::is_soroi(&app.event.cal);
    let targets = app.writable_calendars();
    let cal_name = targets
        .iter()
        .find(|(url, _)| *url == app.event.cal || (!remote && crate::local::is_local(url)))
        .map_or(crate::local::NAME.to_string(), |(_, name)| name.clone());
    let saving = app.saving;
    let can_make_task = app.can_make_task();
    ui.horizontal(|ui| {
        views::title(
            ui,
            t,
            if editing { "Edit event" } else { "New event" },
            &cal_name,
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if parts::icon_button(ui, t, Icon::X, false)
                .on_hover_text("Back  Esc")
                .clicked()
            {
                app.view = View::Month;
            }
        });
    });
    ui.add_space(10.0);
    let footer_h = 30.0;
    let h = (ui.available_height() - footer_h).max(120.0);
    let mut save = false;
    let mut delete = false;
    let mut make_task = false;
    ui.allocate_ui(vec2(ui.available_width(), h), |ui| {
        ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            let f = &mut app.event;
            let label = |ui: &mut Ui, s: &str| {
                ui.label(RichText::new(s).font(font(W::SemiBold, 12.0)).color(t.subtle));
            };
            let field = |ui: &mut Ui, s: &mut String, hint: &str, width: f32| {
                ui.add(
                    TextEdit::singleline(s)
                        .hint_text(RichText::new(hint).color(t.muted))
                        .font(font(W::Medium, 13.0))
                        .desired_width(width)
                        .margin(vec2(10.0, 8.0)),
                )
            };
            let title = field(ui, &mut f.title, "Title", f32::INFINITY);
            // Read before the form asks for focus again, or Enter in the title goes unseen.
            let mut enter = title.lost_focus();
            if !editing && !enter && ui.memory(|m| m.focused().is_none()) {
                title.request_focus();
            }
            if !editing && !targets.is_empty() {
                ui.add_space(4.0);
                label(ui, "Calendar");
                ui.horizontal_wrapped(|ui| {
                    for (url, name) in &targets {
                        let on = *url == f.cal || (!remote && crate::local::is_local(url));
                        let kind = if on { Btn::Secondary } else { Btn::Ghost };
                        if parts::button(ui, t, name, kind, None).clicked() {
                            f.cal = url.clone();
                        }
                    }
                });
            }
            ui.add_space(4.0);
            label(ui, "Date");
            ui.horizontal(|ui| {
                enter |= crate::views::segments::date(ui, t, "date", &mut f.date);
                if let Ok(d) = chrono::NaiveDate::parse_from_str(&f.date, "%Y-%m-%d") {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(d.format("%A").to_string())
                            .font(font(W::Medium, 13.0))
                            .color(t.subtle),
                    );
                }
            });
            ui.horizontal(|ui| {
                if parts::switch(ui, t, f.all_day).clicked() {
                    f.all_day = !f.all_day;
                }
                ui.add_space(4.0);
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                let label = parts::text(ui.painter(), r.left_center(), eframe::egui::Align2::LEFT_CENTER, "Any time", W::Medium, 13.0, t.subtle);
                parts::text(ui.painter(), eframe::egui::pos2(label.max.x + 8.0, r.center().y), eframe::egui::Align2::LEFT_CENTER, "No set time, shows at the top of the day", W::Regular, 12.0, t.muted);
            });
            if !f.all_day {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        label(ui, "Starts");
                        enter |= crate::views::segments::time(ui, t, "start", &mut f.start);
                    });
                    ui.add_space(8.0);
                    ui.vertical(|ui| {
                        label(ui, "Ends");
                        enter |= crate::views::segments::time(ui, t, "end", &mut f.end);
                    });
                });
            }
            // Soroi has no reminders yet, so they stay with events on this computer.
            if !remote { ui.horizontal(|ui| {
                if parts::switch(ui, t, f.remind.is_some()).clicked() {
                    f.remind = if f.remind.is_some() { None } else { Some(0) };
                }
                ui.add_space(4.0);
                let (r, _) = ui.allocate_exact_size(vec2(80.0, 24.0), Sense::hover());
                parts::text(ui.painter(), r.left_center(), eframe::egui::Align2::LEFT_CENTER, "Remind me", W::Medium, 13.0, t.subtle);
            });
            if let Some(lead) = f.remind {
                let leads: &[(u32, &str)] = if f.all_day { &DAY_LEADS } else { &LEADS };
                let shown = if leads.iter().any(|l| l.0 == lead) { lead } else { 0 };
                ui.horizontal(|ui| {
                    for (minutes, name) in leads {
                        let kind = if shown == *minutes { Btn::Secondary } else { Btn::Ghost };
                        if parts::button(ui, t, name, kind, None).clicked() {
                            f.remind = Some(*minutes);
                        }
                    }
                });
            } }
            ui.add_space(4.0);
            label(ui, "Notes");
            ui.add(
                TextEdit::multiline(&mut f.notes)
                    .hint_text(RichText::new("Optional").color(t.muted))
                    .font(font(W::Regular, 13.0))
                    .desired_width(f32::INFINITY)
                    .desired_rows(3)
                    .margin(vec2(10.0, 8.0)),
            );
            save |= enter && ui.input(|i| i.key_pressed(Key::Enter));
            if let Some(e) = &f.error {
                ui.label(RichText::new(e).font(font(W::Medium, 12.0)).color(t.love));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let text = if saving { "Saving…" } else if editing { "Save" } else { "Add event" };
                save |= parts::button(ui, t, text, Btn::Primary, None).clicked() && !saving;
                if parts::button(ui, t, "Cancel", Btn::Ghost, None).clicked() {
                    app.view = View::Month;
                }
                if can_make_task {
                    make_task = parts::button(ui, t, "Make it a task", Btn::Ghost, None)
                        .on_hover_text("Moves it to Soroi Notes as an open task")
                        .clicked()
                        && !saving;
                }
                if editing {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let f = &mut app.event;
                        if f.confirm_delete {
                            delete = parts::button(ui, t, "Delete", Btn::Primary, None).clicked();
                            if parts::button(ui, t, "Keep", Btn::Ghost, None).clicked() {
                                f.confirm_delete = false;
                            }
                        } else if parts::button(ui, t, "Delete", Btn::Secondary, None).clicked() {
                            f.confirm_delete = true;
                        }
                    });
                }
            });
            ui.add_space(10.0);
            let note = if remote {
                "Saved in Soroi Calendar, so it shows on the web and your other devices too. A change to a repeating event changes the whole series."
            } else {
                "Events you add here stay on this computer. Dayglass keeps them in local.ics in its data folder."
            };
            ui.label(
                RichText::new(note)
                    .font(font(W::Regular, 12.0))
                    .color(t.muted),
            );
        });
    });
    if save {
        app.save_event();
    }
    if delete {
        app.delete_event();
    }
    if make_task {
        app.make_task();
    }
    ui.add_space(8.0);
    views::footer(ui, t, app, &[("Enter", "save"), ("Esc", "back")]);
}
