//! The date menu: a month, the start, an optional end and "Remind me".

use chrono::{Datelike, Duration, Months, NaiveDate};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Id, Key, Order, Rect, Sense, Stroke, StrokeKind, TextEdit, Ui, pos2, vec2,
};

use crate::app::Notes;
use crate::plan::{self, Plan, When, clock, complete_time, day_label, parse_time};
use crate::theme::{Theme, W, font, parts};
use crate::views::Action;

const WIDTH: f32 = 284.0;
const CELL_H: f32 = 30.0;
const LEADS: [(u32, &str); 4] = [(0, "At start"), (10, "10 min"), (60, "1 hour"), (1440, "1 day")];
/// A whole day reminds at 09:00, so shorter leads make no sense there.
const DAY_LEADS: [(u32, &str); 2] = [(0, "On the day, 09:00"), (1440, "The day before")];

pub struct Menu {
    pub page: String,
    anchor: Rect,
    /// First day of the month on screen.
    month: NaiveDate,
    /// A click on a day sets the end instead of the start.
    picking_end: bool,
    start: String,
    end: String,
    /// The menu opened this frame, so the click that opened it does not close it.
    fresh: bool,
    size: egui::Vec2,
}

fn first_of(d: NaiveDate) -> NaiveDate {
    d.with_day(1).unwrap_or(d)
}

impl Menu {
    pub fn new(page: &str, plan: &Plan, anchor: Rect, today: NaiveDate) -> Menu {
        let mut m = Menu {
            page: page.to_string(),
            anchor,
            month: first_of(plan.when.map_or(today, |w| w.date)),
            picking_end: false,
            start: String::new(),
            end: String::new(),
            fresh: true,
            size: vec2(WIDTH + 24.0, 400.0),
        };
        m.fill(plan.when, None);
        m
    }

    /// Shows the plan's times in the fields, except in the one the person types in.
    fn fill(&mut self, w: Option<When>, focused: Option<Id>) {
        if focused != Some(field_id("start")) {
            self.start = w.and_then(|w| w.time).map(clock).unwrap_or_default();
        }
        if focused != Some(field_id("end")) {
            self.end = w.and_then(|w| w.end).and_then(|(_, t)| t).map(clock).unwrap_or_default();
        }
    }
}

pub fn show(ctx: &egui::Context, t: &Theme, n: &mut Notes, actions: &mut Vec<Action>) {
    let Some(menu) = n.when.as_mut() else { return };
    let Some(open) = n.open.as_ref().filter(|o| o.id == menu.page) else {
        n.when = None;
        return;
    };
    let before = open.plan;
    let mut plan = before;
    let mut close = false;
    let today = plan::now().date();
    let screen = ctx.content_rect();
    // Opens upwards when there is no room below.
    let mut at = pos2(menu.anchor.min.x, menu.anchor.max.y + 6.0);
    at.x = at.x.min(screen.max.x - menu.size.x - 12.0).max(12.0);
    at.y = at.y.min(screen.max.y - menu.size.y - 12.0).max(12.0);
    let area = egui::Area::new(Id::unique("when-menu"))
        .order(Order::Foreground)
        .fixed_pos(at)
        .show(ctx, |ui| {
            parts::float_frame(t).inner_margin(12).show(ui, |ui| {
                ui.set_width(WIDTH);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                header(ui, t, menu, today);
                if let Some(day) = grid(ui, t, menu, plan.when, today) {
                    plan.when = Some(match plan.when {
                        Some(w) if menu.picking_end => w.with_end(Some((day, w.end.and_then(|e| e.1)))),
                        Some(w) => w.move_to(day),
                        None => When::on(day),
                    });
                }
                ui.add_space(10.0);
                starts(ui, t, menu, &mut plan, today);
                ui.add_space(6.0);
                ends(ui, t, menu, &mut plan, today);
                ui.add_space(10.0);
                let (r, _) = ui.allocate_exact_size(vec2(WIDTH, 1.0), Sense::hover());
                ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, t.hl_med));
                ui.add_space(8.0);
                remind(ui, t, &mut plan);
                if plan.when.is_some() {
                    ui.add_space(8.0);
                    let label = "Remove date";
                    if parts::button(ui, t, label, parts::Btn::Ghost, Some(parts::Icon::X)).clicked() {
                        plan.when = None;
                        close = true;
                    }
                }
            });
        });
    menu.size = area.response.rect.size();
    menu.fill(plan.when, ctx.memory(|m| m.focused()));
    if plan != before {
        actions.push(Action::Plan(menu.page.clone(), plan));
    }
    let outside = ctx.input(|i| {
        i.pointer.any_click()
            && i.pointer
                .interact_pos()
                .is_some_and(|p| !area.response.rect.contains(p) && !menu.anchor.contains(p))
    });
    if close || (outside && !menu.fresh) {
        n.when = None;
        return;
    }
    menu.fresh = false;
}

fn header(ui: &mut Ui, t: &Theme, menu: &mut Menu, today: NaiveDate) {
    let (r, _) = ui.allocate_exact_size(vec2(WIDTH, 30.0), Sense::hover());
    let name = menu.month.format("%B %Y").to_string();
    parts::text(
        ui.painter(),
        pos2(r.min.x + 4.0, r.center().y),
        Align2::LEFT_CENTER,
        &name,
        W::SemiBold,
        13.5,
        t.text,
    );
    let button = |ui: &mut Ui, x: f32, key: &str, ic| {
        let b = Rect::from_center_size(pos2(x, r.center().y), vec2(26.0, 26.0));
        parts::icon_button(ui, t, Id::unique(("when", key)), b, ic, false, false).clicked()
    };
    if button(ui, r.max.x - 13.0, "next", parts::Icon::Right) {
        menu.month = menu.month.checked_add_months(Months::new(1)).unwrap_or(menu.month);
    }
    if button(ui, r.max.x - 43.0, "prev", parts::Icon::Left) {
        menu.month = menu.month.checked_sub_months(Months::new(1)).unwrap_or(menu.month);
    }
    if menu.month != first_of(today) {
        let link = Rect::from_center_size(pos2(r.max.x - 88.0, r.center().y), vec2(48.0, 26.0));
        let resp = ui
            .interact(link, Id::unique("when-today"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let c = if resp.hovered() { t.text } else { t.subtle };
        parts::text(ui.painter(), link.center(), Align2::CENTER_CENTER, "Today", W::Medium, 12.0, c);
        if resp.clicked() {
            menu.month = first_of(today);
        }
    }
    ui.add_space(4.0);
}

/// The month. Returns a clicked day.
fn grid(ui: &mut Ui, t: &Theme, menu: &Menu, when: Option<When>, today: NaiveDate) -> Option<NaiveDate> {
    let cell = WIDTH / 7.0;
    let (head, _) = ui.allocate_exact_size(vec2(WIDTH, 22.0), Sense::hover());
    for (i, d) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].iter().enumerate() {
        let x = head.min.x + cell * (i as f32 + 0.5);
        parts::text(
            ui.painter(),
            pos2(x, head.center().y),
            Align2::CENTER_CENTER,
            d,
            W::Medium,
            11.0,
            t.muted,
        );
    }
    let start = menu.month - Duration::days(i64::from(menu.month.weekday().num_days_from_monday()));
    let (area, _) = ui.allocate_exact_size(vec2(WIDTH, CELL_H * 6.0), Sense::hover());
    let first = when.map(|w| w.date);
    let last = when.map(|w| w.end.map_or(w.date, |e| e.0));
    let mut picked = None;
    for i in 0..42 {
        let day = start + Duration::days(i);
        let min = area.min + vec2(cell * (i % 7) as f32, CELL_H * (i / 7) as f32);
        let r = Rect::from_min_size(min, vec2(cell, CELL_H));
        let resp = ui
            .interact(r, Id::unique(("when-day", day)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let inside = first.zip(last).is_some_and(|(a, b)| a <= day && day <= b);
        let edge = Some(day) == first || Some(day) == last;
        if inside && first != last {
            ui.painter()
                .rect_filled(r.shrink2(vec2(0.0, 2.0)), CornerRadius::ZERO, Theme::tint(t.iris, 0.14));
        }
        let circle = Rect::from_center_size(r.center(), vec2(28.0, 26.0));
        if edge {
            ui.painter().rect_filled(circle, CornerRadius::same(8), t.iris);
        } else if resp.hovered() {
            ui.painter().rect_filled(circle, CornerRadius::same(8), t.hl_med);
        }
        if day == today && !edge {
            ui.painter()
                .rect_stroke(circle, CornerRadius::same(8), Stroke::new(1.0, t.iris), StrokeKind::Inside);
        }
        let c = if edge {
            if t.dark { t.base } else { t.surface }
        } else if day.month() != menu.month.month() {
            t.muted.gamma_multiply(0.7)
        } else {
            t.text
        };
        let w = if edge || day == today { W::SemiBold } else { W::Medium };
        parts::text(ui.painter(), r.center(), Align2::CENTER_CENTER, &day.day().to_string(), w, 12.5, c);
        if resp.clicked() {
            picked = Some(day);
        }
    }
    picked
}

fn field_id(key: &str) -> Id {
    Id::unique(("when-field", key))
}

/// A row with a label, the day and a time field. `on` marks the row that day clicks change.
fn row(ui: &mut Ui, t: &Theme, label: &str, day: &str, on: bool) -> (Rect, bool) {
    let (r, resp) = ui.allocate_exact_size(vec2(WIDTH, 34.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let stroke = if on { Stroke::new(1.0, t.iris) } else { Stroke::new(1.0, t.hl_med) };
    ui.painter().rect(r, CornerRadius::same(8), t.surface, stroke, StrokeKind::Inside);
    parts::text(
        ui.painter(),
        pos2(r.min.x + 10.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        W::Medium,
        12.0,
        t.muted,
    );
    parts::text(
        ui.painter(),
        pos2(r.min.x + 58.0, r.center().y),
        Align2::LEFT_CENTER,
        day,
        W::Medium,
        12.5,
        t.text,
    );
    (r, resp.clicked())
}

/// A time field. Returns true when the text should apply: a full time, an empty field, or Enter.
fn time_field(ui: &mut Ui, t: &Theme, r: Rect, key: &str, text: &mut String, hint: &str) -> bool {
    let bad = !text.trim().is_empty() && parse_time(text).is_none();
    let id = field_id(key);
    let focused = ui.memory(|m| m.has_focus(id));
    let edge = match () {
        _ if bad => t.love,
        _ if focused => t.iris,
        _ => Color32::TRANSPARENT,
    };
    ui.painter()
        .rect(r, CornerRadius::same(6), t.overlay, Stroke::new(1.0, edge), StrokeKind::Inside);
    // A child, so the field does not move the layout of the menu.
    let inner = r.shrink2(vec2(8.0, 2.0));
    let resp = ui.new_child(egui::UiBuilder::new().max_rect(inner)).put(
        inner,
        TextEdit::singleline(text)
            .id(id)
            .frame(egui::Frame::NONE)
            .margin(vec2(0.0, 0.0))
            .font(font(W::Mono, 12.5))
            .text_color(t.text)
            .hint_text(egui::RichText::new(hint).color(t.muted).font(font(W::Medium, 12.0)))
            .align(Align2::LEFT_CENTER)
            .char_limit(5),
    );
    let entered = resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    (resp.changed() && (text.trim().is_empty() || complete_time(text))) || (resp.lost_focus() && !bad) || entered
}

fn time_rect(r: Rect, right: f32) -> Rect {
    Rect::from_min_size(pos2(r.max.x - right - 78.0, r.min.y + 4.0), vec2(78.0, r.height() - 8.0))
}

fn starts(ui: &mut Ui, t: &Theme, menu: &mut Menu, plan: &mut Plan, today: NaiveDate) {
    let day = plan.when.map_or("Pick a day".to_string(), |w| day_label(w.date, today));
    let (r, clicked) = row(ui, t, "Starts", &day, !menu.picking_end);
    if clicked {
        menu.picking_end = false;
    }
    if time_field(ui, t, time_rect(r, 6.0), "start", &mut menu.start, "Any time") {
        let time = parse_time(&menu.start);
        let w = plan.when.or_else(|| time.map(|_| When::on(today)));
        plan.when = w.map(|w| {
            // A new start time keeps the length of a timed event.
            let keep = match (w.time, time, w.end) {
                (Some(old), Some(new), Some((d, Some(e)))) => {
                    let end = d.and_time(e) + (new - old);
                    Some((end.date(), Some(end.time())))
                }
                _ => w.end,
            };
            When { time, end: keep, ..w }.tidy()
        });
    }
}

fn ends(ui: &mut Ui, t: &Theme, menu: &mut Menu, plan: &mut Plan, today: NaiveDate) {
    let Some(w) = plan.when else {
        return;
    };
    let Some((day, _)) = w.end else {
        menu.picking_end = false;
        let (r, resp) = ui.allocate_exact_size(vec2(WIDTH, 30.0), Sense::click());
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        let c = if resp.hovered() { t.text } else { t.subtle };
        parts::icon(ui.painter(), pos2(r.min.x + 16.0, r.center().y), parts::Icon::Plus, 12.0, c);
        parts::text(
            ui.painter(),
            pos2(r.min.x + 30.0, r.center().y),
            Align2::LEFT_CENTER,
            "Add an end",
            W::Medium,
            12.5,
            c,
        );
        if resp.clicked() {
            plan.when = Some(w.with_end(Some((w.date, None))));
            menu.picking_end = true;
        }
        return;
    };
    let (r, clicked) = row(ui, t, "Ends", &day_label(day, today), menu.picking_end);
    if clicked {
        menu.picking_end = true;
    }
    let x = Rect::from_center_size(pos2(r.max.x - 18.0, r.center().y), vec2(24.0, 24.0));
    if w.time.is_some() && time_field(ui, t, time_rect(r, 34.0), "end", &mut menu.end, "Time") {
        let end = parse_time(&menu.end);
        // The same day again, so an end past midnight moves back when the time is after the start.
        let day = match (w.time, end) {
            (Some(s), Some(e)) if day == w.date + Duration::days(1) && e > s => w.date,
            _ => day,
        };
        plan.when = Some(w.with_end(Some((day, end))));
    }
    if parts::icon_button(ui, t, Id::unique("when-no-end"), x, parts::Icon::X, false, false)
        .on_hover_text("No end")
        .clicked()
    {
        plan.when = Some(w.with_end(None));
        menu.picking_end = false;
    }
}

fn remind(ui: &mut Ui, t: &Theme, plan: &mut Plan) {
    let on = plan.when.and_then(|w| w.remind);
    let (r, resp) = ui.allocate_exact_size(vec2(WIDTH, 28.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let resp = if plan.when.is_none() {
        resp.on_hover_text("Pick a day or a time first")
    } else {
        resp
    };
    parts::checkbox(ui.painter(), t, pos2(r.min.x + 12.0, r.center().y), on.is_some());
    let c = if plan.when.is_some() { t.text } else { t.muted };
    parts::text(
        ui.painter(),
        pos2(r.min.x + 30.0, r.center().y),
        Align2::LEFT_CENTER,
        "Remind me",
        W::Medium,
        13.0,
        c,
    );
    if on.is_none() {
        parts::text(
            ui.painter(),
            pos2(r.max.x - 4.0, r.center().y),
            Align2::RIGHT_CENTER,
            "Desktop notification",
            W::Medium,
            11.0,
            t.muted,
        );
    }
    let Some(w) = plan.when.as_mut() else { return };
    if resp.clicked() {
        w.remind = if on.is_some() { None } else { Some(0) };
    }
    let Some(lead) = w.remind else { return };
    ui.add_space(4.0);
    let leads: &[(u32, &str)] = if w.time.is_some() { &LEADS } else { &DAY_LEADS };
    // A lead the list does not have, like 10 minutes on a whole day, counts as the first one.
    let shown = if leads.iter().any(|l| l.0 == lead) { lead } else { 0 };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.add_space(4.0);
        for (minutes, label) in leads {
            let size = parts::text_size(ui.painter(), label, W::Medium, 11.5);
            let (r, resp) = ui.allocate_exact_size(vec2(size.x + 16.0, 26.0), Sense::click());
            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
            let (fill, c) = match () {
                _ if shown == *minutes => (Theme::tint(t.iris, 0.18), t.readable(t.iris, t.overlay)),
                _ if resp.hovered() => (t.hl_med, t.text),
                _ => (t.surface, t.subtle),
            };
            ui.painter().rect_filled(r, CornerRadius::same(7), fill);
            parts::text(ui.painter(), r.center(), Align2::CENTER_CENTER, label, W::Medium, 11.5, c);
            if resp.clicked() {
                w.remind = Some(*minutes);
            }
        }
    });
}
