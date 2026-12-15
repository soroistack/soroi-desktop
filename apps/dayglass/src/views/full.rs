//! The full window: a large month with the events in its day cells, and the selected day beside it.

use chrono::{Datelike, Duration, NaiveDate, NaiveTime, Weekday};
use eframe::egui::{
    Align2, CornerRadius, CursorIcon, Painter, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder,
    pos2, vec2,
};

use crate::app::{App, View};
use crate::expand::Instance;
use crate::theme::parts;
use crate::theme::{Theme, W};
use crate::views::{self, agenda, month};

const SIDE_W: f32 = 340.0;
const GAP: f32 = 20.0;
const HEAD_H: f32 = 26.0;
const WEEK_W: f32 = 30.0;
const CHIP_H: f32 = 18.0;
const CHIP_GAP: f32 = 2.0;
/// Where the chips start in a cell, under the day number.
const CHIPS_Y: f32 = 29.0;
/// Narrower chips leave out the start time, so the title fits. The agenda has the time.
const TIME_W: f32 = 150.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, list: &[Instance]) {
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let split = rect.max.x - SIDE_W;
    let left = Rect::from_min_max(rect.min, pos2(split - GAP, rect.max.y));
    let right = Rect::from_min_max(pos2(split, rect.min.y), rect.max);
    ui.painter().vline(
        split - GAP / 2.0,
        rect.y_range(),
        Stroke::new(1.0, t.hl_med),
    );
    ui.scope_builder(UiBuilder::new().max_rect(left), |ui| {
        month::header(ui, t, app);
        ui.add_space(8.0);
        grid(ui, t, app, list);
    });
    ui.scope_builder(UiBuilder::new().max_rect(right), |ui| match app.view {
        View::Month => side(ui, t, app, list),
        View::Calendars => views::calendars::show(ui, t, app),
        View::Event => views::event::show(ui, t, app),
        View::Task => views::task::show(ui, t, app),
    });
}

fn side(ui: &mut Ui, t: &Theme, app: &mut App, list: &[Instance]) {
    let h = (ui.available_height() - 30.0).max(80.0);
    ui.allocate_ui(vec2(ui.available_width(), h), |ui| {
        ui.set_min_height(h);
        agenda::show(ui, t, app, list);
    });
    ui.add_space(8.0);
    views::footer(ui, t, app, &[("N", "new"), ("T", "today"), ("R", "sync")]);
}

fn grid(ui: &mut Ui, t: &Theme, app: &mut App, list: &[Instance]) {
    let weeks = app.settings.week_numbers;
    let week_w = if weeks { WEEK_W } else { 0.0 };
    let full = ui.available_width();
    let cell_w = (full - week_w) / 7.0;
    let (head, _) = ui.allocate_exact_size(vec2(full, HEAD_H), Sense::hover());
    let p = ui.painter().clone();
    for (i, name) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
        .iter()
        .enumerate()
    {
        let x = head.min.x + week_w + cell_w * i as f32 + 10.0;
        let c = if i >= 5 { t.muted } else { t.subtle };
        let at = pos2(x, head.center().y);
        parts::text(&p, at, Align2::LEFT_CENTER, name, W::SemiBold, 12.0, c);
    }

    let (area, resp) = ui.allocate_exact_size(vec2(full, ui.available_height()), Sense::hover());
    month::scroll(ui, &resp, app);
    let cell_h = area.height() / 6.0;
    let start = app.grid_start();
    for row in 0..6 {
        let y = area.min.y + cell_h * row as f32;
        let monday = start + Duration::days(row * 7);
        if weeks {
            let at = pos2(area.min.x + 2.0, y + 16.0);
            let wk = monday.iso_week().week().to_string();
            let c = t.muted.gamma_multiply(0.8);
            parts::text(&p, at, Align2::LEFT_CENTER, &wk, W::Mono, 11.0, c);
        }
        for col in 0..7 {
            let x = area.min.x + week_w + cell_w * col as f32;
            let r = Rect::from_min_size(pos2(x, y), vec2(cell_w, cell_h)).shrink(2.0);
            cell(ui, &p, t, app, list, monday + Duration::days(col), r);
        }
    }
}

/// How many chips fit, and whether the last line is needed for "+N more".
fn fit_chips(room: f32, n: usize) -> usize {
    let lines = ((room + CHIP_GAP) / (CHIP_H + CHIP_GAP)).floor().max(0.0) as usize;
    if n <= lines {
        n
    } else {
        lines.saturating_sub(1)
    }
}

fn cell(
    ui: &mut Ui,
    p: &Painter,
    t: &Theme,
    app: &mut App,
    list: &[Instance],
    day: NaiveDate,
    r: Rect,
) {
    let id = ui.scope_id().with(("full-day", day));
    let resp = ui
        .interact(r, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let today = app.now.date();
    let selected = day == app.selected;
    let in_month = day.month() == app.month.month();
    let radius = CornerRadius::same(10);
    let fill = if in_month || selected || resp.hovered() {
        t.surface
    } else {
        t.surface.gamma_multiply(0.4)
    };
    let edge = match () {
        _ if selected => Stroke::new(1.5, t.iris),
        _ if resp.hovered() => Stroke::new(1.0, t.hl_high),
        _ => Stroke::NONE,
    };
    p.rect(r, radius, fill, edge, StrokeKind::Inside);

    let num = pos2(r.min.x + 17.0, r.min.y + 16.0);
    let weekend = matches!(day.weekday(), Weekday::Sat | Weekday::Sun);
    let mut c = if weekend { t.subtle } else { t.text };
    if day == today {
        p.circle_filled(num, 11.0, t.iris);
        c = t.on_accent(t.iris);
    } else if !in_month {
        c = t.muted.gamma_multiply(0.7);
    }
    let label = day.day().to_string();
    parts::text(p, num, Align2::CENTER_CENTER, &label, W::Bold, 13.0, c);

    // Whole days first, as in the agenda of most calendars. The list is sorted by start.
    let mut items: Vec<&Instance> = list.iter().filter(|i| i.on(day)).collect();
    items.sort_by_key(|i| !whole_day(i, day));
    let shown = fit_chips(r.height() - CHIPS_Y - 4.0, items.len());
    let line = |k: usize| {
        let y = r.min.y + CHIPS_Y + k as f32 * (CHIP_H + CHIP_GAP);
        Rect::from_min_size(pos2(r.min.x + 5.0, y), vec2(r.width() - 10.0, CHIP_H))
    };
    let mut open = None;
    for (k, i) in items.iter().take(shown).enumerate() {
        let hint = app.click_hint(i);
        let chip_r = line(k);
        let chip_resp = ui
            .interact(chip_r, id.with(("chip", k)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let cal = app.settings.calendars.get(i.cal);
        let hue = cal.map_or(t.subtle, |c| c.hue.color(t));
        let name = cal.map(|c| app.display_name(c)).unwrap_or_default();
        let over = match i.done {
            Some(done) => done,
            None => i.end <= app.now,
        };
        let past = over || !in_month;
        chip(p, t, chip_r, i, day, hue, past, chip_resp.hovered());
        if chip_resp.clicked() {
            open = Some((hint.is_some(), i.uid.clone()));
        }
        agenda::hover_card(chip_resp, i, &name, hint);
    }
    let rest = items.len() - shown;
    if rest > 0 {
        let at = line(shown).left_center() + vec2(5.0, 0.0);
        let more = format!("+{rest} more");
        parts::text(p, at, Align2::LEFT_CENTER, &more, W::Medium, 11.0, t.muted);
    }

    if let Some((clickable, uid)) = open {
        app.go(day);
        app.view = View::Month;
        if clickable {
            app.click_event(&uid);
        }
    } else if resp.double_clicked() {
        app.go(day);
        app.new_event();
    } else if resp.clicked() {
        app.go(day);
        // An open form keeps its text. The calendar list gives way to the day.
        if app.view == View::Calendars {
            app.view = View::Month;
        }
    }
}

fn whole_day(i: &Instance, day: NaiveDate) -> bool {
    let from = day.and_time(NaiveTime::MIN);
    i.all_day || (i.start <= from && i.end >= from + Duration::days(1))
}

#[allow(clippy::too_many_arguments)]
fn chip(
    p: &Painter,
    t: &Theme,
    r: Rect,
    i: &Instance,
    day: NaiveDate,
    hue: eframe::egui::Color32,
    faded: bool,
    hovered: bool,
) {
    let fade = |c: eframe::egui::Color32| if faded { c.gamma_multiply(0.55) } else { c };
    let radius = CornerRadius::same(5);
    if whole_day(i, day) {
        let strength = if hovered { 0.3 } else { 0.18 };
        p.rect_filled(r, radius, fade(Theme::tint(hue, strength)));
        let s = parts::fit(p, &i.title, W::SemiBold, 11.5, r.width() - 12.0);
        let at = r.left_center() + vec2(6.0, 0.0);
        let c = fade(t.readable(hue, t.surface));
        parts::text(p, at, Align2::LEFT_CENTER, &s, W::SemiBold, 11.5, c);
        return;
    }
    if hovered {
        p.rect_filled(r, radius, t.overlay);
    }
    p.circle_filled(r.left_center() + vec2(8.0, 0.0), 3.0, fade(hue));
    let mut x = r.min.x + 16.0;
    if r.width() >= TIME_W {
        let start = if i.start.date() < day {
            "←".to_string()
        } else {
            i.start.format("%H:%M").to_string()
        };
        let at = pos2(x, r.center().y);
        let c = fade(t.subtle);
        x = parts::text(p, at, Align2::LEFT_CENTER, &start, W::Mono, 10.5, c)
            .max
            .x
            + 6.0;
    }
    let s = parts::fit(p, &i.title, W::Medium, 11.5, r.max.x - x - 4.0);
    let at = pos2(x, r.center().y);
    parts::text(
        p,
        at,
        Align2::LEFT_CENTER,
        &s,
        W::Medium,
        11.5,
        fade(t.text),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chips_leave_a_line_for_more() {
        assert_eq!(fit_chips(64.0, 3), 3);
        assert_eq!(fit_chips(64.0, 4), 2);
        assert_eq!(fit_chips(20.0, 2), 0);
        assert_eq!(fit_chips(10.0, 1), 0);
        assert_eq!(fit_chips(64.0, 0), 0);
    }
}
