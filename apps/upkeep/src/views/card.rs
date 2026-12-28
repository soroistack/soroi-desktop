use eframe::egui::{
    Align2, Color32, CornerRadius, Painter, Rect, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
};

use crate::theme::parts;
use crate::theme::{Theme, W};

pub const HEIGHT: f32 = 124.0;
pub const NARROW_HEIGHT: f32 = 92.0;
pub const PAD: f32 = 16.0;
pub const RADIUS: u8 = 10;

pub struct Stat<'a> {
    pub head: &'a str,
    pub corner: String,
    pub value: String,
    pub value_color: Color32,
    pub sub: String,
    /// How full the card is, from 0 to 1. The card fills to it.
    pub level: f32,
    pub level_color: Color32,
}

/// Name and a corner note on top, a big value with a note under it. The card fills from the left to the level.
pub fn stat(p: &Painter, t: &Theme, r: Rect, s: &Stat) {
    p.rect_filled(r, CornerRadius::same(RADIUS), t.surface);
    fill(p, r, s.level, s.level_color);
    head(p, t, r, s.head, &s.corner);
    let v = parts::text(p, pos2(r.min.x + PAD, r.min.y + 52.0), Align2::LEFT_CENTER, &s.value, W::MonoMedium, 22.0, s.value_color);
    line(p, pos2(r.min.x + PAD, v.max.y + 3.0), &s.sub, W::Medium, 11.0, t.muted, r.width() - 2.0 * PAD);
}

/// One line of text, cut with an ellipsis at `width`.
pub fn line(p: &Painter, top_left: eframe::egui::Pos2, s: &str, w: W, size: f32, c: Color32, width: f32) {
    let mut job = LayoutJob::single_section(s.to_string(), TextFormat { font_id: crate::theme::font(w, size), color: c, ..Default::default() });
    job.wrap = TextWrapping::truncate_at_width(width.max(20.0));
    p.galley(top_left, p.layout_job(job), c);
}

/// The card fills from the left up to `frac`, like an htop meter.
pub fn fill(p: &Painter, r: Rect, frac: f32, color: Color32) {
    let w = r.width() * frac.clamp(0.0, 1.0);
    if w < 0.5 {
        return;
    }
    let right = if r.width() - w < RADIUS as f32 { RADIUS } else { 0 };
    let corners = CornerRadius { nw: RADIUS, sw: RADIUS, ne: right, se: right };
    p.rect_filled(Rect::from_min_max(r.min, pos2(r.min.x + w, r.max.y)), corners, Theme::tint(color, 0.2));
}

/// Card name, and a corner note when both fit on the line.
pub fn head(p: &Painter, t: &Theme, r: Rect, name: &str, corner: &str) {
    let top = r.min.y + 20.0;
    let n = parts::text(p, pos2(r.min.x + PAD, top), Align2::LEFT_CENTER, name, W::SemiBold, 13.0, t.text);
    let cw = parts::text_size(p, corner, W::MonoMedium, 11.0).x;
    if n.max.x + 12.0 + cw <= r.max.x - PAD {
        parts::text(p, pos2(r.max.x - PAD, top), Align2::RIGHT_CENTER, corner, W::MonoMedium, 11.0, t.muted);
    }
}
