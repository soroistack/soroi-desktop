pub mod activity;
pub mod queue;
pub mod settings;

use eframe::egui::{
    self, Align, Align2, CornerRadius, Frame, Id, Label, Layout, Margin, Rect, Response, RichText, Sense, TextEdit, Ui,
    pos2, vec2,
};

use crate::app::{App, Tab};
use crate::model::Brand;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font, motion};

pub const PAD: i8 = 16;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let working = !app.settings_open && app.account.is_some();
    let stage = working && app.tab == Tab::Queue;
    let color = app.selected().filter(|_| stage).map(|i| app.brand_color(t, &i.brand));
    let ground = color.map_or(t.base, |c| t.base.lerp_to_gamma(c, if t.dark { 0.07 } else { 0.1 }));
    let ground = parts::fade(ui.ctx(), Id::unique("ground"), ground);
    if working {
        let bar = Frame::NONE.fill(ground.lerp_to_gamma(t.text, 0.04)).inner_margin(Margin::symmetric(PAD, 0));
        egui::Panel::bottom("work").frame(bar).show_separator_line(false).show(ui, |ui| work(ui, t, app));
    }
    egui::CentralPanel::default().frame(Frame::NONE.fill(ground).inner_margin(Margin::same(PAD))).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        ui.spacing_mut().scroll.fade.strength = 0.0;
        header(ui, t, app);
        ui.add_space(8.0);
        if let Some(e) = app.error.clone() {
            problem(ui, t, &e);
        }
        if stage {
            return queue::show(ui, t, app);
        }
        egui::ScrollArea::vertical().id_salt(app.settings_open).auto_shrink([false, false]).show(ui, |ui| {
            if app.settings_open {
                settings::show(ui, t, app);
            } else if app.account.is_none() {
                connect(ui, t, app);
            } else {
                activity::show(ui, t, app);
            }
        });
    });
}

fn header(ui: &mut Ui, t: &Theme, app: &mut App) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    let p = ui.painter().clone();
    if app.settings_open {
        let back = Rect::from_min_size(pos2(rect.min.x, rect.center().y - 14.5), vec2(29.0, 29.0));
        if ui.put(back, |ui: &mut Ui| parts::icon_button(ui, t, Icon::Back)).on_hover_text("Back  Esc").clicked() {
            app.settings_open = false;
        }
        let at = pos2(back.max.x + 10.0, rect.center().y);
        parts::text(&p, at, Align2::LEFT_CENTER, "Settings", W::Bold, 18.0, t.text);
        return;
    }
    let logo = Rect::from_min_size(pos2(rect.min.x, rect.center().y - 14.0), vec2(28.0, 28.0));
    crate::icon::paint_logo(&p, logo);
    if app.account.is_some() {
        tabs(ui, t, app, pos2(logo.max.x + 14.0, rect.center().y));
    } else {
        let at = pos2(logo.max.x + 12.0, rect.center().y);
        parts::text(&p, at, Align2::LEFT_CENTER, "Posts", W::Bold, 18.0, t.text);
    }
    let gear = Rect::from_min_size(pos2(rect.max.x - 29.0, rect.center().y - 14.5), vec2(29.0, 29.0));
    let hint = format!("Settings  {}", parts::key_hint("Ctrl ,"));
    if ui.put(gear, |ui: &mut Ui| parts::icon_button(ui, t, Icon::Gear)).on_hover_text(hint).clicked() {
        app.settings_open = true;
    }
}

fn tabs(ui: &mut Ui, t: &Theme, app: &mut App, start: egui::Pos2) {
    let count = app.state.as_ref().map_or(0, |s| s.queue().count());
    let mut x = start.x;
    for (tab, label, count) in [(Tab::Queue, "Queue", count), (Tab::Activity, "Activity", 0)] {
        let size = parts::text_size(ui.painter(), label, W::Bold, 18.0);
        let number = if count > 0 { count.to_string() } else { String::new() };
        let extra = if count > 0 { parts::text_size(ui.painter(), &number, W::Bold, 18.0).x + 7.0 } else { 0.0 };
        let rect = Rect::from_min_size(pos2(x, start.y - 16.0), vec2(size.x + extra, 32.0));
        let resp = ui.interact(rect, Id::unique(("tab", label)), Sense::click());
        let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        let on = app.tab == tab;
        let k = motion::toggle(ui.ctx(), resp.id.with("on"), on || resp.hovered());
        let color = t.muted.lerp_to_gamma(t.text, k);
        parts::text(ui.painter(), rect.left_center(), Align2::LEFT_CENTER, label, W::Bold, 18.0, color);
        if count > 0 {
            parts::text(ui.painter(), rect.right_center(), Align2::RIGHT_CENTER, &number, W::Bold, 18.0, t.muted);
        }
        if resp.clicked() {
            app.tab = tab;
        }
        x = rect.max.x + 18.0;
    }
}

fn work(ui: &mut Ui, t: &Theme, app: &mut App) {
    let looks = app.status.look.is_some();
    let (title, detail) = app.work_line();
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 46.0), Layout::right_to_left(Align::Center), |ui| {
        ui.set_min_height(46.0);
        if looks {
            if parts::button(ui, t, "Stop", Btn::Danger, Some(Icon::Stop), None).clicked() {
                app.status.stop_look();
            }
        } else if !app.settings.work {
            if parts::button(ui, t, "Turn on", Btn::Secondary, None, None).clicked() {
                app.set_work(true);
            }
        } else if app.look_asked() {
            ui.label(RichText::new("Starting").font(font(W::SemiBold, 12.0)).color(t.muted));
        } else if parts::button(ui, t, "Look now", Btn::Ghost, Some(Icon::Play), None).clicked() {
            app.look();
        }
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
        let p = ui.painter();
        let mut x = rect.min.x;
        if looks {
            let beat = (ui.input(|i| i.time) * 3.0).sin() as f32 * 0.5 + 0.5;
            p.circle_filled(pos2(x + 4.0, rect.center().y), 3.0 + beat, t.iris);
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
            x += 16.0;
        }
        let width = rect.max.x - x;
        if title.is_empty() {
            parts::line(p, pos2(x, rect.center().y), &detail, W::Medium, 12.5, t.subtle, width);
        } else {
            parts::line(p, pos2(x, rect.center().y - 8.0), &title, W::SemiBold, 12.5, t.text, width);
            parts::line(p, pos2(x, rect.center().y + 8.0), &detail, W::Medium, 11.5, t.subtle, width);
        }
        resp.on_hover_text(detail);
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

pub fn sheet(t: &Theme, color: egui::Color32) -> egui::Color32 {
    if t.dark { t.base.lerp_to_gamma(color, 0.07).lerp_to_gamma(t.text, 0.07) } else { t.surface }
}

pub fn brand_block(ui: &mut Ui, t: &Theme, color: egui::Color32, brand: &Brand) -> Rect {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 56.0), Sense::hover());
    let p = ui.painter();
    let sheet = sheet(t, color);
    let ink = t.readable(color, sheet);
    p.rect_filled(rect, CornerRadius::same(14), sheet);
    let left = rect.left_center() + vec2(18.0, 0.0);
    let name = parts::line(p, left, &brand.name, W::Bold, 16.0, ink, rect.width() * 0.4);
    let mut x = name.max.x + 22.0;
    for (network, _) in &brand.accounts {
        crate::icon::network(p, network, pos2(x, left.y), 17.0, ink);
        x += 26.0;
    }
    rect
}

pub fn wrapped(ui: &mut Ui, text: &str, w: W, size: f32, color: egui::Color32) {
    ui.add(Label::new(RichText::new(text).font(font(w, size)).color(color)).wrap());
}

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

pub fn section_head(ui: &mut Ui, t: &Theme, name: &str, value: Option<&str>) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let p = ui.painter();
    parts::text(p, r.left_center(), Align2::LEFT_CENTER, name, W::SemiBold, 13.0, t.text);
    if let Some(v) = value {
        parts::text(p, r.right_center() - vec2(8.0, 0.0), Align2::RIGHT_CENTER, v, W::MonoMedium, 13.0, t.subtle);
    }
}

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

pub fn row(ui: &mut Ui, t: &Theme, label: &str, note: &str, control: impl FnOnce(&mut Ui)) {
    let h = if note.is_empty() { 40.0 } else { 50.0 };
    ui.allocate_ui_with_layout(vec2(ui.available_width(), h), Layout::right_to_left(Align::Center), |ui| {
        ui.set_min_height(h);
        control(ui);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        let p = ui.painter();
        let at = if note.is_empty() { r.center().y } else { r.center().y - 9.0 };
        parts::line(p, pos2(r.min.x, at), label, W::SemiBold, 14.0, t.text, r.width());
        if !note.is_empty() {
            parts::line(p, pos2(r.min.x, r.center().y + 9.0), note, W::Medium, 12.0, t.subtle, r.width());
        }
    });
}

pub fn note(ui: &mut Ui, t: &Theme, text: &str) {
    ui.add(Label::new(RichText::new(text).font(font(W::Regular, 12.5)).color(t.subtle)).wrap());
}
