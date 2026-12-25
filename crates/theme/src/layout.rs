//! Layout rules for narrow windows. A tiling window manager can make any window narrow, whatever its minimum size.

use std::sync::Arc;

use eframe::egui::{
    Align, Align2, Color32, Context, Galley, Margin, Painter, Pos2, Rect, Sense, Ui, pos2,
    text::{LayoutJob, TextWrapping},
    vec2,
};

use crate::{Theme, W, font};

/// Below this width a page gives its margins to the content.
const NARROW: f32 = 640.0;

pub fn page_margin(ui: &Ui) -> Margin {
    if ui.available_width() < NARROW { Margin::same(12) } else { Margin::symmetric(24, 18) }
}

/// The inner width of a dialog: `want`, or less when the window has no room for it.
pub fn dialog_width(ctx: &Context, want: f32) -> f32 {
    want.min(ctx.content_rect().width() - 72.0)
}

/// A list and its detail panel next to each other. The detail goes under the list when it would get less than `min_detail`.
pub fn split(rect: Rect, list_w: f32, gap: f32, min_detail: f32) -> (Rect, Rect) {
    if rect.width() >= list_w + gap + min_detail {
        let list = Rect::from_min_size(rect.min, vec2(list_w, rect.height()));
        return (list, Rect::from_min_max(pos2(list.max.x + gap, rect.min.y), rect.max));
    }
    let list = Rect::from_min_size(rect.min, vec2(rect.width(), ((rect.height() - gap) * 0.45).max(0.0)));
    (list, Rect::from_min_max(pos2(rect.min.x, list.max.y + gap), rect.max))
}

/// One line of text, cut with "…" at `width`.
pub fn cut(p: &Painter, s: &str, w: W, size: f32, c: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(s.to_string(), font(w, size), c);
    job.wrap = TextWrapping::truncate_at_width(width.max(10.0));
    p.layout_job(job)
}

/// Centered text on as many lines as it needs. `center` is the middle of the first line. Returns the bottom of the last one.
pub fn centered(p: &Painter, center: Pos2, s: &str, w: W, size: f32, c: Color32, width: f32) -> f32 {
    let mut job = LayoutJob::simple(s.to_string(), font(w, size), c, width.max(10.0));
    job.halign = Align::Center;
    let g = p.layout_job(job);
    let top = center.y - g.rows.first().map_or(0.0, |r| r.height()) / 2.0;
    let bottom = top + g.size().y;
    p.galley(pos2(center.x, top), g, c);
    bottom
}

/// Page name in Bold 20 with a muted subtitle on the same baseline.
/// The rest of the row needs `keep`: first the subtitle gets shorter for it, then the name.
pub fn title(ui: &mut Ui, t: &Theme, name: &str, sub: &str, keep: f32) {
    let p = ui.painter().clone();
    let room = ui.available_width() - keep;
    let n = cut(&p, name, W::Bold, 20.0, t.text, room);
    let left = room - n.size().x - 10.0;
    let s = (!sub.is_empty() && left >= 60.0).then(|| cut(&p, sub, W::Medium, 12.0, t.muted, left));
    let w = n.size().x + s.as_ref().map_or(0.0, |s| 10.0 + s.size().x);
    let (r, _) = ui.allocate_exact_size(vec2(w, n.size().y.max(30.0)), Sense::hover());
    let nr = Align2::LEFT_CENTER.anchor_size(r.left_center(), n.size());
    p.galley(nr.min, n, t.text);
    if let Some(s) = s {
        let sr = Align2::LEFT_BOTTOM.anchor_size(pos2(nr.max.x + 10.0, nr.bottom() - 1.0), s.size());
        p.galley(sr.min, s, t.muted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detail_goes_under_the_list_in_a_narrow_window() {
        let at = |w: f32| split(Rect::from_min_size(pos2(0.0, 0.0), vec2(w, 614.0)), 380.0, 14.0, 400.0);
        let (list, detail) = at(812.0);
        assert_eq!((list.width(), detail.min.x, detail.height()), (380.0, 394.0, 614.0));
        let (list, detail) = at(456.0);
        assert_eq!((list.width(), list.height(), detail.width(), detail.min.y), (456.0, 270.0, 456.0, 284.0));
    }
}
