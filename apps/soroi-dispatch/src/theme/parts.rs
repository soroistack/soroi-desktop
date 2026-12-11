//! Small painted parts the views share. They match Gangway and Lookout, so the apps look alike. No icon font.

use eframe::egui::{
    Align2, Color32, CornerRadius, Painter, Pos2, Rect, Shape, Stroke, Vec2, epaint::text::LayoutJob, pos2,
    text::TextWrapping, vec2,
};

use super::{Theme, W, font};

pub fn text(p: &Painter, pos: Pos2, anchor: Align2, s: &str, w: W, size: f32, c: Color32) -> Rect {
    p.text(pos, anchor, s, font(w, size), c)
}

pub fn text_size(p: &Painter, s: &str, w: W, size: f32) -> Vec2 {
    p.layout_no_wrap(s.to_string(), font(w, size), Color32::PLACEHOLDER).size()
}

/// Wrapped text cut to `rows` lines with "…". Returns the galley to paint.
pub fn wrapped(
    p: &Painter,
    s: &str,
    w: W,
    size: f32,
    c: Color32,
    width: f32,
    rows: usize,
) -> std::sync::Arc<eframe::egui::Galley> {
    let mut job = LayoutJob::simple(s.to_string(), font(w, size), c, width);
    job.wrap =
        TextWrapping { max_width: width, max_rows: rows, break_anywhere: false, overflow_character: Some('…') };
    p.layout_job(job)
}

/// One line of text cut with "…" at `width`. Returns the galley to paint.
pub fn cut(p: &Painter, s: &str, w: W, size: f32, c: Color32, width: f32) -> std::sync::Arc<eframe::egui::Galley> {
    let mut job = LayoutJob::simple(s.to_string(), font(w, size), c, width);
    job.wrap = TextWrapping { max_width: width, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    p.layout_job(job)
}

/// A folder outline in a 16 px box scaled to `size`.
pub fn folder(p: &Painter, center: Pos2, size: f32, c: Color32) {
    let k = size / 16.0;
    let pts = [(2.0, 4.0), (6.0, 4.0), (7.5, 5.5), (14.0, 5.5), (14.0, 12.5), (2.0, 12.5)];
    p.add(Shape::closed_line(
        pts.iter().map(|&(x, y)| center + vec2((x - 8.0) * k, (y - 8.0) * k)).collect(),
        Stroke::new(1.5, c),
    ));
}

/// The app mark, like assets/icon.svg: three board columns on a gold tile.
pub fn brand(p: &Painter, t: &Theme, rect: Rect) {
    p.rect_filled(rect, CornerRadius::same((rect.width() * 0.24) as u8), t.gold);
    let k = rect.width() / 512.0;
    let ink = if t.dark { t.base } else { t.text };
    for (x, h) in [(104.0, 288.0), (214.0, 200.0), (324.0, 120.0)] {
        let r = Rect::from_min_size(rect.min + vec2(x * k, 112.0 * k), vec2(84.0 * k, h * k));
        p.rect_filled(r, CornerRadius::same((26.0 * k).max(1.0) as u8), ink);
    }
}

pub fn kbd_size(p: &Painter, s: &str) -> Vec2 {
    let ts = text_size(p, s, W::MonoMedium, 10.0);
    vec2(ts.x + 10.0, ts.y + 2.0)
}

/// Keyboard hint box. Returns its rect.
pub fn kbd(p: &Painter, t: &Theme, left_center: Pos2, s: &str) -> Rect {
    let size = kbd_size(p, s);
    let r = Rect::from_min_size(left_center - vec2(0.0, size.y / 2.0), size);
    p.rect_filled(r, CornerRadius::same(4), t.overlay);
    text(p, r.center(), Align2::CENTER_CENTER, s, W::MonoMedium, 10.0, t.subtle);
    r
}

/// Key hints in a row: a kbd box, then its meaning. Hints past the painter's clip edge are left
/// out whole, so a narrow window never shows half a hint. Returns the right edge.
pub fn hints(p: &Painter, t: &Theme, left_center: Pos2, items: &[(&str, &str)]) -> f32 {
    let mut x = left_center.x;
    for (k, what) in items {
        let w = kbd_size(p, k).x + 6.0 + text_size(p, what, W::Medium, 12.0).x;
        if x + w > p.clip_rect().max.x {
            break;
        }
        let r = kbd(p, t, pos2(x, left_center.y), k);
        let w = text(p, pos2(r.max.x + 6.0, left_center.y), Align2::LEFT_CENTER, what, W::Medium, 12.0, t.muted);
        x = w.max.x + 16.0;
    }
    x
}

/// Tinted tag: text in its color on a low-opacity fill of the same color. Returns its rect.
pub fn tag(p: &Painter, t: &Theme, left_center: Pos2, s: &str, c: Color32) -> Rect {
    let ts = text_size(p, s, W::SemiBold, 11.0);
    let r = Rect::from_min_size(left_center - vec2(0.0, 10.0), vec2(ts.x + 16.0, 20.0));
    p.rect_filled(r, CornerRadius::same(5), Theme::tint(c, 0.16));
    text(p, r.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, s, W::SemiBold, 11.0, t.readable(c, t.overlay));
    r
}

/// Floating panel frame: overlay fill and a small shadow, no border.
pub fn float_frame(t: &Theme) -> eframe::egui::Frame {
    eframe::egui::Frame::NONE.fill(t.overlay).corner_radius(10).shadow(t.shadow_sm())
}
