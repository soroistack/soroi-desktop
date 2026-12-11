//! Small painted parts the views share. They match the other Soroi Desktop apps. No icon font.

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, pos2,
    vec2,
};

use super::{Theme, W, font, motion};

pub fn text(p: &Painter, pos: Pos2, anchor: Align2, s: &str, w: W, size: f32, c: Color32) -> Rect {
    p.text(pos, anchor, s, font(w, size), c)
}

pub fn text_size(p: &Painter, s: &str, w: W, size: f32) -> Vec2 {
    p.layout_no_wrap(s.to_string(), font(w, size), Color32::PLACEHOLDER).size()
}

/// Text cut with an ellipsis to fit `max` width.
pub fn fit(p: &Painter, s: &str, w: W, size: f32, max: f32) -> String {
    if text_size(p, s, w, size).x <= max {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let cut: String = chars[..mid].iter().collect::<String>() + "\u{2026}";
        if text_size(p, &cut, w, size).x <= max {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    chars[..lo].iter().collect::<String>().trim_end().to_string() + "\u{2026}"
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Check,
    X,
    Down,
    Up,
    Play,
    Pause,
    Trash,
    Folder,
    Search,
    Plus,
    Gear,
    Link,
    List,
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
        Icon::Play => {
            let pts = vec![pt(4.5, 2.8), pt(13.2, 8.0), pt(4.5, 13.2)];
            p.add(Shape::convex_polygon(pts, c, Stroke::NONE));
        }
        Icon::Pause => {
            for x in [4.2, 9.3] {
                p.rect_filled(Rect::from_min_size(pt(x, 3.0), vec2(2.6, 10.0) * k), CornerRadius::same(1), c);
            }
        }
        Icon::Trash => {
            line(&[(2.5, 4.5), (13.5, 4.5)]);
            line(&[(6.0, 4.5), (6.0, 2.5), (10.0, 2.5), (10.0, 4.5)]);
            line(&[(4.0, 4.5), (4.8, 13.5), (11.2, 13.5), (12.0, 4.5)]);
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
        Icon::Gear => {
            p.circle_stroke(pt(8.0, 8.0), 2.2 * k, st);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let (s, co) = a.sin_cos();
                p.line_segment([pt(8.0 + co * 4.4, 8.0 + s * 4.4), pt(8.0 + co * 6.2, 8.0 + s * 6.2)], st);
            }
            p.circle_stroke(pt(8.0, 8.0), 4.4 * k, st);
        }
        Icon::Link => {
            let r = CornerRadius::same((3.0 * k) as u8);
            let link = |x: f32, y: f32| {
                let rect = Rect::from_center_size(pt(x, y), vec2(7.5, 4.6) * k);
                p.add(Shape::Rect(eframe::egui::epaint::RectShape::stroke(
                    rect,
                    r,
                    st,
                    eframe::egui::StrokeKind::Middle,
                )));
            };
            link(5.6, 8.0);
            link(10.4, 8.0);
        }
        Icon::List => {
            for y in [4.0, 8.0, 12.0] {
                p.circle_filled(pt(3.0, y), 1.0 * k, c);
                line(&[(6.0, y), (13.5, y)]);
            }
        }
    }
}

/// The app mark, like assets/icon.svg: a down arrow with three peers around it, on a foam tile.
pub fn brand(p: &Painter, t: &Theme, rect: Rect) {
    p.rect_filled(rect, CornerRadius::same((rect.width() * 0.24) as u8), t.foam);
    let k = rect.width() / 512.0;
    let ink = if t.dark { t.base } else { t.text };
    let at = |x: f32, y: f32| rect.min + vec2(x * k, y * k);
    let st = Stroke::new((44.0 * k).max(1.6), ink);
    p.line_segment([at(256.0, 128.0), at(256.0, 352.0)], st);
    p.add(Shape::line(vec![at(168.0, 268.0), at(256.0, 356.0), at(344.0, 268.0)], st));
    for (x, y) in [(120.0, 150.0), (392.0, 150.0), (256.0, 420.0)] {
        p.circle_filled(at(x, y), 34.0 * k, ink);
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
        Btn::Secondary => (t.overlay.lerp_to_gamma(t.hl_med, hover), t.text),
        Btn::Danger => (t.love.lerp_to_gamma(t.text, 0.12 * hover), t.on_accent(t.love)),
    };
    p.rect_filled(rect, CornerRadius::same(7), fill);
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

/// Square icon button with a hover fill.
pub fn icon_button(ui: &mut Ui, t: &Theme, ic: Icon, color: Option<Color32>) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    if hover > 0.0 {
        p.rect_filled(rect, CornerRadius::same(8), t.hl_med.gamma_multiply(hover));
    }
    let c = color.unwrap_or(t.subtle.lerp_to_gamma(t.text, hover));
    icon(p, rect.center(), ic, 15.0, c);
    resp
}

/// An on/off switch, 34 by 20.
pub fn switch(ui: &mut Ui, t: &Theme, on: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 20.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let k = motion::toggle(ui.ctx(), resp.id.with("on"), on);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(10), t.hl_high.lerp_to_gamma(t.iris, k));
    let knob = if on { t.on_accent(t.iris) } else { t.text };
    p.circle_filled(pos2(rect.min.x + 10.0 + k * 14.0, rect.center().y), 7.0, knob);
    resp
}

/// A thin progress bar.
pub fn bar(p: &Painter, t: &Theme, rect: Rect, frac: f32, c: Color32) {
    let r = CornerRadius::same((rect.height() / 2.0) as u8);
    p.rect_filled(rect, r, t.hl_low);
    if frac > 0.0 {
        let w = (rect.width() * frac.clamp(0.0, 1.0)).max(rect.height());
        p.rect_filled(Rect::from_min_size(rect.min, vec2(w, rect.height())), r, c);
    }
}

/// Floating panel frame: overlay fill and a soft shadow, no border.
pub fn float_frame(t: &Theme) -> eframe::egui::Frame {
    eframe::egui::Frame::NONE.fill(t.overlay).corner_radius(12).shadow(t.shadow())
}
