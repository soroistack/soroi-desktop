//! The bottom bar of "Extract to": the user opens a folder, then extracts there.

use eframe::egui::{self, Align, CornerRadius, Layout, Rect, Ui, UiBuilder, pos2, text::{LayoutJob, TextWrapping}, vec2};

use super::dir_label;
use crate::app::App;
use crate::fs::ops;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

pub const H: f32 = 52.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    let Some(paths) = &app.extract_to else { return };
    let what = if paths.len() == 1 { ops::name_of(&paths[0]) } else { format!("{} archives", paths.len()) };
    let line = format!("Extract {what} into {}. Open another folder to change it.", dir_label(app));
    ui.painter().rect_filled(rect, CornerRadius::same(10), t.surface);
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(12.0, 0.0))).layout(Layout::right_to_left(Align::Center)));
    let ui = &mut child;
    ui.spacing_mut().item_spacing.x = 8.0;
    let ctx = ui.ctx().clone();
    if parts::button(ui, t, "Extract here", Btn::Primary, Some(Icon::Download), Some(&parts::key_hint("Ctrl Enter"))).clicked() {
        app.extract_to_here(&ctx);
    }
    if parts::button(ui, t, "Cancel", Btn::Ghost, None, Some("Esc")).clicked() {
        app.extract_to = None;
    }
    let left = ui.available_rect_before_wrap();
    let mut job = LayoutJob::single_section(line, egui::TextFormat { font_id: font(W::SemiBold, 13.0), color: t.text, ..Default::default() });
    job.wrap = TextWrapping::truncate_at_width((left.width() - 14.0).max(0.0));
    let g = ui.painter().layout_job(job);
    ui.painter().galley(pos2(left.min.x + 6.0, left.center().y - g.size().y / 2.0), g, t.text);
}
