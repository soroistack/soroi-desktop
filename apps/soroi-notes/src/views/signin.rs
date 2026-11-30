use eframe::egui::{self, Align2, Rect, TextEdit, Ui, UiBuilder, pos2, vec2};

use crate::app::{App, Mode};
use crate::signin;
use crate::theme::{Theme, W, font, parts};
use crate::views::primary_button;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let ctx = ui.ctx().clone();
    let full = ui.max_rect();
    let w = 380.0_f32.min(full.width() - 32.0);
    let rect = Rect::from_min_size(pos2(full.center().x - w / 2.0, full.center().y - 190.0), vec2(w, 400.0));
    let mut start = false;
    let mut cancel = false;
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    let ui = &mut child;
    let Mode::SignIn(s) = &mut app.mode else { return };
    let (mark, _) = ui.allocate_exact_size(vec2(52.0, 52.0), egui::Sense::hover());
    parts::brand(ui.painter(), t, mark);
    ui.add_space(14.0);
    let (title, _) = ui.allocate_exact_size(vec2(w, 32.0), egui::Sense::hover());
    parts::text(
        ui.painter(),
        title.left_center(),
        Align2::LEFT_CENTER,
        "Soroi Notes",
        W::SemiBold,
        26.0,
        t.text,
    );
    let (sub, _) = ui.allocate_exact_size(vec2(w, 22.0), egui::Sense::hover());
    parts::text(
        ui.painter(),
        sub.left_center(),
        Align2::LEFT_CENTER,
        "Your workspace's pages, on your desktop.",
        W::Regular,
        14.0,
        t.subtle,
    );
    ui.add_space(24.0);

    if let Some(p) = &s.pending {
        let (r, _) = ui.allocate_exact_size(vec2(w, 22.0), egui::Sense::hover());
        parts::text(
            ui.painter(),
            r.left_center(),
            Align2::LEFT_CENTER,
            "Finish signing in in your browser.",
            W::Medium,
            14.0,
            t.text,
        );
        ui.add_space(4.0);
        let (r, _) = ui.allocate_exact_size(vec2(w, 20.0), egui::Sense::hover());
        parts::text(
            ui.painter(),
            r.left_center(),
            Align2::LEFT_CENTER,
            "Confirm there, and this window opens your pages.",
            W::Regular,
            13.0,
            t.subtle,
        );
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            if parts::button(ui, t, "Open the browser again", parts::Btn::Secondary, Some(parts::Icon::External)).clicked() {
                signin::open_url(&p.url);
            }
            if parts::button(ui, t, "Cancel", parts::Btn::Ghost, None).clicked() {
                cancel = true;
            }
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    } else {
        let (r, _) = ui.allocate_exact_size(vec2(w, 18.0), egui::Sense::hover());
        parts::text(
            ui.painter(),
            r.left_center(),
            Align2::LEFT_CENTER,
            "Server",
            W::SemiBold,
            12.0,
            t.subtle,
        );
        ui.add_space(4.0);
        egui::Frame::NONE
            .fill(t.surface)
            .stroke(egui::Stroke::new(1.0, t.hl_med))
            .corner_radius(9)
            .inner_margin(egui::Margin::symmetric(12, 9))
            .show(ui, |ui| {
                let resp = ui.add(
                    TextEdit::singleline(&mut s.server)
                        .frame(egui::Frame::NONE)
                        .font(font(W::Mono, 13.0))
                        .desired_width(f32::INFINITY),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    start = true;
                }
            });
        ui.add_space(16.0);
        if primary_button(ui, t, "Sign in with browser", w).clicked() {
            start = true;
        }
        ui.add_space(12.0);
        let (r, _) = ui.allocate_exact_size(vec2(w, 36.0), egui::Sense::hover());
        let hint = "Uses your Soroi account. The app gets access to one workspace.";
        parts::text(ui.painter(), r.left_top(), Align2::LEFT_TOP, hint, W::Regular, 12.5, t.muted);
    }
    if let Some(e) = &s.error {
        ui.add_space(8.0);
        let (r, _) = ui.allocate_exact_size(vec2(w, 20.0), egui::Sense::hover());
        let e = parts::fit(ui.painter(), e, W::Medium, 13.0, w);
        parts::text(
            ui.painter(),
            r.left_center(),
            Align2::LEFT_CENTER,
            &e,
            W::Medium,
            13.0,
            t.readable(t.love, t.base),
        );
    }
    if cancel {
        s.pending = None;
    }
    if start {
        app.start_sign_in(&ctx);
    }
}
