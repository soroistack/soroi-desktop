use eframe::egui::{Align2, CornerRadius, CursorIcon, Id, Rect, Response, ScrollArea, Sense, Ui, pos2, vec2};

use super::{Field, at, field, method_color, row_fill, settings_button};
use crate::app::{App, At, Modal};
use crate::format::count;
use crate::keys::SEARCH_ID;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W};

const ROW_H: f32 = 30.0;
const FOOT_H: f32 = 44.0;

/// In a narrow window it is only a header, until the list button opens the rest.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, narrow: bool) {
    let area = ui.max_rect();
    let buttons = if narrow { 84.0 } else { 44.0 };
    header(ui, t, app, buttons);
    let mut x = area.max.x - 44.0;
    settings_button(ui, t, app, Rect::from_min_size(pos2(x, area.min.y + 16.0), vec2(32.0, 32.0)));
    if narrow {
        x -= 38.0;
        let r = Rect::from_min_size(pos2(x, area.min.y + 16.0), vec2(32.0, 32.0));
        let (ic, tip) = if app.list_open { (Icon::X, "Back") } else { (Icon::List, "Endpoints and flows") };
        if at(ui, r, "list-button", |ui| parts::icon_button(ui, t, ic, 32.0)).on_hover_text(tip).clicked() {
            app.list_open = !app.list_open;
        }
        if !app.list_open {
            return;
        }
    }
    let find = Rect::from_min_size(pos2(area.min.x + 12.0, area.min.y + 64.0), vec2(area.width() - 24.0, 32.0));
    search(ui, t, app, find);
    let foot = Rect::from_min_max(pos2(area.min.x, area.max.y - FOOT_H), area.max);
    let body = Rect::from_min_max(pos2(area.min.x, find.max.y + 4.0), pos2(area.max.x, foot.min.y));
    at(ui, body, "rows", |ui| {
        ui.set_clip_rect(body);
        ScrollArea::vertical().id_salt("rows").auto_shrink([false, false]).show(ui, |ui| {
            rows(ui, t, app);
            ui.add_space(12.0);
        });
    });
    footer(ui, t, app, foot);
}

/// The app mark with the project and its server. A click opens the list of projects.
fn header(ui: &mut Ui, t: &Theme, app: &mut App, right: f32) {
    let Some(p) = &app.project else { return };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width() - right, 64.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand).on_hover_text("Projects (Ctrl O)");
    let paint = ui.painter().clone();
    row_fill(ui, t, r.shrink2(vec2(8.0, 8.0)), &resp, false);
    let mark = Rect::from_center_size(pos2(r.min.x + 31.0, r.center().y), vec2(30.0, 30.0));
    parts::brand(&paint, t, mark);
    let x = mark.max.x + 11.0;
    let room = r.max.x - x - 30.0;
    let name = parts::cut(&paint, pos2(x, r.center().y - 9.0), &p.api.name, W::Bold, 15.0, t.text, room);
    let sub = match (p.api.endpoints.len(), p.api.flows.len()) {
        (e, 0) => count(e, "endpoint"),
        (e, f) => format!("{}, {}", count(e, "endpoint"), count(f, "flow")),
    };
    parts::cut(&paint, pos2(x, r.center().y + 10.0), &sub, W::Medium, 12.0, t.muted, room + 14.0);
    parts::icon(&paint, pos2(name.max.x + 13.0, r.center().y - 8.0), Icon::Chevron, 12.0, t.muted);
    if resp.clicked() {
        app.modal = Some(Modal::Projects { query: String::new(), at: 0 });
    }
}

fn search(ui: &mut Ui, t: &Theme, app: &mut App, r: Rect) {
    let id = Id::unique(SEARCH_ID);
    let f = Field { hint: "Search", icon: Some(Icon::Search), right: 18.0, ..Field::default() };
    let resp = field(ui, t, r, id, &mut app.query, f);
    if std::mem::take(&mut app.focus_search) {
        resp.request_focus();
    }
    if !resp.has_focus() && app.query.is_empty() {
        let p = ui.painter();
        let ks = parts::kbd_size(p, "/");
        parts::kbd(p, t, pos2(r.max.x - ks.x - 8.0, r.center().y), "/");
    }
}

fn rows(ui: &mut Ui, t: &Theme, app: &mut App) {
    let groups = app.groups();
    if groups.is_empty() && !app.query.is_empty() {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::hover());
        parts::text(ui.painter(), r.center(), Align2::CENTER_CENTER, "Nothing like that", W::Medium, 13.0, t.muted);
    }
    let mut hit = None;
    for (name, list) in groups {
        ui.add_space(12.0);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
        let left = pos2(r.min.x + 20.0, r.center().y);
        parts::cut(ui.painter(), left, &name, W::SemiBold, 12.0, t.subtle, r.width() - 40.0);
        for a in list {
            let on = app.at.as_ref() == Some(&a);
            let resp = row(ui, t, app, &a, on);
            if on && app.reveal {
                ui.scroll_to_rect(resp.rect.expand2(vec2(0.0, 40.0)), None);
            }
            if resp.clicked() {
                hit = Some(a);
            }
        }
    }
    if app.flow().is_none() {
        app.reveal = false;
    }
    if let Some(a) = hit {
        app.select(a);
        app.list_open = false;
    }
}

fn row(ui: &mut Ui, t: &Theme, app: &App, a: &At, on: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if !ui.is_rect_visible(r) {
        return resp;
    }
    let r = r.shrink2(vec2(8.0, 0.0));
    row_fill(ui, t, r, &resp, on);
    let Some(project) = &app.project else { return resp };
    let p = ui.painter();
    let y = r.center().y;
    let x = r.min.x + 12.0;
    let ink = if on { t.text } else { t.text.lerp_to_gamma(t.subtle, 0.35) };
    match a {
        At::Flow(id) => {
            let Some(f) = project.api.flow(id) else { return resp };
            parts::icon(p, pos2(x + 7.0, y), Icon::Flow, 14.0, if on { t.iris } else { t.muted });
            parts::cut(p, pos2(x + 24.0, y), &f.name, W::Medium, 13.0, ink, r.max.x - x - 34.0);
            resp
        }
        At::Endpoint(k) => {
            let Some(e) = project.api.endpoint(k) else { return resp };
            let short = match e.method.as_str() {
                "DELETE" => "DEL",
                "OPTIONS" => "OPT",
                m => m,
            };
            let c = method_color(t, &e.method, t.surface);
            parts::text(p, pos2(x, y), Align2::LEFT_CENTER, short, W::MonoMedium, 10.0, c);
            let mut end = r.max.x - 10.0;
            let dot = match app.all_passed(k) {
                _ if !e.source.is_empty() && project.changed.iter().any(|f| f == e.file()) => Some(t.gold),
                Some(ok) => Some(if ok { t.foam } else { t.love }),
                None => None,
            };
            if let Some(c) = dot {
                p.circle_filled(pos2(end - 4.0, y), 3.0, c);
                end -= 16.0;
            }
            parts::cut(p, pos2(x + 42.0, y), e.title(), W::Medium, 13.0, ink, end - x - 42.0);
            resp.on_hover_text(&e.path)
        }
    }
}

/// Whether the description still fits the code.
fn footer(ui: &mut Ui, t: &Theme, app: &mut App, r: Rect) {
    let Some(p) = &app.project else { return };
    let n = p.changed.len();
    let (ic, c, text) = match (app.demo, n) {
        (true, _) => (Icon::X, t.subtle, "Close the example".to_string()),
        (_, 0) => (Icon::Check, t.muted, "Up to date with the code".to_string()),
        (_, n) => (Icon::Edit, t.readable(t.gold, t.surface), format!("{} changed", count(n, "file"))),
    };
    let resp = ui.interact(r, Id::unique("foot"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    row_fill(ui, t, r.shrink2(vec2(8.0, 6.0)), &resp, false);
    let paint = ui.painter();
    if n > 0 && !app.demo {
        paint.rect_filled(r.shrink2(vec2(8.0, 6.0)), CornerRadius::same(7), Theme::tint(t.gold, 0.1));
    }
    parts::icon(paint, pos2(r.min.x + 27.0, r.center().y), ic, 13.0, c);
    parts::cut(paint, pos2(r.min.x + 44.0, r.center().y), &text, W::Medium, 12.5, c, r.width() - 60.0);
    if resp.clicked() {
        if app.demo {
            app.leave_demo();
        } else {
            app.modal = Some(Modal::UpToDate);
        }
    }
}
