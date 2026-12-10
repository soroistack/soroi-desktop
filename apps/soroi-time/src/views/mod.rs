pub mod settings;
pub mod timer;

use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Frame, Id, Label, Layout, Margin, Rect, Response, RichText, Sense,
    TextEdit, Ui, pos2, vec2,
};

use crate::app::App;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font, motion};

pub const PAD: i8 = 16;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    egui::CentralPanel::default().frame(Frame::NONE.fill(t.base).inner_margin(Margin::same(PAD))).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        // The fade at a scroll edge paints gray on light themes.
        ui.spacing_mut().scroll.fade.strength = 0.0;
        header(ui, t, app);
        ui.add_space(6.0);
        if app.signed_out {
            problem(ui, t, "Soroi Time refused this computer's token. Connect again in Settings.");
        }
        if let Some(e) = app.error.clone() {
            problem(ui, t, &e);
        }
        if app.settings_open {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| settings::show(ui, t, app));
        } else {
            timer::show(ui, t, app);
        }
    });
}

/// Logo, name and where the hours live. Settings opens from the gear and closes from the arrow.
fn header(ui: &mut Ui, t: &Theme, app: &mut App) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let p = ui.painter().clone();
    let mut x = rect.min.x;
    if app.settings_open {
        let back = Rect::from_min_size(pos2(x, rect.center().y - 14.5), vec2(29.0, 29.0));
        if ui.put(back, |ui: &mut Ui| parts::icon_button(ui, t, Icon::Back)).on_hover_text("Back  Esc").clicked() {
            app.open_settings(false);
        }
        x = back.max.x + 10.0;
        parts::text(&p, pos2(x, rect.center().y), Align2::LEFT_CENTER, "Settings", W::Bold, 17.0, t.text);
        return;
    }
    let logo = Rect::from_min_size(pos2(x, rect.center().y - 12.0), vec2(24.0, 24.0));
    crate::icon::paint_logo(&p, logo);
    x = logo.max.x + 10.0;
    let name = parts::text(&p, pos2(x, rect.center().y), Align2::LEFT_CENTER, "Time", W::Bold, 17.0, t.text);
    let mode = match (&app.account, app.demo) {
        (Some(a), false) => format!("Soroi · {}", a.workspace),
        _ => "On this computer".to_string(),
    };
    let gear = Rect::from_min_size(pos2(rect.max.x - 29.0, rect.center().y - 14.5), vec2(29.0, 29.0));
    parts::line(&p, pos2(name.max.x + 9.0, name.center().y + 1.0), &mode, W::Medium, 12.0, t.muted, gear.min.x - name.max.x - 20.0);
    let hint = format!("Settings  {}", parts::key_hint("Ctrl ,"));
    if ui.put(gear, |ui: &mut Ui| parts::icon_button(ui, t, Icon::Gear)).on_hover_text(hint).clicked() {
        app.open_settings(true);
    }
}

/// A problem in love on a tinted fill.
pub fn problem(ui: &mut Ui, t: &Theme, text: &str) {
    Frame::NONE.fill(Theme::tint(t.love, 0.12)).corner_radius(8).inner_margin(Margin::symmetric(12, 9)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(Label::new(RichText::new(text).font(font(W::Medium, 12.5)).color(t.readable(t.love, t.base))).wrap());
    });
}

pub fn card(t: &Theme) -> Frame {
    Frame::NONE.fill(t.surface).corner_radius(12).inner_margin(Margin::same(14))
}

/// A section name, with an optional value in mono at the right.
pub fn section_head(ui: &mut Ui, t: &Theme, name: &str, value: Option<&str>) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let p = ui.painter();
    parts::text(p, r.left_center(), Align2::LEFT_CENTER, name, W::SemiBold, 13.0, t.text);
    if let Some(v) = value {
        parts::text(p, r.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, v, W::MonoMedium, 13.0, t.subtle);
    }
}

/// A text field that shows focus with a brighter fill. `focus` asks for the keyboard focus once.
pub fn field(ui: &mut Ui, t: &Theme, id: Id, text: &mut String, hint: &str, focus: &mut bool) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    let focused = ui.memory(|m| m.has_focus(id));
    let k = motion::toggle(ui.ctx(), id.with("focus"), focused);
    let hover = if ui.rect_contains_pointer(rect) { 0.3 } else { 0.0 };
    ui.painter().rect_filled(rect, CornerRadius::same(8), t.overlay.lerp_to_gamma(t.hl_med, (0.7 * k).max(hover)));
    let inner = rect.shrink2(vec2(12.0, 1.0));
    let edit = TextEdit::singleline(text)
        .id(id)
        .frame(Frame::NONE)
        .hint_text(RichText::new(hint).font(font(W::Medium, 14.0)).color(t.muted))
        .font(font(W::Medium, 14.0))
        .text_color(t.text)
        .align(Align2::LEFT_CENTER)
        .desired_width(inner.width());
    let resp = ui.put(inner, edit);
    if std::mem::take(focus) {
        resp.request_focus();
    }
    resp
}

/// What a menu row shows before its label.
pub enum Lead {
    Dot(Color32),
    Icon(Icon),
}

/// A menu row: a dot or an icon, a label, a muted note at the right. The chosen row has a brighter fill.
pub fn menu_row(ui: &mut Ui, t: &Theme, lead: Lead, label: &str, note: Option<&str>, chosen: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    if chosen || resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(6), t.hl_med.gamma_multiply(if chosen { 1.0 } else { 0.6 }));
    }
    let lead_at = pos2(rect.min.x + 14.0, rect.center().y);
    match lead {
        Lead::Dot(c) => {
            p.circle_filled(lead_at, 4.0, c);
        }
        Lead::Icon(ic) => parts::icon(p, lead_at, ic, 12.0, t.subtle),
    }
    let x = rect.min.x + 26.0;
    let note_w = note.map_or(0.0, |n| parts::text_size(p, n, W::Medium, 11.0).x + 12.0);
    parts::line(p, pos2(x, rect.center().y), label, W::Medium, 13.0, t.text, rect.max.x - x - note_w - 10.0);
    if let Some(n) = note {
        parts::text(p, pos2(rect.max.x - 10.0, rect.center().y), Align2::RIGHT_CENTER, n, W::Medium, 11.0, t.muted);
    }
    resp
}

/// The frame of a menu: a raised fill and a soft shadow.
pub fn menu_frame(t: &Theme) -> Frame {
    Frame::NONE.fill(t.overlay).corner_radius(10).inner_margin(Margin::same(5)).shadow(t.shadow_sm())
}

/// A settings row: a label with a note under it, and a control at the right.
pub fn row(ui: &mut Ui, t: &Theme, label: &str, note: &str, control: impl FnOnce(&mut Ui)) {
    let w = ui.available_width();
    let h = if note.is_empty() { 34.0 } else { 46.0 };
    ui.allocate_ui_with_layout(vec2(w, h), Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_size(vec2(w, h));
        let (r, _) = ui.allocate_exact_size(vec2(w * 0.55, h - 6.0), Sense::hover());
        let p = ui.painter();
        let at = if note.is_empty() { r.center().y } else { r.center().y - 8.0 };
        parts::line(p, pos2(r.min.x, at), label, W::SemiBold, 13.0, t.text, r.width());
        if !note.is_empty() {
            parts::line(p, pos2(r.min.x, r.center().y + 9.0), note, W::Medium, 11.0, t.muted, r.width());
        }
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
}

/// Muted text that wraps.
pub fn note(ui: &mut Ui, t: &Theme, text: &str) {
    ui.add(Label::new(RichText::new(text).font(font(W::Regular, 12.5)).color(t.subtle)).wrap());
}
