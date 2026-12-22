//! Small painted parts the views share. They match the other Soroi Desktop apps. No icon font.

use std::sync::Arc;

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Galley, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind,
    Ui, Vec2, epaint::text::LayoutJob, pos2, text::TextWrapping, vec2,
};

use super::{Theme, W, font, motion};

pub fn text(p: &Painter, pos: Pos2, anchor: Align2, s: &str, w: W, size: f32, c: Color32) -> Rect {
    p.text(pos, anchor, s, font(w, size), c)
}

pub fn text_size(p: &Painter, s: &str, w: W, size: f32) -> Vec2 {
    p.layout_no_wrap(s.to_string(), font(w, size), Color32::PLACEHOLDER).size()
}

/// Wrapped text cut to `rows` lines with an ellipsis. Returns the galley to paint.
pub fn wrapped(p: &Painter, s: &str, w: W, size: f32, c: Color32, width: f32, rows: usize) -> Arc<Galley> {
    let mut job = LayoutJob::simple(s.to_string(), font(w, size), c, width);
    job.wrap =
        TextWrapping { max_width: width, max_rows: rows, break_anywhere: false, overflow_character: Some('\u{2026}') };
    p.layout_job(job)
}

/// One line of text cut with an ellipsis at `width`, centered on `left_center`. Returns its rect.
pub fn cut(p: &Painter, left_center: Pos2, s: &str, w: W, size: f32, c: Color32, width: f32) -> Rect {
    let mut job = LayoutJob::simple(s.to_string(), font(w, size), c, width);
    job.wrap = TextWrapping {
        max_width: width.max(0.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('\u{2026}'),
    };
    let g = p.layout_job(job);
    let r = Rect::from_min_size(left_center - vec2(0.0, g.size().y / 2.0), g.size());
    p.galley(r.min, g, c);
    r
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Check,
    X,
    Down,
    Up,
    Folder,
    Search,
    Plus,
    Minus,
    More,
    Gear,
    Branch,
    Tag,
    Cloud,
    Stash,
    Refresh,
    Chevron,
}

/// Paints an icon in a 16 px box scaled to `size`.
pub fn icon(p: &Painter, center: Pos2, ic: Icon, size: f32, c: Color32) {
    let k = size / 16.0;
    let pt = |x: f32, y: f32| center + vec2((x - 8.0) * k, (y - 8.0) * k);
    let st = Stroke::new(1.5, c);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), st));
    };
    let closed = |pts: &[(f32, f32)]| {
        p.add(Shape::closed_line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), st));
    };
    let arc = |x: f32, y: f32, r: f32, from: f32, to: f32| -> Vec<Pos2> {
        (0..=16)
            .map(|i| {
                let a = (from + (to - from) * i as f32 / 16.0).to_radians();
                pt(x + r * a.cos(), y + r * a.sin())
            })
            .collect()
    };
    match ic {
        Icon::Check => line(&[(3.5, 8.5), (6.5, 11.5), (12.5, 4.5)]),
        Icon::X => {
            line(&[(4.0, 4.0), (12.0, 12.0)]);
            line(&[(12.0, 4.0), (4.0, 12.0)]);
        }
        Icon::Down => {
            line(&[(8.0, 2.5), (8.0, 12.5)]);
            line(&[(3.8, 8.5), (8.0, 12.7), (12.2, 8.5)]);
        }
        Icon::Up => {
            line(&[(8.0, 13.5), (8.0, 3.5)]);
            line(&[(3.8, 7.5), (8.0, 3.3), (12.2, 7.5)]);
        }
        Icon::Folder => {
            closed(&[(2.0, 4.0), (6.2, 4.0), (7.6, 5.6), (14.0, 5.6), (14.0, 12.8), (2.0, 12.8)]);
        }
        Icon::Search => {
            p.circle_stroke(pt(7.0, 7.0), 4.25 * k, st);
            line(&[(10.2, 10.2), (13.5, 13.5)]);
        }
        Icon::Plus => {
            line(&[(8.0, 3.0), (8.0, 13.0)]);
            line(&[(3.0, 8.0), (13.0, 8.0)]);
        }
        Icon::Minus => line(&[(3.0, 8.0), (13.0, 8.0)]),
        Icon::More => {
            for x in [3.0, 8.0, 13.0] {
                p.circle_filled(pt(x, 8.0), 1.4 * k, c);
            }
        }
        Icon::Gear => {
            p.circle_stroke(pt(8.0, 8.0), 2.2 * k, st);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let (s, co) = a.sin_cos();
                p.line_segment([pt(8.0 + co * 4.4, 8.0 + s * 4.4), pt(8.0 + co * 6.2, 8.0 + s * 6.2)], st);
            }
            p.circle_stroke(pt(8.0, 8.0), 4.4 * k, st);
        }
        Icon::Branch => {
            p.circle_stroke(pt(4.5, 3.6), 1.9 * k, st);
            p.circle_stroke(pt(4.5, 12.4), 1.9 * k, st);
            p.circle_stroke(pt(11.7, 5.4), 1.9 * k, st);
            line(&[(4.5, 5.5), (4.5, 10.5)]);
            line(&[(11.7, 7.3), (11.2, 8.8), (9.6, 9.5), (6.5, 9.7), (5.0, 10.5)]);
        }
        Icon::Tag => {
            closed(&[(2.5, 2.8), (8.0, 2.8), (13.6, 8.4), (8.2, 13.8), (2.5, 8.2)]);
            p.circle_filled(pt(5.6, 5.9), 1.1 * k, c);
        }
        Icon::Cloud => {
            let mut pts = arc(4.9, 9.6, 2.7, 90.0, 250.0);
            pts.extend(arc(8.0, 7.2, 3.6, 200.0, 340.0));
            pts.extend(arc(11.5, 9.8, 2.5, -80.0, 90.0));
            p.add(Shape::closed_line(pts, st));
        }
        Icon::Stash => {
            closed(&[(2.4, 8.6), (13.6, 8.6), (13.6, 13.0), (2.4, 13.0)]);
            line(&[(3.8, 5.8), (12.2, 5.8)]);
            line(&[(5.2, 3.0), (10.8, 3.0)]);
        }
        Icon::Refresh => {
            p.add(Shape::line(arc(8.0, 8.0, 5.2, -60.0, 210.0), st));
            line(&[(10.4, 0.9), (10.9, 3.7), (8.1, 4.4)]);
        }
        Icon::Chevron => line(&[(4.0, 6.2), (8.0, 10.2), (12.0, 6.2)]),
    }
}

/// The app mark, like assets/icon.svg: a branch that leaves the trunk, on an iris tile.
pub fn brand(p: &Painter, t: &Theme, rect: Rect) {
    p.rect_filled(rect, CornerRadius::same((rect.width() * 0.24) as u8), t.iris);
    let k = rect.width() / 512.0;
    let ink = if t.dark { t.base } else { t.text };
    let at = |x: f32, y: f32| rect.min + vec2(x * k, y * k);
    let st = Stroke::new((44.0 * k).max(1.8), ink);
    p.line_segment([at(176.0, 128.0), at(176.0, 384.0)], st);
    let curve = [at(176.0, 344.0), at(176.0, 240.0), at(344.0, 292.0), at(344.0, 188.0)];
    p.add(eframe::egui::epaint::CubicBezierShape::from_points_stroke(curve, false, Color32::TRANSPARENT, st));
    for (x, y) in [(176.0, 128.0), (176.0, 384.0), (344.0, 168.0)] {
        p.circle_filled(at(x, y), 50.0 * k, ink);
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
    p.rect_filled(r, CornerRadius::same(4), t.hl_med);
    text(p, r.center(), Align2::CENTER_CENTER, s, W::MonoMedium, 10.0, t.subtle);
    r
}

/// Key hints in a row: a kbd box, then its meaning. Hints past the painter's clip edge are left
/// out whole, so a narrow window never shows half a hint.
pub fn hints(p: &Painter, t: &Theme, left_center: Pos2, items: &[(&str, &str)]) {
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Primary,
    Secondary,
    Danger,
}

/// Button with an optional icon before and a kbd hint after the text.
pub fn button(ui: &mut Ui, t: &Theme, label: &str, kind: Btn, ic: Option<Icon>, hint: Option<&str>) -> Response {
    let p = ui.painter().clone();
    let ts = text_size(&p, label, W::SemiBold, 12.0);
    let hs = hint.map(|h| text_size(&p, h, W::MonoMedium, 10.0));
    let iw = if ic.is_some() { 20.0 } else { 0.0 };
    let w = 24.0 + iw + ts.x + hs.map_or(0.0, |h| 6.0 + h.x);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, ts.y + 13.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let (fill, tc) = match kind {
        Btn::Primary => (t.iris.lerp_to_gamma(t.text, 0.12 * hover), t.on_accent(t.iris)),
        Btn::Secondary => (t.overlay.lerp_to_gamma(t.hl_med, 0.35 + 0.65 * hover), t.text),
        Btn::Danger => (t.love.lerp_to_gamma(t.text, 0.12 * hover), t.on_accent(t.love)),
    };
    let faded = if ui.is_enabled() { 1.0 } else { 0.45 };
    p.rect_filled(rect, CornerRadius::same(7), fill.gamma_multiply(faded));
    let tc = tc.gamma_multiply(faded);
    let mut x = rect.min.x + 12.0;
    if let Some(ic) = ic {
        icon(&p, pos2(x + 7.0, rect.center().y), ic, 14.0, tc);
        x += iw;
    }
    let left = pos2(x, rect.center().y);
    text(&p, left, Align2::LEFT_CENTER, label, W::SemiBold, 12.0, tc);
    if let Some(h) = hint {
        let at = left + vec2(ts.x + 6.0, 0.0);
        text(&p, at, Align2::LEFT_CENTER, h, W::MonoMedium, 10.0, tc.gamma_multiply(0.7));
    }
    resp
}

/// Toolbar button: an icon and a word with no fill until the pointer is on it. `n` is a count after the word.
pub fn tool(ui: &mut Ui, t: &Theme, ic: Icon, label: &str, n: usize) -> Response {
    let p = ui.painter().clone();
    let ts = text_size(&p, label, W::SemiBold, 12.5);
    let n = if n > 0 { n.to_string() } else { String::new() };
    let nw = if n.is_empty() { 0.0 } else { text_size(&p, &n, W::MonoMedium, 11.0).x + 16.0 };
    let (rect, resp) =
        ui.allocate_exact_size(vec2(ts.x + if label.is_empty() { 34.0 } else { 42.0 } + nw, 32.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    if hover > 0.0 {
        p.rect_filled(rect, CornerRadius::same(8), t.overlay.gamma_multiply(hover));
    }
    let y = rect.center().y;
    icon(&p, pos2(rect.min.x + 17.0, y), ic, 14.0, t.subtle.lerp_to_gamma(t.text, hover));
    let r = text(&p, pos2(rect.min.x + 30.0, y), Align2::LEFT_CENTER, label, W::SemiBold, 12.5, t.text);
    if !n.is_empty() {
        let b = Rect::from_min_size(pos2(r.max.x + 6.0, y - 9.0), vec2(nw - 5.0, 18.0));
        p.rect_filled(b, CornerRadius::same(9), Theme::tint(t.iris, 0.2));
        text(&p, b.center(), Align2::CENTER_CENTER, &n, W::MonoMedium, 11.0, t.readable(t.iris, t.overlay));
    }
    resp
}

/// Square icon button with a hover fill.
pub fn icon_button(ui: &mut Ui, t: &Theme, ic: Icon, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    if hover > 0.0 {
        p.rect_filled(rect, CornerRadius::same(7), t.hl_med.gamma_multiply(hover));
    }
    icon(p, rect.center(), ic, size * 0.5, t.subtle.lerp_to_gamma(t.text, hover));
    resp
}

/// A box with a check mark and a word after it. Returns true on click.
pub fn check(ui: &mut Ui, t: &Theme, on: bool, label: &str) -> bool {
    let p = ui.painter().clone();
    let w = text_size(&p, label, W::Medium, 13.0).x + 28.0;
    let (r, resp) = ui.allocate_exact_size(vec2(w, 26.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let b = Rect::from_center_size(pos2(r.min.x + 9.0, r.center().y), vec2(18.0, 18.0));
    let fill = if on { t.iris } else { t.hl_med.lerp_to_gamma(t.hl_high, hover) };
    p.rect_filled(b, CornerRadius::same(5), fill);
    if on {
        icon(&p, b.center(), Icon::Check, 13.0, t.on_accent(t.iris));
    }
    text(&p, pos2(b.max.x + 9.0, r.center().y), Align2::LEFT_CENTER, label, W::Medium, 13.0, t.text);
    resp.clicked()
}

pub fn spinner(p: &Painter, t: &Theme, c: Pos2, r: f32, time: f32) {
    let start = time * 5.0;
    let pts = (0..=20).map(|i| {
        let a = start + i as f32 / 20.0 * 4.2;
        c + vec2(a.cos(), a.sin()) * r
    });
    p.add(Shape::line(pts.collect(), Stroke::new(1.8, t.iris)));
}

/// A small theme sample: its page color with three accents.
pub fn swatch(p: &Painter, t: &Theme, sample: &Theme, r: Rect) {
    p.rect(r, CornerRadius::same(6), sample.base, Stroke::new(1.0, t.hl_med), StrokeKind::Inside);
    for (i, c) in [sample.iris, sample.foam, sample.love].into_iter().enumerate() {
        p.circle_filled(pos2(r.min.x + 10.0 + i as f32 * 10.0, r.center().y), 3.5, c);
    }
}

/// Floating panel frame: overlay fill and a soft shadow, no border.
pub fn float_frame(t: &Theme) -> eframe::egui::Frame {
    eframe::egui::Frame::NONE.fill(t.overlay).corner_radius(12).shadow(t.shadow())
}
