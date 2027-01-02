//! The first screen: chats live on a Soroi Chat server, so the app needs an account.

use eframe::egui::{Id, Key, Rect, Sense, Ui, UiBuilder, vec2};

use crate::app::Connect;
use crate::signin;
use crate::theme::{Theme, W, parts};
use crate::views::{field, line, primary_button};

/// Returns true when the person wants to connect.
pub fn show(ui: &mut Ui, t: &Theme, c: &mut Connect) -> bool {
    let full = ui.max_rect();
    let w = 380.0_f32.min(full.width() - 40.0);
    let r = Rect::from_min_size(
        full.min + vec2((full.width() - w) / 2.0, (full.height() * 0.24).max(24.0)),
        vec2(w, full.height()),
    );
    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
    let ui = &mut u;
    ui.spacing_mut().item_spacing = vec2(0.0, 6.0);
    let (logo, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
    parts::brand(ui.painter(), logo);
    ui.add_space(12.0);
    line(ui, "Chat", W::SemiBold, 24.0, t.text);
    let mut connect = false;
    if let Some(p) = &c.pending {
        line(
            ui,
            "Finish signing in in your browser. Your chats open here right after.",
            W::Regular,
            14.0,
            t.subtle,
        );
        ui.add_space(10.0);
        let mut cancel = false;
        ui.horizontal(|ui| {
            if parts::button(ui, t, "Open the browser again", parts::Btn::Secondary, Some(parts::Icon::External)).clicked() {
                signin::open_url(&p.url);
            }
            ui.add_space(6.0);
            cancel = parts::button(ui, t, "Cancel", parts::Btn::Ghost, None).clicked();
        });
        if cancel {
            c.pending = None;
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    } else {
        line(
            ui,
            "Your personal chats and the channels of your Soroi workspaces, in a window of their own.",
            W::Regular,
            14.0,
            t.subtle,
        );
        ui.add_space(14.0);
        line(ui, "Server", W::SemiBold, 11.5, t.muted);
        let f = field(ui, t, Id::unique("connect-server"), &mut c.server, "https://chat.soroi.dev", true);
        connect |= f.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        ui.add_space(8.0);
        connect |= primary_button(ui, t, "Connect to Soroi", w).clicked();
    }
    if let Some(e) = &c.error {
        ui.add_space(4.0);
        line(ui, e, W::Medium, 13.0, t.readable(t.love, t.base));
    }
    connect
}
