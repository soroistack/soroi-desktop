//! The parts of the small forms: a shaded backdrop, a floating panel and its fields.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, Id, Key, KeyboardShortcut, Margin, Modifiers, Order, Rect, Response, RichText,
    ScrollArea, Sense, TextEdit, Ui, UiBuilder, vec2,
};

use crate::theme::parts;
use crate::theme::{Theme, W, font};

pub fn show(ctx: &egui::Context, t: &Theme, name: &str, width: f32, add: impl FnOnce(&mut Ui)) {
    let screen = ctx.content_rect();
    egui::Area::new(Id::unique((name, "shade"))).order(Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
        let (r, _) = ui.allocate_exact_size(screen.size(), Sense::click());
        ui.painter().rect_filled(r, 0, Color32::from_black_alpha(if t.dark { 120 } else { 60 }));
    });
    let width = width.min(screen.width() - 80.0);
    egui::Area::new(Id::unique((name, "panel")))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, -30.0))
        .show(ctx, |ui| {
            parts::float_frame(t).inner_margin(Margin::same(22)).show(ui, |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 0.0;
                add(ui);
            });
        });
}

pub fn heading(ui: &mut Ui, t: &Theme, title: &str, note: &str) {
    let w = ui.available_width();
    let (r, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
    parts::text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, title, W::Bold, 17.0, t.text);
    if !note.is_empty() {
        ui.add_space(2.0);
        let g = parts::wrapped(ui.painter(), note, W::Medium, 12.0, t.muted, w, 3);
        let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y), Sense::hover());
        ui.painter().galley(r.min, g, t.muted);
    }
    ui.add_space(14.0);
}

pub fn label(ui: &mut Ui, t: &Theme, s: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let p = ui.painter().with_clip_rect(r);
    parts::text(&p, r.left_center(), Align2::LEFT_CENTER, s, W::Medium, 12.0, t.subtle);
}

/// The framed box of a field. `on` draws it as the current row.
pub fn frame(ui: &mut Ui, t: &Theme, h: f32, on: bool) -> (Rect, Response) {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    let fill = if on { t.surface.lerp_to_gamma(t.iris, 0.12) } else { t.base.lerp_to_gamma(t.surface, 0.6) };
    ui.painter().rect_filled(r, CornerRadius::same(8), fill);
    (r, resp)
}

/// A one-line field. Long text scrolls inside the box.
pub fn line(ui: &mut Ui, t: &Theme, id: Id, text: &mut String, hint: &str, mono: bool, focus: bool) {
    let on = ui.memory(|m| m.has_focus(id));
    let (r, _) = frame(ui, t, 36.0, on);
    let w = if mono { W::MonoMedium } else { W::Medium };
    let edit = TextEdit::singleline(text)
        .id(id)
        .frame(egui::Frame::NONE)
        .hint_text(RichText::new(hint).font(font(W::Medium, 13.0)).color(t.muted))
        .font(font(w, 13.0))
        .text_color(t.text)
        .align(Align2::LEFT_CENTER)
        .clip_text(true)
        .desired_width(r.width() - 24.0);
    let resp = ui.put(r.shrink2(vec2(12.0, 1.0)), edit);
    if focus {
        resp.request_focus();
    }
}

/// A multi-line field of fixed height. Text past the bottom scrolls, so it never leaves the box.
/// Returns the box's rect.
pub fn area(ui: &mut Ui, t: &Theme, id: Id, text: &mut String, hint: &str, h: f32, focus: bool) -> Rect {
    let on = ui.memory(|m| m.has_focus(id));
    let (r, _) = frame(ui, t, h, on);
    let inner = Rect::from_min_max(r.min + vec2(12.0, 9.0), r.max - vec2(6.0, 8.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        ScrollArea::vertical().id_salt(id.with("scroll")).auto_shrink([false, false]).stick_to_bottom(true).show(
            ui,
            |ui| {
                let edit = TextEdit::multiline(text)
                    .id(id)
                    .frame(egui::Frame::NONE)
                    .hint_text(RichText::new(hint).font(font(W::Medium, 13.0)).color(t.muted))
                    .font(font(W::Medium, 13.5))
                    .text_color(t.text)
                    .desired_width(ui.available_width() - 8.0)
                    .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter))
                    // Tab picks the login, so it must not move focus off the box.
                    // App::keys takes the Tab key first, so no tab goes into the text.
                    .lock_focus(true);
                let resp = ui.add(edit);
                if focus {
                    resp.request_focus();
                }
            },
        );
    });
    r
}

pub fn error(ui: &mut Ui, t: &Theme, e: Option<&str>) {
    let w = ui.available_width();
    ui.add_space(6.0);
    let Some(e) = e else {
        ui.add_space(16.0);
        return;
    };
    let g = parts::wrapped(ui.painter(), e, W::Medium, 12.0, t.readable(t.love, t.overlay), w, 2);
    let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y.max(16.0)), Sense::hover());
    ui.painter().galley(r.min, g, t.love);
}

/// A muted line in the place of `error`, for what happened.
pub fn note(ui: &mut Ui, t: &Theme, s: &str) {
    let w = ui.available_width();
    ui.add_space(6.0);
    let g = parts::wrapped(ui.painter(), s, W::Medium, 12.0, t.subtle, w, 2);
    let (r, _) = ui.allocate_exact_size(vec2(w, g.size().y.max(16.0)), Sense::hover());
    ui.painter().galley(r.min, g, t.subtle);
}

pub fn hints(ui: &mut Ui, t: &Theme, items: &[(&str, &str)]) {
    ui.add_space(8.0);
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    let p = ui.painter().with_clip_rect(r);
    parts::hints(&p, t, r.left_center(), items);
}
