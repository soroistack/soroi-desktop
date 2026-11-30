//! The chat page: questions and streamed answers, newest at the bottom.

use std::time::Duration;

use eframe::egui::{self, Align2, Label, Margin, RichText, ScrollArea, Sense, Stroke, Ui, vec2};

use super::{Chat, markdown};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font};

pub fn show(ui: &mut Ui, t: &Theme, chat: &Chat) {
    if chat.exchanges.is_empty() {
        empty(ui, t);
        return;
    }
    ScrollArea::vertical().id_salt("chat").auto_shrink([false, false]).stick_to_bottom(true).show(ui, |ui| {
        egui::Frame::NONE.inner_margin(Margin { left: 22, right: 22, top: 16, bottom: 20 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (i, ex) in chat.exchanges.iter().enumerate() {
                if i > 0 {
                    ui.add_space(10.0);
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                    ui.painter().hline(
                        r.x_range(),
                        r.center().y,
                        Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)),
                    );
                    ui.add_space(10.0);
                }
                ui.add(Label::new(RichText::new(&ex.q).font(font(W::SemiBold, 14.5)).color(t.text)).wrap());
                ui.add_space(4.0);
                if !ex.a.is_empty() {
                    markdown::show(ui, t, &ex.a);
                }
                if !ex.done {
                    let label = ex
                        .tool
                        .clone()
                        .unwrap_or_else(|| if ex.a.is_empty() { "Thinking".into() } else { String::new() });
                    working(ui, t, &label);
                }
                if let Some(e) = &ex.error {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                        parts::icon(ui.painter(), r.center(), Icon::X, 13.0, t.love);
                        ui.add(
                            Label::new(RichText::new(e).font(font(W::Medium, 13.0)).color(t.readable(t.love, t.base)))
                                .wrap(),
                        );
                    });
                }
            }
        });
    });
}

/// Three dots that pulse in turn, then a status label.
fn working(ui: &mut Ui, t: &Theme, label: &str) {
    let time = ui.input(|i| i.time) as f32;
    ui.ctx().request_repaint_after(Duration::from_millis(50));
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let p = ui.painter();
    for i in 0..3 {
        let phase = (time * 4.0 - i as f32 * 0.7).sin() * 0.5 + 0.5;
        p.circle_filled(
            r.left_center() + vec2(4.0 + i as f32 * 9.0, 0.0),
            2.6,
            t.iris.gamma_multiply(0.35 + 0.65 * phase),
        );
    }
    if !label.is_empty() {
        parts::text(p, r.left_center() + vec2(34.0, 0.0), Align2::LEFT_CENTER, label, W::Medium, 12.5, t.muted);
    }
}

fn empty(ui: &mut Ui, t: &Theme) {
    let r = ui.available_rect_before_wrap();
    let p = ui.painter();
    let c = r.center() - vec2(0.0, 20.0);
    parts::glyph_tile(p, t, egui::Rect::from_center_size(c - vec2(0.0, 30.0), vec2(44.0, 44.0)), Icon::Sparkle, t.iris);
    parts::text(p, c + vec2(0.0, 14.0), Align2::CENTER_CENTER, "Ask Claude anything", W::SemiBold, 15.0, t.text);
    parts::text(
        p,
        c + vec2(0.0, 36.0),
        Align2::CENTER_CENTER,
        "Answers stream in here. Enter sends.",
        W::Regular,
        12.5,
        t.muted,
    );
}
