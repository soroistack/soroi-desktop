//! The Soroi Files row of the settings menu: connect, wait for the browser, or disconnect.

use eframe::egui::{Align2, CornerRadius, CursorIcon, Rect, Sense, Ui, pos2, vec2};

use crate::net::Net;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, motion};

const ROW_H: f32 = 44.0;

pub enum Act {
    Connect,
    Cancel,
    Disconnect,
}

pub fn settings_row(ui: &mut Ui, t: &Theme, net: &Net, width: f32) -> Option<Act> {
    let (note, action, act) = match (&net.soroi, net.signing_in()) {
        (_, true) => ("Finish the sign-in in the browser".to_string(), "Cancel", Act::Cancel),
        (Some(a), false) => (format!("{} in {}", a.email, a.workspace), "Disconnect", Act::Disconnect),
        (None, false) => ("Show your Soroi files in the sidebar".to_string(), "Connect", Act::Connect),
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(6), t.hl_med.gamma_multiply(0.7));
    }
    parts::icon(p, pos2(rect.min.x + 18.0, rect.center().y), Icon::Cloud, 15.0, t.subtle);
    let x = rect.min.x + 34.0;
    let act_rect = parts::text(p, rect.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, action, W::SemiBold, 12.5, t.iris);
    let clip = p.with_clip_rect(rect.with_max_x(act_rect.min.x - 8.0));
    parts::text(&clip, pos2(x, rect.center().y - 8.0), Align2::LEFT_CENTER, "Soroi Files", W::SemiBold, 13.0, t.text);
    parts::text(&clip, pos2(x, rect.center().y + 9.0), Align2::LEFT_CENTER, &note, W::Medium, 11.0, t.muted);
    resp.clicked().then_some(act)
}

/// "Send to Sign" with a switch. Flips `on` on click and returns true.
pub fn sign_toggle(ui: &mut Ui, t: &Theme, on: &mut bool, width: f32) -> bool {
    let note = if *on { "The file menu sends files to Soroi Sign" } else { "Adds Send to Sign to the file menu" };
    let (rect, resp) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(6), t.hl_med.gamma_multiply(0.7));
    }
    parts::icon(p, pos2(rect.min.x + 18.0, rect.center().y), Icon::Sign, 15.0, t.subtle);
    let x = rect.min.x + 34.0;
    parts::text(p, pos2(x, rect.center().y - 8.0), Align2::LEFT_CENTER, "Send to Sign", W::SemiBold, 13.0, t.text);
    parts::text(p, pos2(x, rect.center().y + 9.0), Align2::LEFT_CENTER, note, W::Medium, 11.0, t.muted);
    let k = motion::toggle(ui.ctx(), resp.id.with("on"), *on);
    let sw = Rect::from_center_size(pos2(rect.max.x - 25.0, rect.center().y), vec2(30.0, 18.0));
    p.rect_filled(sw, CornerRadius::same(9), t.hl_high.lerp_to_gamma(t.iris, k));
    let knob = if k > 0.5 { t.on_accent(t.iris) } else { t.surface };
    p.circle_filled(pos2(sw.min.x + 9.0 + k * 12.0, sw.center().y), 6.0, knob);
    if resp.clicked() {
        *on = !*on;
        return true;
    }
    false
}
