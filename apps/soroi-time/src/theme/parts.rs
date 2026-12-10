//! Small painted parts the views share. Ported from Upkeep, so both apps look alike. No icon font.

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use super::{Theme, W, font, motion};

pub fn text(p: &Painter, pos: Pos2, anchor: Align2, s: &str, w: W, size: f32, c: Color32) -> Rect {
    p.text(pos, anchor, s, font(w, size), c)
}

pub fn text_size(p: &Painter, s: &str, w: W, size: f32) -> Vec2 {
    p.layout_no_wrap(s.to_string(), font(w, size), Color32::PLACEHOLDER).size()
}

/// One line of text from its left center, cut with an ellipsis at `width`. Returns its rect.
#[allow(clippy::too_many_arguments)]
pub fn line(p: &Painter, left_center: Pos2, s: &str, w: W, size: f32, c: Color32, width: f32) -> Rect {
    let mut job = LayoutJob::single_section(s.to_string(), TextFormat { font_id: font(w, size), color: c, ..Default::default() });
    job.wrap = TextWrapping::truncate_at_width(width.max(20.0));
    let g = p.layout_job(job);
    let r = Rect::from_min_size(left_center - vec2(0.0, g.size().y / 2.0), g.size());
    p.galley(r.min, g, c);
    r
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Play,
    Stop,
    Gear,
    Back,
    Plus,
    Check,
    Chevron,
    Wand,
}

/// Paints an icon in a 16 px box scaled to `size`.
pub fn icon(p: &Painter, center: Pos2, ic: Icon, size: f32, c: Color32) {
    let k = size / 16.0;
    let pt = |x: f32, y: f32| center + vec2((x - 8.0) * k, (y - 8.0) * k);
    let st = Stroke::new(1.5, c);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), st));
    };
    match ic {
        Icon::Play => {
            p.add(Shape::convex_polygon(vec![pt(4.5, 2.5), pt(13.0, 8.0), pt(4.5, 13.5)], c, Stroke::NONE));
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_min_max(pt(3.5, 3.5), pt(12.5, 12.5)), CornerRadius::same((2.0 * k) as u8), c);
        }
        Icon::Gear => {
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                let (s, co) = a.sin_cos();
                line(&[(8.0 + 4.6 * co, 8.0 + 4.6 * s), (8.0 + 6.6 * co, 8.0 + 6.6 * s)]);
            }
            p.circle_stroke(pt(8.0, 8.0), 4.6 * k, st);
            p.circle_stroke(pt(8.0, 8.0), 1.8 * k, st);
        }
        Icon::Back => line(&[(10.0, 3.0), (5.0, 8.0), (10.0, 13.0)]),
        Icon::Plus => {
            line(&[(8.0, 3.0), (8.0, 13.0)]);
            line(&[(3.0, 8.0), (13.0, 8.0)]);
        }
        Icon::Check => line(&[(3.5, 8.5), (6.5, 11.5), (12.5, 4.5)]),
        Icon::Chevron => line(&[(4.5, 6.0), (8.0, 9.5), (11.5, 6.0)]),
        Icon::Wand => {
            line(&[(3.0, 13.0), (10.5, 5.5)]);
            for (x, y) in [(12.0, 2.0), (14.0, 6.0), (10.0, 1.0)] {
                p.circle_filled(pt(x, y), 0.9 * k, c);
            }
        }
    }
}

/// A key hint for this platform: macOS says Cmd for Ctrl.
pub fn key_hint(linux: &str) -> String {
    if cfg!(target_os = "macos") { linux.replace("Ctrl", "Cmd") } else { linux.to_string() }
}

pub fn kbd_size(p: &Painter, s: &str) -> Vec2 {
    let ts = text_size(p, s, W::MonoMedium, 10.0);
    vec2(ts.x + 10.0, ts.y + 2.0)
}

/// Keyboard hint box from its right center. Returns its rect.
pub fn kbd(p: &Painter, t: &Theme, right_center: Pos2, s: &str) -> Rect {
    let size = kbd_size(p, s);
    let r = Rect::from_min_size(right_center - vec2(size.x, size.y / 2.0), size);
    p.rect_filled(r, CornerRadius::same(4), t.overlay);
    text(p, r.center(), Align2::CENTER_CENTER, s, W::MonoMedium, 10.0, t.subtle);
    r
}

/// Tinted tag from its right center: text in its color on a low-opacity fill of the same color.
pub fn tag(p: &Painter, t: &Theme, right_center: Pos2, s: &str, c: Color32) -> Rect {
    let ts = text_size(p, s, W::SemiBold, 11.0);
    let r = Rect::from_min_size(right_center - vec2(ts.x + 16.0, 10.0), vec2(ts.x + 16.0, 20.0));
    p.rect_filled(r, CornerRadius::same(5), Theme::tint(c, 0.16));
    text(p, r.center(), Align2::CENTER_CENTER, s, W::SemiBold, 11.0, t.readable(c, t.overlay));
    r
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Primary,
    /// Love text on a love tint: a stop that does not shout.
    Danger,
    Secondary,
    Ghost,
}

/// Button with an optional icon before and a kbd hint after the text.
pub fn button(ui: &mut Ui, t: &Theme, label: &str, kind: Btn, ic: Option<Icon>, hint: Option<&str>) -> Response {
    sized_button(ui, t, label, kind, ic, hint, 0.0)
}

/// `button` with a minimum height, for the big Start and Stop.
pub fn sized_button(ui: &mut Ui, t: &Theme, label: &str, kind: Btn, ic: Option<Icon>, hint: Option<&str>, min_h: f32) -> Response {
    let p = ui.painter().clone();
    let size = if min_h > 30.0 { 13.0 } else { 12.0 };
    let ts = text_size(&p, label, W::SemiBold, size);
    let hint = hint.map(key_hint);
    let hs = hint.as_deref().map(|h| text_size(&p, h, W::MonoMedium, 10.0));
    let iw = if ic.is_some() { 20.0 } else { 0.0 };
    let pad = if min_h > 30.0 { 16.0 } else { 12.0 };
    let w = 2.0 * pad + iw + ts.x + hs.map_or(0.0, |h| 7.0 + h.x);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, (ts.y + 12.0).max(min_h)), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let (fill, tc) = match kind {
        Btn::Primary => (t.iris.lerp_to_gamma(t.text, 0.12 * hover), t.on_accent(t.iris)),
        Btn::Danger => (Theme::tint(t.love, 0.16 + 0.10 * hover), t.readable(t.love, t.surface)),
        Btn::Secondary => (t.overlay.lerp_to_gamma(t.hl_med, hover), t.text),
        Btn::Ghost => (t.hl_med.gamma_multiply(0.7 * hover), t.subtle.lerp_to_gamma(t.text, hover)),
    };
    p.rect_filled(rect, CornerRadius::same(if min_h > 30.0 { 8 } else { 6 }), fill);
    let mut x = rect.min.x + pad;
    if let Some(ic) = ic {
        icon(&p, pos2(x + 6.0, rect.center().y), ic, if min_h > 30.0 { 13.0 } else { 12.0 }, tc);
        x += iw;
    }
    let left = pos2(x, rect.center().y);
    text(&p, left, Align2::LEFT_CENTER, label, W::SemiBold, size, tc);
    if let Some(h) = &hint {
        let at = left + vec2(ts.x + 7.0, 0.0);
        text(&p, at, Align2::LEFT_CENTER, h, W::MonoMedium, 10.0, tc.gamma_multiply(0.7));
    }
    resp
}

/// Square icon button with a hover fill.
pub fn icon_button(ui: &mut Ui, t: &Theme, ic: Icon) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(29.0, 29.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), t.surface.lerp_to_gamma(t.overlay, hover));
    icon(p, rect.center(), ic, 15.0, t.subtle.lerp_to_gamma(t.text, hover));
    resp
}

/// An on and off switch. Returns true when clicked.
pub fn switch(ui: &mut Ui, t: &Theme, on: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 18.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let k = motion::toggle(ui.ctx(), resp.id.with("on"), on);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(9), t.hl_high.lerp_to_gamma(t.iris, k));
    let knob = if k > 0.5 { t.on_accent(t.iris) } else { t.surface };
    p.circle_filled(pos2(rect.min.x + 9.0 + k * 12.0, rect.center().y), 6.0, knob);
    resp.clicked()
}
