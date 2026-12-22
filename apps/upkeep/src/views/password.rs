//! The password dialog. sudo waits behind it until the person answers or cancels.

use eframe::egui::{self, Align, CornerRadius, Id, Key, Layout, Margin, Modifiers, RichText, Sense, Shape, Stroke, TextEdit, pos2, vec2};

use crate::app::{App, Run};
use crate::pm;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font, layout};

pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let Some(pw) = &mut app.password else { return };
    let retry = pw.ask.retry;
    let doing = match &app.run {
        Run::Background { job, .. } => job.doing(),
        _ => "The job".into(),
    };
    let user = std::env::var("USER").unwrap_or_else(|_| "your user".into());
    let field = Id::unique("upkeep-password");
    let mut submit = false;
    let mut cancel = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
    egui::Modal::new(Id::unique("upkeep-password-modal"))
        .backdrop_color(t.shade(120))
        .frame(egui::Frame::NONE.fill(t.surface).corner_radius(14).inner_margin(Margin::same(24)).shadow(t.shadow()))
        .show(ctx, |ui| {
            ui.set_width(layout::dialog_width(ctx, 380.0));
            ui.spacing_mut().item_spacing.y = 6.0;
            let (badge, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
            let accent = if retry { t.love } else { t.iris };
            ui.painter().circle_filled(badge.center(), 22.0, Theme::tint(accent, 0.16));
            lock(ui.painter(), badge.center(), accent, t.surface);
            ui.add_space(6.0);
            ui.label(RichText::new(format!("Password for {user}")).font(font(W::SemiBold, 16.0)).color(t.text));
            let body = format!("{doing} needs root, so {} asks for your password. Upkeep forgets it when the job ends.", pm::name());
            ui.add(egui::Label::new(RichText::new(body).font(font(W::Regular, 13.0)).color(t.subtle)).wrap());
            ui.add_space(8.0);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
            let focused = ui.ctx().memory(|m| m.has_focus(field));
            let fill = if focused { t.hl_low } else { t.base };
            ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
            let inner = rect.shrink2(vec2(12.0, 1.0));
            let edit = TextEdit::singleline(&mut pw.text)
                .id(field)
                .password(true)
                .frame(egui::Frame::NONE)
                .hint_text(RichText::new("Password").font(font(W::Medium, 14.0)).color(t.muted))
                .font(font(W::Medium, 14.0))
                .text_color(t.text)
                .align(egui::Align2::LEFT_CENTER)
                .desired_width(inner.width());
            let resp = ui.put(inner, edit);
            if !focused {
                resp.request_focus();
            }
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                submit = true;
            }
            if retry {
                ui.label(RichText::new("That password did not work. Try again.").font(font(W::Medium, 12.5)).color(t.love));
            }
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if parts::button(ui, t, "Continue", Btn::Primary, Some(Icon::Check), Some("Enter")).clicked() {
                    submit = true;
                }
                if parts::button(ui, t, "Cancel", Btn::Ghost, None, Some("Esc")).clicked() {
                    cancel = true;
                }
            });
        });
    let empty = app.password.as_ref().is_none_or(|p| p.text.is_empty());
    if submit && !empty {
        let text = app.password.as_mut().map(|p| std::mem::take(&mut p.text));
        app.answer_password(text);
    } else if cancel {
        app.answer_password(None);
    }
}

/// A padlock in a 20 px box.
fn lock(p: &egui::Painter, c: egui::Pos2, col: egui::Color32, hole: egui::Color32) {
    let body = egui::Rect::from_center_size(c + vec2(0.0, 3.0), vec2(16.0, 12.0));
    p.rect_filled(body, CornerRadius::same(3), col);
    let pts: Vec<_> = (0..=16)
        .map(|i| {
            let a = std::f32::consts::PI * (1.0 + i as f32 / 16.0);
            pos2(c.x + a.cos() * 5.0, c.y - 3.0 + a.sin() * 5.0)
        })
        .collect();
    let mut shackle = vec![pos2(c.x - 5.0, body.min.y)];
    shackle.extend(pts);
    shackle.push(pos2(c.x + 5.0, body.min.y));
    p.add(Shape::line(shackle, Stroke::new(2.0, col)));
    p.circle_filled(body.center() + vec2(0.0, -0.5), 1.8, hole);
}
