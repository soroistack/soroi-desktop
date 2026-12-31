//! The left side: search, Activity, channels and direct messages with what is unread.

use eframe::egui::{
    self, Align2, CornerRadius, CursorIcon, Id, Rect, Response, ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2, pos2, vec2,
};

use crate::client::{Client, View};
use crate::model::Room;
use crate::theme::{Theme, W, motion, parts};
use crate::views::{Action, kbd, mod_key};

pub const WIDTH: f32 = 264.0;

fn row(ui: &mut Ui, t: &Theme, ic: parts::Icon, label: &str, keys: &str, on: bool) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let fill = if on { t.overlay } else { t.hl_low.gamma_multiply(hover) };
    ui.painter().rect_filled(r, CornerRadius::same(7), fill);
    let c = if on { t.text } else { t.subtle.lerp_to_gamma(t.text, hover) };
    parts::icon(ui.painter(), pos2(r.min.x + 16.0, r.center().y), ic, 14.0, c);
    parts::text(
        ui.painter(),
        pos2(r.min.x + 32.0, r.center().y),
        Align2::LEFT_CENTER,
        label,
        W::Medium,
        13.0,
        c,
    );
    if !keys.is_empty() {
        kbd(ui, t, pos2(r.max.x - 8.0, r.center().y), keys);
    }
    resp
}

/// The number of messages for you, or a dot for other new ones.
fn unread(ui: &Ui, t: &Theme, r: &Room, right: egui::Pos2) -> f32 {
    if r.notices > 0 {
        let n = if r.notices > 99 { "99+".into() } else { r.notices.to_string() };
        let w = (parts::text_size(ui.painter(), &n, W::SemiBold, 11.0).x + 11.0).max(18.0);
        let b = Rect::from_min_size(right - vec2(w, 9.0), vec2(w, 18.0));
        ui.painter().rect_filled(b, CornerRadius::same(9), t.iris);
        parts::text(
            ui.painter(),
            b.center(),
            Align2::CENTER_CENTER,
            &n,
            W::SemiBold,
            11.0,
            t.on_accent(t.iris),
        );
        return w + 8.0;
    }
    if r.unread {
        ui.painter().circle_filled(right - vec2(8.0, 0.0), 3.5, t.iris);
        return 18.0;
    }
    0.0
}

fn room(ui: &mut Ui, t: &Theme, c: &Client, r: &Room) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), Id::unique(("room-row", &r.id)), resp.hovered());
    let on = c.view == View::Room && c.room.as_ref() == Some(&r.id);
    let fill = if on { t.overlay } else { t.hl_low.gamma_multiply(hover) };
    ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
    let ink = if on || r.unread {
        t.text
    } else {
        t.subtle.lerp_to_gamma(t.text, hover)
    };
    let at = pos2(rect.min.x + 16.0, rect.center().y);
    if r.direct {
        let who = r.people.iter().find(|p| **p != c.me).unwrap_or(&c.me);
        let color = c.member(who).map_or(t.iris, |p| parts::person_color(t, &p.color));
        parts::avatar(ui.painter(), t, Rect::from_center_size(at, Vec2::splat(20.0)), &c.name(who), color);
    } else {
        parts::icon(ui.painter(), at, parts::Icon::Hash, 13.0, ink.gamma_multiply(0.8));
    }
    let used = unread(ui, t, r, pos2(rect.max.x - 8.0, rect.center().y));
    let w = if r.unread { W::SemiBold } else { W::Medium };
    let label = parts::fit(ui.painter(), &c.room_title(r), w, 13.0, rect.width() - 42.0 - used);
    parts::text(
        ui.painter(),
        pos2(rect.min.x + 32.0, rect.center().y),
        Align2::LEFT_CENTER,
        &label,
        w,
        13.0,
        ink,
    );
    resp
}

fn heading(ui: &mut Ui, t: &Theme, label: &str, tip: &str) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
    parts::text(
        ui.painter(),
        r.left_center() + vec2(8.0, 0.0),
        Align2::LEFT_CENTER,
        label,
        W::SemiBold,
        11.5,
        t.muted,
    );
    let b = Rect::from_center_size(pos2(r.max.x - 15.0, r.center().y), Vec2::splat(24.0));
    parts::quiet_icon(ui, t, Id::unique(("heading", label)), b, parts::Icon::Plus)
        .on_hover_text(tip)
        .clicked()
}

pub fn show(ui: &mut Ui, t: &Theme, c: &Client, actions: &mut Vec<Action>) {
    let full = ui.max_rect();
    ui.painter().rect_filled(full, 0.0, t.surface);
    ui.painter().vline(
        full.max.x - 0.5,
        full.y_range(),
        Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)),
    );
    let inner = full.shrink2(vec2(12.0, 14.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner));
    let ui = &mut child;
    ui.spacing_mut().item_spacing = vec2(0.0, 2.0);

    let (head, _) = ui.allocate_exact_size(vec2(inner.width(), 40.0), Sense::hover());
    parts::brand(ui.painter(), Rect::from_min_size(head.min + vec2(4.0, 4.0), vec2(30.0, 30.0)));
    parts::text(
        ui.painter(),
        head.min + vec2(44.0, 12.0),
        Align2::LEFT_CENTER,
        "Chat",
        W::SemiBold,
        14.0,
        t.text,
    );
    let workspace = match &c.account {
        Some(a) if !a.workspace.is_empty() => a.workspace.as_str(),
        Some(_) => "Soroi workspace",
        None => "Demo workspace",
    };
    let workspace = parts::fit(ui.painter(), workspace, W::Medium, 12.0, inner.width() - 48.0);
    parts::text(
        ui.painter(),
        head.min + vec2(44.0, 29.0),
        Align2::LEFT_CENTER,
        &workspace,
        W::Medium,
        12.0,
        t.muted,
    );
    ui.add_space(8.0);

    if row(ui, t, parts::Icon::Search, "Jump to", &format!("{} K", mod_key()), false).clicked() {
        actions.push(Action::Jump);
    }
    if row(ui, t, parts::Icon::Bell, "Activity", "", c.view == View::Activity).clicked() {
        actions.push(Action::Activity);
    }
    if row(ui, t, parts::Icon::Hash, "All channels", "", c.view == View::Browse).clicked() {
        actions.push(Action::Browse);
    }
    ui.add_space(8.0);

    let foot_h = 44.0;
    let height = (ui.available_height() - foot_h).max(60.0);
    ScrollArea::vertical()
        .max_height(height)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
            if heading(ui, t, "Channels", "New channel") {
                actions.push(Action::NewRoom);
            }
            for r in c.rooms.iter().filter(|r| !r.direct) {
                if room(ui, t, c, r).clicked() {
                    actions.push(Action::Open(r.id.clone()));
                }
            }
            ui.add_space(10.0);
            if heading(ui, t, "Direct messages", "New message") {
                actions.push(Action::NewDirect);
            }
            for r in c.rooms.iter().filter(|r| r.direct) {
                if room(ui, t, c, r).clicked() {
                    actions.push(Action::Open(r.id.clone()));
                }
            }
        });

    let foot = Rect::from_min_max(pos2(inner.min.x, inner.max.y - 36.0), inner.max);
    ui.painter().hline(
        foot.x_range(),
        foot.min.y - 4.0,
        Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)),
    );
    let theme = Rect::from_min_size(pos2(foot.min.x, foot.center().y - 15.0), vec2(30.0, 30.0));
    let resp = ui
        .interact(theme, Id::unique("theme-button"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    ui.painter()
        .rect_filled(theme, CornerRadius::same(8), t.surface.lerp_to_gamma(t.overlay, hover));
    let ink = t.subtle.lerp_to_gamma(t.text, hover);
    ui.painter().circle_stroke(theme.center(), 6.0, Stroke::new(1.5, ink));
    ui.painter()
        .add(egui::Shape::convex_polygon(half_circle(theme.center(), 6.0), ink, Stroke::NONE));
    if resp.on_hover_text("Theme").clicked() {
        actions.push(Action::ThemeMenu(theme));
    }
    let (status, bad) = if c.demo {
        ("Demo chats, not saved", false)
    } else if c.online {
        ("Connected", false)
    } else {
        ("Offline, connecting…", true)
    };
    let ink = if bad { t.readable(t.love, t.surface) } else { t.muted };
    parts::text(
        ui.painter(),
        pos2(foot.min.x + 40.0, foot.center().y),
        Align2::LEFT_CENTER,
        status,
        W::Medium,
        12.0,
        ink,
    );
    let gear = Rect::from_min_size(pos2(foot.max.x - 30.0, foot.center().y - 15.0), vec2(30.0, 30.0));
    if parts::icon_button(ui, t, Id::unique("settings"), gear, parts::Icon::Gear, false, false)
        .on_hover_text("Settings")
        .clicked()
    {
        actions.push(Action::Settings);
    }
}

fn half_circle(c: egui::Pos2, r: f32) -> Vec<egui::Pos2> {
    (0..=16)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / 16.0;
            c + vec2(a.cos() * r, a.sin() * r)
        })
        .collect()
}
