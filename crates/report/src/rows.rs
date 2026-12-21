use eframe::egui::{Align2, CornerRadius, CursorIcon, Rect, Response, Sense, Ui, pos2, vec2};
use soroi_desktop_theme::{Theme, W, font, motion};

const ROW_H: f32 = 44.0;

/// What the person did in [`rows`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rows {
    /// The crash reports switch changed. Save the setting.
    pub toggled: bool,
    /// "Report a bug" was clicked. Open the [`crate::BugDialog`].
    pub report: bool,
}

/// The crash reports switch and "Report a bug", for a menu or a Settings page.
pub fn rows(ui: &mut Ui, t: &Theme, on: &mut bool, width: f32) -> Rows {
    let toggled = crash_toggle(ui, t, on, width);
    let report = bug_row(ui, t, width);
    Rows { toggled, report }
}

fn row(ui: &mut Ui, t: &Theme, width: f32, label: &str, note: &str) -> (Rect, Response) {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, ROW_H), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    if hover > 0.0 {
        p.rect_filled(rect, CornerRadius::same(6), t.hl_med.gamma_multiply(0.7 * hover));
    }
    let x = rect.min.x + 10.0;
    p.text(pos2(x, rect.center().y - 8.0), Align2::LEFT_CENTER, label, font(W::SemiBold, 13.0), t.text);
    p.text(pos2(x, rect.center().y + 9.0), Align2::LEFT_CENTER, note, font(W::Medium, 11.0), t.muted);
    (rect, resp)
}

/// "Send crash reports" with a switch. Flips `on` on click, applies it at once and returns true.
pub fn crash_toggle(ui: &mut Ui, t: &Theme, on: &mut bool, width: f32) -> bool {
    let note = if *on { "After a crash, the next start sends it" } else { "Nothing is sent by itself" };
    let toggled = switch_row(ui, t, on, "Send crash reports", note, width);
    if toggled {
        crate::set_enabled(*on);
    }
    toggled
}

/// A row with a switch. Flips `on` on click and returns true.
pub fn switch_row(ui: &mut Ui, t: &Theme, on: &mut bool, label: &str, note: &str, width: f32) -> bool {
    let (rect, resp) = row(ui, t, width, label, note);
    let k = motion::toggle(ui.ctx(), resp.id.with("on"), *on);
    let sw = Rect::from_center_size(pos2(rect.max.x - 25.0, rect.center().y), vec2(30.0, 18.0));
    let p = ui.painter();
    p.rect_filled(sw, CornerRadius::same(9), t.hl_high.lerp_to_gamma(t.iris, k));
    let knob = if k > 0.5 { t.on_accent(t.iris) } else { t.surface };
    p.circle_filled(pos2(sw.min.x + 9.0 + k * 12.0, sw.center().y), 6.0, knob);
    if resp.clicked() {
        *on = !*on;
    }
    resp.clicked()
}

/// "Report a bug". Returns true on click.
pub fn bug_row(ui: &mut Ui, t: &Theme, width: f32) -> bool {
    let (rect, resp) = row(ui, t, width, "Report a bug", "Tell the Soroi team what went wrong");
    let p = ui.painter();
    p.text(rect.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, "\u{2192}", font(W::Medium, 13.0), t.subtle);
    resp.clicked()
}
