use chrono::{Duration, NaiveDate, NaiveTime};
use eframe::egui::{
    Align2, CornerRadius, CursorIcon, Rect, ScrollArea, Sense, Stroke, Ui, pos2, vec2,
};

use crate::app::App;
use crate::expand::Instance;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W};

const ROW_H: f32 = 48.0;
const CHIP_H: f32 = 24.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, list: &[Instance]) {
    let day = app.selected;
    let items: Vec<&Instance> = list.iter().filter(|i| i.on(day)).collect();
    day_header(ui, t, app, day, items.len());
    ui.add_space(4.0);
    if items.is_empty() {
        empty(ui, t, app, list, day);
        return;
    }
    let now = app.now;
    let mut edit = None;
    let mut toggle = None;
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            for i in &items {
                let hue = app
                    .settings
                    .calendars
                    .get(i.cal)
                    .map(|c| c.hue.color(t))
                    .unwrap_or(t.subtle);
                let cal = app
                    .settings
                    .calendars
                    .get(i.cal)
                    .map(|c| app.display_name(c))
                    .unwrap_or_default();
                let hint = app.click_hint(i);
                let sense = if hint.is_some() {
                    Sense::click()
                } else {
                    Sense::hover()
                };
                if i.all_day
                    || (i.start <= day.and_time(NaiveTime::MIN)
                        && i.end >= day.and_time(NaiveTime::MIN) + Duration::days(1))
                {
                    let (r, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), CHIP_H), sense);
                    parts::tag(ui.painter(), t, r, &i.title, hue);
                    if hint.is_some() && resp.clicked() {
                        edit = Some(i.uid.clone());
                    }
                    if let Some(m) = task_mark(ui, t, r, i) {
                        toggle = Some(m);
                    }
                    hover_card(resp, i, &cal, hint);
                    continue;
                }
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), sense);
                row(ui, t, r, i, day, now, hue, resp.hovered());
                if hint.is_some() && resp.clicked() {
                    edit = Some(i.uid.clone());
                }
                if let Some(m) = task_mark(ui, t, r, i) {
                    toggle = Some(m);
                }
                hover_card(resp, i, &cal, hint);
            }
        });
    if let Some((uid, done)) = toggle {
        app.set_task_done(&uid, done);
    } else if let Some(uid) = edit {
        app.click_event(&uid);
    }
}

/// The round check mark at the right of a task from Notes. A click gives the task and its new state.
fn task_mark(ui: &Ui, t: &Theme, r: Rect, i: &Instance) -> Option<(String, bool)> {
    let done = i.done?;
    let hit = Rect::from_center_size(pos2(r.max.x - 18.0, r.center().y), vec2(24.0, 24.0));
    let resp = ui
        .interact(
            hit,
            ui.scope_id().with(("task", &i.uid, i.start)),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(if done {
            "Open it again"
        } else {
            "Mark it done"
        });
    let p = ui.painter();
    if done {
        p.circle_filled(hit.center(), 8.0, t.iris);
        parts::icon(p, hit.center(), Icon::Check, 12.0, t.on_accent(t.iris));
    } else {
        let c = if resp.hovered() { t.iris } else { t.muted };
        p.circle_stroke(hit.center(), 7.5, Stroke::new(1.5, c));
    }
    resp.clicked().then(|| (i.uid.clone(), !done))
}

fn day_header(ui: &mut Ui, t: &Theme, app: &mut App, day: NaiveDate, count: usize) {
    let full = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(full, 24.0), Sense::hover());
    let can_add = app.can_add();
    let r = if can_add {
        let add = Rect::from_min_size(pos2(row.max.x - 24.0, row.min.y), vec2(24.0, 24.0));
        let resp = ui
            .interact(add, ui.scope_id().with("add-event"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("New event  N");
        if resp.hovered() {
            ui.painter()
                .rect_filled(add, CornerRadius::same(6), t.surface);
        }
        parts::icon(
            ui.painter(),
            add.center(),
            Icon::Plus,
            13.0,
            if resp.hovered() { t.text } else { t.subtle },
        );
        if resp.clicked() {
            app.new_event();
        }
        Rect::from_min_max(row.min, pos2(add.min.x - 8.0, row.max.y))
    } else {
        row
    };
    let p = ui.painter();
    let today = app.now.date();
    let name = match (day - today).num_days() {
        0 => format!("Today, {}", day.format("%-d %B")),
        1 => format!("Tomorrow, {}", day.format("%-d %B")),
        -1 => format!("Yesterday, {}", day.format("%-d %B")),
        _ => day.format("%A, %-d %B").to_string(),
    };
    parts::text(
        p,
        r.left_center(),
        Align2::LEFT_CENTER,
        &name,
        W::SemiBold,
        14.0,
        t.text,
    );
    let note = match count {
        0 => String::new(),
        1 => "1 event".into(),
        n => format!("{n} events"),
    };
    parts::text(
        p,
        r.right_center(),
        Align2::RIGHT_CENTER,
        &note,
        W::Medium,
        11.0,
        t.muted,
    );
}

#[allow(clippy::too_many_arguments)]
fn row(
    ui: &Ui,
    t: &Theme,
    r: Rect,
    i: &Instance,
    day: NaiveDate,
    now: chrono::NaiveDateTime,
    hue: eframe::egui::Color32,
    hovered: bool,
) {
    let p = ui.painter();
    let live = i.start <= now && now < i.end;
    let past = match i.done {
        Some(done) => done,
        None => i.end <= now,
    };
    if live {
        p.rect_filled(r, CornerRadius::same(8), Theme::tint(hue, 0.12));
    } else if hovered {
        p.rect_filled(r, CornerRadius::same(8), t.surface);
    }
    let fade = |c: eframe::egui::Color32| if past { c.gamma_multiply(0.5) } else { c };
    let bar = Rect::from_min_size(
        pos2(r.min.x + 6.0, r.min.y + 8.0),
        vec2(3.0, r.height() - 16.0),
    );
    p.rect_filled(bar, CornerRadius::same(2), fade(hue));

    // A time outside this day shows as an arrow: the event began before it or ends after it.
    let midnight = day.and_time(NaiveTime::MIN);
    let start = if i.start < midnight {
        "←".to_string()
    } else {
        i.start.format("%H:%M").to_string()
    };
    let end = if i.end > midnight + Duration::days(1) {
        "→".to_string()
    } else {
        i.end.format("%H:%M").to_string()
    };
    let tx = r.min.x + 18.0;
    parts::text(
        p,
        pos2(tx, r.min.y + 16.0),
        Align2::LEFT_CENTER,
        &start,
        W::MonoMedium,
        12.0,
        fade(t.text),
    );
    if i.end > i.start {
        parts::text(
            p,
            pos2(tx, r.min.y + 33.0),
            Align2::LEFT_CENTER,
            &end,
            W::Mono,
            11.0,
            fade(t.muted),
        );
    }

    let x = tx + 56.0;
    let right_pad = match () {
        _ if i.done.is_some() => 40.0,
        _ if live => 60.0,
        _ => 8.0,
    };
    let max = r.max.x - x - right_pad;
    let has_loc = !i.location.is_empty();
    let title_y = if has_loc {
        r.min.y + 16.0
    } else {
        r.center().y
    };
    let title = parts::fit(p, &i.title, W::SemiBold, 13.0, max);
    parts::text(
        p,
        pos2(x, title_y),
        Align2::LEFT_CENTER,
        &title,
        W::SemiBold,
        13.0,
        fade(t.text),
    );
    if has_loc {
        let place = i.location.lines().next().unwrap_or_default();
        parts::icon(
            p,
            pos2(x + 5.0, r.min.y + 33.0),
            Icon::Pin,
            11.0,
            fade(t.muted),
        );
        let place = parts::fit(p, place, W::Medium, 11.0, max - 14.0);
        parts::text(
            p,
            pos2(x + 14.0, r.min.y + 33.0),
            Align2::LEFT_CENTER,
            &place,
            W::Medium,
            11.0,
            fade(t.muted),
        );
    }
    if live && i.done.is_none() {
        let tag = Rect::from_min_size(pos2(r.max.x - 56.0, r.center().y - 10.0), vec2(48.0, 20.0));
        parts::tag(p, t, tag, "Now", hue);
    }
}

pub fn hover_card(resp: eframe::egui::Response, i: &Instance, cal: &str, hint: Option<&str>) {
    let when = if i.all_day {
        let last = i.end.date() - Duration::days(1);
        if last == i.start.date() {
            "Any time".to_string()
        } else {
            format!("{} – {}", i.start.format("%-d %b"), last.format("%-d %b"))
        }
    } else if i.start == i.end {
        i.start.format("%H:%M").to_string()
    } else if i.start.date() == i.end.date() {
        format!("{} – {}", i.start.format("%H:%M"), i.end.format("%H:%M"))
    } else {
        format!(
            "{} – {}",
            i.start.format("%-d %b %H:%M"),
            i.end.format("%-d %b %H:%M")
        )
    };
    let mut text = format!("{}\n{when} · {cal}", i.title);
    if !i.location.is_empty() {
        text.push_str(&format!("\n{}", i.location));
    }
    if !i.description.is_empty() {
        let d: String = i.description.chars().take(400).collect();
        text.push_str(&format!("\n\n{d}"));
    }
    if i.alarm.is_some() {
        text.push_str("\nReminder on");
    }
    if let Some(hint) = hint {
        text.push_str(&format!("\n\n{hint}"));
        resp.on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(text);
    } else {
        resp.on_hover_text(text);
    }
}

fn empty(ui: &mut Ui, t: &Theme, app: &mut App, list: &[Instance], day: NaiveDate) {
    let p = ui.painter().clone();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    parts::text(
        &p,
        r.left_center(),
        Align2::LEFT_CENTER,
        "Nothing planned",
        W::Medium,
        13.0,
        t.muted,
    );
    if app.can_add() {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        if resp.hovered() {
            p.rect_filled(r, CornerRadius::same(6), t.surface);
        }
        parts::icon(
            &p,
            pos2(r.min.x + 7.0, r.center().y),
            Icon::Plus,
            11.0,
            t.iris,
        );
        parts::text(
            &p,
            pos2(r.min.x + 18.0, r.center().y),
            Align2::LEFT_CENTER,
            "Add an event",
            W::Medium,
            12.0,
            if resp.hovered() { t.text } else { t.subtle },
        );
        if resp.clicked() {
            app.new_event();
        }
    }
    let after = day.and_time(NaiveTime::MIN) + Duration::days(1);
    let Some(next) = list.iter().find(|i| i.start >= after) else {
        return;
    };
    let label = format!("Next: {} · {}", next.start.format("%a %-d %b"), next.title);
    let label = parts::fit(&p, &label, W::Medium, 12.0, ui.available_width() - 16.0);
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hue = app
        .settings
        .calendars
        .get(next.cal)
        .map(|c| c.hue.color(t))
        .unwrap_or(t.subtle);
    if resp.hovered() {
        p.rect_filled(r, CornerRadius::same(6), t.surface);
    }
    p.circle_filled(pos2(r.min.x + 6.0, r.center().y), 3.0, hue);
    parts::text(
        &p,
        pos2(r.min.x + 16.0, r.center().y),
        Align2::LEFT_CENTER,
        &label,
        W::Medium,
        12.0,
        t.subtle,
    );
    if resp.clicked() {
        app.go(next.start.date());
    }
}
