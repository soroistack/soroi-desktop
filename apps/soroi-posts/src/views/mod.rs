pub mod activity;
pub mod queue;
pub mod settings;

use eframe::egui::{
    self, Align, Align2, CornerRadius, Frame, Id, Label, Layout, Margin, Rect, Response, RichText, Sense, TextEdit, Ui,
    pos2, vec2,
};

use crate::app::{App, Tab};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font, motion};

pub const PAD: i8 = 16;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    egui::CentralPanel::default().frame(Frame::NONE.fill(t.base).inner_margin(Margin::same(PAD))).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        // The fade at a scroll edge paints gray on light themes.
        ui.spacing_mut().scroll.fade.strength = 0.0;
        header(ui, t, app);
        ui.add_space(6.0);
        if let Some(e) = app.error.clone() {
            problem(ui, t, &e);
        }
        if !app.settings_open && app.account.is_some() {
            work(ui, t, app);
            tabs(ui, t, app);
        }
        egui::ScrollArea::vertical().id_salt(app.settings_open).auto_shrink([false, false]).show(ui, |ui| {
            if app.settings_open {
                settings::show(ui, t, app);
            } else if app.account.is_none() {
                connect(ui, t, app);
            } else {
                match app.tab {
                    Tab::Queue => queue::show(ui, t, app),
                    Tab::Activity => activity::show(ui, t, app),
                }
            }
        });
    });
}

/// Logo, name and workspace. Settings opens from the gear and closes from the arrow.
fn header(ui: &mut Ui, t: &Theme, app: &mut App) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let p = ui.painter().clone();
    if app.settings_open {
        let back = Rect::from_min_size(pos2(rect.min.x, rect.center().y - 14.5), vec2(29.0, 29.0));
        if ui.put(back, |ui: &mut Ui| parts::icon_button(ui, t, Icon::Back)).on_hover_text("Back  Esc").clicked() {
            app.settings_open = false;
        }
        parts::text(
            &p,
            pos2(back.max.x + 10.0, rect.center().y),
            Align2::LEFT_CENTER,
            "Settings",
            W::Bold,
            17.0,
            t.text,
        );
        return;
    }
    let logo = Rect::from_min_size(pos2(rect.min.x, rect.center().y - 12.0), vec2(24.0, 24.0));
    crate::icon::paint_logo(&p, logo);
    let name =
        parts::text(&p, pos2(logo.max.x + 10.0, rect.center().y), Align2::LEFT_CENTER, "Posts", W::Bold, 17.0, t.text);
    let gear = Rect::from_min_size(pos2(rect.max.x - 29.0, rect.center().y - 14.5), vec2(29.0, 29.0));
    let workspace = app.account.as_ref().map(|a| a.workspace.clone()).unwrap_or_default();
    let width = gear.min.x - name.max.x - 20.0;
    parts::line(&p, pos2(name.max.x + 9.0, name.center().y + 1.0), &workspace, W::Medium, 12.0, t.muted, width);
    let hint = format!("Settings  {}", parts::key_hint("Ctrl ,"));
    if ui.put(gear, |ui: &mut Ui| parts::icon_button(ui, t, Icon::Gear)).on_hover_text(hint).clicked() {
        app.settings_open = true;
    }
}

/// What this computer does now, with the button to start or stop it.
fn work(ui: &mut Ui, t: &Theme, app: &mut App) {
    let looks = app.status.look.is_some();
    let (title, detail) = app.work_line();
    card(t).inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        row(ui, t, &title, "", |ui| {
            if looks {
                if parts::button(ui, t, "Stop", Btn::Danger, Some(Icon::Stop), None).clicked() {
                    app.status.stop_look();
                }
            } else if !app.settings.work {
                if parts::button(ui, t, "Turn on", Btn::Secondary, None, None).clicked() {
                    app.set_work(true);
                }
            } else if app.look_asked() {
                parts::button(ui, t, "Starting", Btn::Ghost, None, None);
            } else if parts::button(ui, t, "Look now", Btn::Secondary, Some(Icon::Play), None).clicked() {
                app.look();
            }
        });
        wrapped(ui, &detail, W::Medium, 12.0, t.muted);
    });
}

fn tabs(ui: &mut Ui, t: &Theme, app: &mut App) {
    let count = app.state.as_ref().map_or(0, |s| s.queue().count());
    let queue = if count > 0 { format!("Queue  {count}") } else { "Queue".to_string() };
    ui.horizontal(|ui| {
        for (tab, label) in [(Tab::Queue, queue.as_str()), (Tab::Activity, "Activity")] {
            let size = parts::text_size(ui.painter(), label, W::SemiBold, 12.5) + vec2(22.0, 13.0);
            let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            let on = app.tab == tab;
            let k = motion::toggle(ui.ctx(), resp.id.with("on"), on || resp.hovered());
            let fill = if on { t.hl_med } else { t.overlay.gamma_multiply(k) };
            ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
            let color = if on { t.text } else { t.subtle.lerp_to_gamma(t.text, k) };
            parts::text(ui.painter(), rect.center(), Align2::CENTER_CENTER, label, W::SemiBold, 12.5, color);
            if resp.clicked() {
                app.tab = tab;
            }
        }
        if app.tab == Tab::Queue && count > 1 {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new("↑ ↓ to move").font(font(W::Medium, 12.0)).color(t.muted));
            });
        }
    });
}

fn connect(ui: &mut Ui, t: &Theme, app: &mut App) {
    ui.add_space(24.0);
    wrapped(ui, "Connect your workspace", W::Bold, 20.0, t.text);
    wrapped(
        ui,
        "Your brands and their accounts come from Soroi Posts. Claude finds threads where a product of yours helps and \
         drafts replies. You go through them here, look at each one in Rove, and press Enter to post it from the account \
         of its brand.",
        W::Regular,
        13.5,
        t.subtle,
    );
    ui.add_space(8.0);
    settings::connect(ui, t, app);
}

/// Text that wraps at the width of the window.
pub fn wrapped(ui: &mut Ui, text: &str, w: W, size: f32, color: egui::Color32) {
    ui.add(Label::new(RichText::new(text).font(font(w, size)).color(color)).wrap());
}

/// A problem in love on a tinted fill.
pub fn problem(ui: &mut Ui, t: &Theme, text: &str) {
    Frame::NONE.fill(Theme::tint(t.love, 0.12)).corner_radius(8).inner_margin(Margin::symmetric(12, 9)).show(
        ui,
        |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                Label::new(RichText::new(text).font(font(W::Medium, 12.5)).color(t.readable(t.love, t.base))).wrap(),
            );
        },
    );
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
