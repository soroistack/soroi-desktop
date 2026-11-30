use std::collections::BTreeSet;

use chrono::{Datelike, Duration, NaiveDate, Weekday};
use eframe::egui::{
    Align2, CornerRadius, CursorIcon, Layout, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2,
    vec2,
};

use crate::app::App;
use crate::expand::Instance;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W};
use crate::views;

const CELL_H: f32 = 40.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, list: &[Instance]) {
    header(ui, t, app);
    ui.add_space(6.0);
    grid(ui, t, app, list);
    ui.add_space(6.0);
    let (sep, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .hline(sep.x_range(), sep.center().y, Stroke::new(1.0, t.hl_med));
    ui.add_space(10.0);
    let footer_h = 30.0;
    let h = (ui.available_height() - footer_h).max(80.0);
    ui.allocate_ui(vec2(ui.available_width(), h), |ui| {
        ui.set_min_height(h);
        views::agenda::show(ui, t, app, list);
    });
    ui.add_space(8.0);
    views::footer(ui, t, app, &[("N", "new"), ("T", "today"), ("R", "sync")]);
}

pub fn header(ui: &mut Ui, t: &Theme, app: &mut App) {
    ui.horizontal(|ui| {
        let month = app.month.format("%B").to_string();
        views::title(ui, t, &month, &app.month.year().to_string());
        ui.with_layout(Layout::right_to_left(eframe::egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if parts::icon_button(ui, t, Icon::Gear, false)
                .on_hover_text("Calendars and settings  ,")
                .clicked()
            {
                app.view = crate::app::View::Calendars;
            }
            ui.add_space(6.0);
            if parts::icon_button(ui, t, Icon::Right, false)
                .on_hover_text("Next month  PgDn")
                .clicked()
            {
                app.shift_month(1);
            }
            let today = app.now.date();
            if parts::button(ui, t, "Today", Btn::Ghost, None)
                .on_hover_text("T")
                .clicked()
            {
                app.go(today);
            }
            if parts::icon_button(ui, t, Icon::Left, false)
                .on_hover_text("Previous month  PgUp")
                .clicked()
            {
                app.shift_month(-1);
            }
        });
    });
}

fn grid(ui: &mut Ui, t: &Theme, app: &mut App, list: &[Instance]) {
    let weeks = app.settings.week_numbers;
    let full = ui.available_width();
    let week_w = if weeks { 28.0 } else { 0.0 };
    let cell_w = ((full - week_w) / 7.0).floor();
    let left = ui.cursor().min.x + (full - week_w - cell_w * 7.0) / 2.0;
    let (head, _) = ui.allocate_exact_size(vec2(full, 24.0), Sense::hover());
    let p = ui.painter().clone();
    for (i, name) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
        .iter()
        .enumerate()
    {
        let x = left + week_w + cell_w * (i as f32 + 0.5);
        let c = if i >= 5 { t.muted } else { t.subtle };
        parts::text(
            &p,
            pos2(x, head.center().y),
            Align2::CENTER_CENTER,
            name,
            W::SemiBold,
            11.0,
            c,
        );
    }

    let (area, resp) = ui.allocate_exact_size(vec2(full, CELL_H * 6.0), Sense::hover());
    scroll(ui, &resp, app);
    let start = app.grid_start();
    let today = app.now.date();
    for row in 0..6 {
        let y = area.min.y + CELL_H * row as f32;
        let monday = start + Duration::days(row * 7);
        if weeks {
            let wk = monday.iso_week().week().to_string();
            parts::text(
                &p,
                pos2(left + week_w / 2.0 - 4.0, y + 17.0),
                Align2::CENTER_CENTER,
                &wk,
                W::Mono,
                10.0,
                t.muted.gamma_multiply(0.8),
            );
        }
        for col in 0..7 {
            let day = monday + Duration::days(col);
            let r = Rect::from_min_size(
                pos2(left + week_w + cell_w * col as f32, y),
                vec2(cell_w, CELL_H),
            )
            .shrink(2.0);
            let resp = ui
                .interact(r, ui.scope_id().with(("day", day)), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            cell(&p, t, app, list, day, today, r, resp.hovered());
            if resp.clicked() {
                app.go(day);
            }
        }
    }
}

/// Scrolling over the grid changes the month, like the waybar calendar.
pub fn scroll(ui: &Ui, resp: &Response, app: &mut App) {
    if resp.hovered() {
        let dy = ui.input(|i| i.smooth_scroll_delta().y);
        let acc_id = resp.id.with("scroll");
        let acc = ui.data_mut(|d| {
            let a = d.get_temp_mut_or_default::<f32>(acc_id);
            *a += dy;
            *a
        });
        if acc.abs() > 40.0 {
            app.shift_month(if acc > 0.0 { -1 } else { 1 });
            ui.data_mut(|d| d.insert_temp(acc_id, 0.0f32));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn cell(
    p: &eframe::egui::Painter,
    t: &Theme,
    app: &App,
    list: &[Instance],
    day: NaiveDate,
    today: NaiveDate,
    r: Rect,
    hovered: bool,
) {
    let selected = day == app.selected;
    let in_month = day.month() == app.month.month();
    if selected {
        p.rect(
            r,
            CornerRadius::same(8),
            t.surface,
            Stroke::new(1.0, t.hl_high),
            StrokeKind::Inside,
        );
    } else if hovered {
        p.rect_filled(r, CornerRadius::same(8), t.surface);
    }
    let num_center = pos2(r.center().x, r.min.y + 14.0);
    let weekend = matches!(day.weekday(), Weekday::Sat | Weekday::Sun);
    let mut c = if weekend { t.subtle } else { t.text };
    if day == today {
        p.circle_filled(num_center, 10.0, t.iris);
        c = t.on_accent(t.iris);
    } else if !in_month {
        c = t.muted.gamma_multiply(0.7);
    }
    let w = if day == today || selected {
        W::Bold
    } else {
        W::SemiBold
    };
    parts::text(
        p,
        num_center,
        Align2::CENTER_CENTER,
        &day.day().to_string(),
        w,
        12.0,
        c,
    );

    // One dot per calendar that has something that day.
    let cals: BTreeSet<usize> = list.iter().filter(|i| i.on(day)).map(|i| i.cal).collect();
    let n = cals.len().min(4);
    let gap = 6.0;
    let x0 = r.center().x - gap * (n as f32 - 1.0) / 2.0;
    for (k, cal) in cals.iter().take(4).enumerate() {
        let hue = app
            .settings
            .calendars
            .get(*cal)
            .map(|c| c.hue.color(t))
            .unwrap_or(t.subtle);
        let hue = if in_month {
            hue
        } else {
            hue.gamma_multiply(0.5)
        };
        p.circle_filled(pos2(x0 + gap * k as f32, r.max.y - 5.0), 2.2, hue);
    }
}
