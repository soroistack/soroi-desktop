use chrono::NaiveDate;
use eframe::egui::{Align, Layout, RichText, Ui};

use crate::app::{App, View};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};
use crate::views;

/// A task from Soroi Notes. Its text and date are edited in Notes.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    // Gone after a sync: done elsewhere, deleted, or made an event.
    let Some(task) = app.soroi.task(&app.task).cloned() else {
        app.view = View::Month;
        return;
    };
    let home = app.soroi.home().map(|c| c.name.clone());
    let saving = app.saving;
    ui.horizontal(|ui| {
        views::title(ui, t, "Task", "Soroi Notes");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if parts::icon_button(ui, t, Icon::X, false)
                .on_hover_text("Back  Esc")
                .clicked()
            {
                app.view = View::Month;
            }
        });
    });
    ui.add_space(14.0);
    ui.label(
        RichText::new(&task.title)
            .font(font(W::Bold, 16.0))
            .color(t.text),
    );
    ui.add_space(2.0);
    let (when, color) = if task.late {
        (format!("Late, due {}", when_text(&task.when)), t.love)
    } else {
        (when_text(&task.when), t.subtle)
    };
    ui.label(RichText::new(when).font(font(W::Medium, 13.0)).color(color));
    ui.add_space(14.0);
    let mut done = None;
    let mut to_event = false;
    ui.horizontal(|ui| {
        if let Some(d) = task.done {
            let label = if d { "Open it again" } else { "Mark done" };
            if parts::button(ui, t, label, Btn::Primary, Some(Icon::Check)).clicked() && !saving {
                done = Some(!d);
            }
        }
        if home.is_some() {
            let label = if saving {
                "Saving…"
            } else {
                "Make it an event"
            };
            to_event = parts::button(ui, t, label, Btn::Secondary, None).clicked() && !saving;
        }
        if parts::button(ui, t, "Open in Notes", Btn::Ghost, None).clicked() {
            app.open_task();
        }
    });
    if let Some(e) = &app.event.error {
        ui.add_space(6.0);
        ui.label(RichText::new(e).font(font(W::Medium, 12.0)).color(t.love));
    }
    ui.add_space(10.0);
    if let Some(home) = &home {
        ui.label(
            RichText::new(format!(
                "As an event it goes to {home}. A page with text on it stays in Notes."
            ))
            .font(font(W::Regular, 12.0))
            .color(t.muted),
        );
    }
    if let Some(d) = done {
        app.set_task_done(&crate::notes::soroi_uid(&task.page_id), d);
    }
    if to_event {
        app.make_event();
    }
    ui.add_space(ui.available_height() - 30.0);
    views::footer(ui, t, app, &[("Esc", "back")]);
}

/// "Monday 14 December, 09:30", or the first and last day of a longer page.
fn when_text(w: &serde_json::Value) -> String {
    let day = |k: &str| w[k].as_str().and_then(|d| d.parse::<NaiveDate>().ok());
    let Some(first) = day("date") else {
        return String::new();
    };
    let mut text = first.format("%A %-d %B").to_string();
    if let Some(time) = w["time"].as_str() {
        text.push_str(&format!(", {time}"));
        if let Some(end) = w["endTime"].as_str() {
            text.push_str(&format!(" to {end}"));
        }
    } else if let Some(last) = day("endDate").filter(|l| *l > first) {
        text.push_str(&format!(" to {}", last.format("%A %-d %B")));
    }
    text
}
