pub mod balances;
pub mod editor;
pub mod group;
pub mod groups;
pub mod settings;
pub mod welcome;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Frame, Id, Margin, Order, Rect, Response, Sense, TextEdit, Ui, UiBuilder, pos2, vec2,
};

use crate::app::{App, SyncStatus, Toast};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font};

pub const TOP_H: f32 = 52.0;
pub const SIDE_W: f32 = 248.0;
pub const RIGHT_W: f32 = 312.0;

/// One line about sync, for the top bar and Settings.
pub fn sync_line(app: &App) -> String {
    let waiting = app.waiting();
    let wait = if waiting == 1 { " · 1 change waits".to_string() } else if waiting > 1 { format!(" · {waiting} changes wait") } else { String::new() };
    match &app.sync_status {
        SyncStatus::Off if app.demo => "Demo groups, kept in memory".into(),
        SyncStatus::Off => "Not signed in".into(),
        SyncStatus::Syncing => format!("Syncing…{wait}"),
        SyncStatus::Done(at) => {
            let s = at.elapsed().as_secs();
            let base = if s < 60 { "Synced just now".to_string() } else { format!("Synced {} min ago", s / 60) };
            format!("{base}{wait}")
        }
        SyncStatus::Offline(_) => format!("Offline{wait}"),
        SyncStatus::Failed(e) => format!("Not synced: {e}"),
    }
}

/// The app mark, like assets/icon.svg: two halves of a coin pulled apart, on a dark tile.
pub fn brand(p: &egui::Painter, rect: Rect) {
    let k = rect.width() / 32.0;
    let at = |x: f32, y: f32| rect.min + vec2(x * k, y * k);
    let cyan = Color32::from_rgb(0x6c, 0xc4, 0xe0);
    p.rect_filled(rect, CornerRadius::same((7.0 * k) as u8), Color32::from_rgb(0x16, 0x1b, 0x2b));
    let half = |cx: f32, cy: f32, left: bool, c: Color32| {
        let pts: Vec<egui::Pos2> = (0..=18)
            .map(|i| {
                let a = (90.0 + 180.0 * i as f32 / 18.0).to_radians();
                let x = if left { cx + 8.0 * a.cos() } else { cx - 8.0 * a.cos() };
                at(x, cy + 8.0 * a.sin())
            })
            .collect();
        p.add(egui::Shape::convex_polygon(pts, c, egui::Stroke::NONE));
    };
    half(14.6, 17.4, true, cyan);
    half(17.4, 14.6, false, cyan.gamma_multiply(0.55));
}

pub fn shell(ui: &mut Ui, t: &Theme, app: &mut App) {
    let full = ui.max_rect();
    ui.painter().rect_filled(full, 0.0, t.base);
    if app.account.is_none() && !app.demo {
        ui.scope_builder(UiBuilder::new().max_rect(full), |ui| welcome::show(ui, t, app));
        return;
    }
    let top = Rect::from_min_size(full.min, vec2(full.width(), TOP_H));
    ui.scope_builder(UiBuilder::new().max_rect(top), |ui| top_bar(ui, t, app));
    let body = Rect::from_min_max(pos2(full.min.x, top.max.y), full.max);
    let side = Rect::from_min_max(body.min, pos2(body.min.x + SIDE_W, body.max.y));
    ui.painter().rect_filled(side, 0.0, t.surface);
    ui.scope_builder(UiBuilder::new().max_rect(side), |ui| groups::sidebar(ui, t, app));
    // The balances column needs room; below that they move into a tab.
    let wide = body.width() >= SIDE_W + RIGHT_W + 640.0;
    let right = Rect::from_min_max(pos2(body.max.x - RIGHT_W, body.min.y), body.max);
    let main = Rect::from_min_max(pos2(side.max.x, body.min.y), pos2(if wide { right.min.x } else { body.max.x }, body.max.y));
    if app.group().is_none() {
        ui.scope_builder(UiBuilder::new().max_rect(main), |ui| group::empty(ui, t, app));
        return;
    }
    ui.scope_builder(UiBuilder::new().max_rect(main), |ui| group::show(ui, t, app, !wide));
    if wide {
        ui.painter().rect_filled(right, 0.0, t.surface);
        ui.scope_builder(UiBuilder::new().max_rect(right), |ui| balances::show(ui, t, app));
    }
}

fn top_bar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let r = ui.max_rect();
    let p = ui.painter().clone();
    p.rect_filled(r, 0.0, t.surface);
    let mark = Rect::from_center_size(pos2(r.min.x + 32.0, r.center().y), vec2(24.0, 24.0));
    brand(&p, mark);
    parts::text(&p, pos2(mark.max.x + 10.0, r.center().y), Align2::LEFT_CENTER, "Split", W::SemiBold, 15.0, t.text);
    let gear = Rect::from_center_size(pos2(r.max.x - 32.0, r.center().y), vec2(29.0, 29.0));
    let open = ui.scope_builder(UiBuilder::new().max_rect(gear), |ui| parts::icon_button(ui, t, Icon::Gear, app.settings_open)).inner;
    if open.on_hover_text("Settings").clicked() {
        app.settings_open = true;
    }
    let line = sync_line(app);
    let color = match app.sync_status {
        SyncStatus::Failed(_) => t.readable(t.love, t.surface),
        SyncStatus::Offline(_) => t.readable(t.gold, t.surface),
        _ => t.muted,
    };
    let text = parts::text(&p, pos2(gear.min.x - 12.0, r.center().y), Align2::RIGHT_CENTER, &line, W::Medium, 12.0, color);
    if let SyncStatus::Offline(e) = &app.sync_status {
        let resp = ui.interact(text, Id::unique("offline-why"), Sense::hover());
        resp.on_hover_text(format!("Edits are saved here and go to the web app when the connection is back.\n{e}"));
    }
}

/// A text field on a tinted fill, without a border.
pub fn field(ui: &mut Ui, t: &Theme, id: &str, text: &mut String, hint: &str, width: f32, mono: bool) -> Response {
    Frame::NONE
        .fill(t.base)
        .corner_radius(7)
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.add(
                TextEdit::singleline(text)
                    .id(Id::unique(id))
                    .frame(Frame::NONE)
                    .hint_text(egui::RichText::new(hint).color(t.muted))
                    .font(font(if mono { W::Mono } else { W::Regular }, 13.0))
                    .text_color(t.text)
                    .desired_width(width - 20.0),
            )
        })
        .inner
}

/// A small label above a field.
pub fn caption(ui: &mut Ui, t: &Theme, s: &str) {
    ui.label(egui::RichText::new(s).font(font(W::SemiBold, 11.5)).color(t.subtle));
}

pub fn wrapped(ui: &mut Ui, t: &Theme, s: &str, w: W, size: f32, c: Color32) {
    let width = ui.available_width();
    let galley = ui.fonts_mut(|f| f.layout(s.to_string(), font(w, size), c, width));
    let (r, _) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
    ui.painter().galley(r.min, galley, t.text);
}

/// A full-width primary button.
pub fn wide_button(ui: &mut Ui, t: &Theme, label: &str, width: f32) -> Response {
    let (r, resp) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let fill = if resp.hovered() { t.iris.lerp_to_gamma(t.text, 0.12) } else { t.iris };
    ui.painter().rect_filled(r, CornerRadius::same(8), fill);
    parts::text(ui.painter(), r.center(), Align2::CENTER_CENTER, label, W::SemiBold, 13.0, t.on_accent(t.iris));
    resp
}

/// Positive nets in the calm accent, negative in red, zero muted.
pub fn net_color(t: &Theme, net: i64, bg: Color32) -> Color32 {
    match net.signum() {
        1 => t.readable(t.foam, bg),
        -1 => t.readable(t.love, bg),
        _ => t.muted,
    }
}

/// A dialog over a shaded window. Returns true when the shade was clicked or Esc pressed.
pub fn dialog(ctx: &egui::Context, t: &Theme, id: &str, width: f32, body: impl FnOnce(&mut Ui, f32)) -> bool {
    let screen = ctx.content_rect();
    let mut close = false;
    egui::Area::new(Id::unique((id, "shade"))).order(Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
        let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
        ui.painter().rect_filled(r, 0.0, t.shade(if t.dark { 120 } else { 60 }));
        close |= resp.clicked();
    });
    let w = width.min(screen.width() - 32.0);
    egui::Area::new(Id::unique(id)).order(Order::Tooltip).fixed_pos(pos2(screen.center().x - w / 2.0, screen.min.y + 56.0)).show(ctx, |ui| {
        Frame::NONE.fill(t.surface).corner_radius(12).shadow(t.shadow()).inner_margin(22).show(ui, |ui| {
            let inner = w - 44.0;
            ui.set_width(inner);
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            body(ui, inner);
        });
    });
    close || ctx.input(|i| i.key_pressed(egui::Key::Escape))
}

/// The toast at the bottom. Returns the entry to restore when its Undo was clicked.
pub fn toast(ctx: &egui::Context, t: &Theme, toast: &Toast, alpha: f32) -> Option<(String, String)> {
    let mut undo = None;
    egui::Area::new(Id::unique("toast")).order(Order::Foreground).anchor(Align2::CENTER_BOTTOM, vec2(0.0, -40.0)).show(ctx, |ui| {
        ui.set_opacity(alpha);
        Frame::NONE.fill(t.overlay).corner_radius(10).shadow(t.shadow_sm()).inner_margin(Margin { left: 14, right: 12, top: 9, bottom: 9 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                let (ic, c) = if toast.ok { (Icon::Check, t.foam) } else { (Icon::X, t.love) };
                parts::icon(ui.painter(), r.center(), ic, 15.0, c);
                ui.add(egui::Label::new(egui::RichText::new(&toast.text).font(font(W::Medium, 13.0)).color(t.text)).wrap_mode(egui::TextWrapMode::Extend));
                if let Some(u) = &toast.undo {
                    ui.add_space(6.0);
                    if parts::button(ui, t, "Undo", parts::Btn::Ghost, Some(Icon::Undo), None).clicked() {
                        undo = Some(u.clone());
                    }
                }
            });
        });
    });
    undo
}
