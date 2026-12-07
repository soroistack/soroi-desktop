//! Small painted parts the views share. Ported from Lookout, so both apps look alike. No icon font.

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Painter, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, pos2, vec2,
};

use super::{Theme, W, font, motion};

pub fn text(p: &Painter, pos: Pos2, anchor: Align2, s: &str, w: W, size: f32, c: Color32) -> Rect {
    p.text(pos, anchor, s, font(w, size), c)
}

pub fn text_size(p: &Painter, s: &str, w: W, size: f32) -> Vec2 {
    p.layout_no_wrap(s.to_string(), font(w, size), Color32::PLACEHOLDER)
        .size()
}

/// `s`, cut with an ellipsis to fit `max` points.
pub fn fit(p: &Painter, s: &str, w: W, size: f32, max: f32) -> String {
    if text_size(p, s, w, size).x <= max {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let cand: String = chars[..mid].iter().collect::<String>() + "…";
        if text_size(p, &cand, w, size).x <= max {
            lo = mid
        } else {
            hi = mid - 1
        }
    }
    chars[..lo]
        .iter()
        .collect::<String>()
        .trim_end()
        .to_string()
        + "…"
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    X,
    Left,
    Right,
    Refresh,
    Gear,
    Plus,
    Pin,
    Check,
}

/// Paints an icon in a 16 px box scaled to `size`.
pub fn icon(p: &Painter, center: Pos2, ic: Icon, size: f32, c: Color32) {
    let k = size / 16.0;
    let pt = |x: f32, y: f32| center + vec2((x - 8.0) * k, (y - 8.0) * k);
    let st = Stroke::new(1.5, c);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(
            pts.iter().map(|&(x, y)| pt(x, y)).collect(),
            st,
        ));
    };
    match ic {
        Icon::X => {
            line(&[(4.0, 4.0), (12.0, 12.0)]);
            line(&[(12.0, 4.0), (4.0, 12.0)]);
        }
        Icon::Left => line(&[(10.0, 3.5), (5.5, 8.0), (10.0, 12.5)]),
        Icon::Right => line(&[(6.0, 3.5), (10.5, 8.0), (6.0, 12.5)]),
        Icon::Refresh => {
            let arc: Vec<Pos2> = (0..=20)
                .map(|i| {
                    let a = -0.6 + i as f32 / 20.0 * 4.9;
                    pt(8.0 + 4.75 * a.cos(), 8.0 + 4.75 * a.sin())
                })
                .collect();
            p.add(Shape::line(arc, st));
            line(&[(12.9, 2.6), (12.4, 5.6), (9.4, 5.2)]);
        }
        Icon::Gear => {
            p.circle_stroke(pt(8.0, 8.0), 2.2 * k, st);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let (s, co) = a.sin_cos();
                line(&[
                    (8.0 + 4.3 * co, 8.0 + 4.3 * s),
                    (8.0 + 6.3 * co, 8.0 + 6.3 * s),
                ]);
            }
            p.circle_stroke(pt(8.0, 8.0), 4.4 * k, st);
        }
        Icon::Plus => {
            line(&[(8.0, 3.5), (8.0, 12.5)]);
            line(&[(3.5, 8.0), (12.5, 8.0)]);
        }
        Icon::Check => line(&[(3.5, 8.5), (6.5, 11.5), (12.5, 4.5)]),
        Icon::Pin => {
            p.circle_stroke(pt(8.0, 6.5), 1.6 * k, st);
            let drop: Vec<Pos2> = (0..=16)
                .map(|i| {
                    let a = std::f32::consts::PI * (0.8 + i as f32 / 16.0 * 1.4);
                    pt(8.0 + 4.3 * a.cos(), 6.5 + 4.3 * a.sin())
                })
                .collect();
            let mut pts = vec![pt(8.0, 14.0)];
            pts.extend(drop);
            pts.push(pt(8.0, 14.0));
            p.add(Shape::line(pts, st));
        }
    }
}

/// The app mark, like assets/icon.svg: a dark calendar page on an iris tile.
pub fn brand(p: &Painter, t: &Theme, rect: Rect) {
    p.rect_filled(
        rect,
        CornerRadius::same((rect.width() * 0.24) as u8),
        t.iris,
    );
    let k = rect.width() / 512.0;
    let r = |x0: f32, y0: f32, x1: f32, y1: f32| {
        Rect::from_min_max(
            rect.min + vec2(x0 * k, y0 * k),
            rect.min + vec2(x1 * k, y1 * k),
        )
    };
    let ink = if t.dark { t.base } else { t.text };
    let w = (36.0 * k).max(1.5);
    p.rect_stroke(
        r(112.0, 136.0, 400.0, 400.0),
        CornerRadius::same((40.0 * k) as u8),
        Stroke::new(w, ink),
        StrokeKind::Middle,
    );
    p.rect_filled(
        r(112.0, 136.0, 400.0, 220.0),
        CornerRadius {
            nw: (40.0 * k) as u8,
            ne: (40.0 * k) as u8,
            sw: 0,
            se: 0,
        },
        ink,
    );
    for x in [184.0, 328.0] {
        p.line_segment(
            [
                rect.min + vec2(x * k, 96.0 * k),
                rect.min + vec2(x * k, 168.0 * k),
            ],
            Stroke::new(w, ink),
        );
    }
    p.rect_filled(
        r(280.0, 280.0, 344.0, 344.0),
        CornerRadius::same((12.0 * k) as u8),
        ink,
    );
}

pub fn kbd_size(p: &Painter, s: &str) -> Vec2 {
    let ts = text_size(p, s, W::MonoMedium, 10.0);
    vec2(ts.x + 10.0, ts.y + 2.0)
}

/// Keyboard hint box. Returns its rect.
pub fn kbd(p: &Painter, t: &Theme, left_center: Pos2, s: &str) -> Rect {
    let size = kbd_size(p, s);
    let r = Rect::from_min_size(left_center - vec2(0.0, size.y / 2.0), size);
    p.rect(
        r,
        CornerRadius::same(4),
        t.overlay,
        Stroke::new(1.0, t.hl_med),
        StrokeKind::Inside,
    );
    text(
        p,
        r.center(),
        Align2::CENTER_CENTER,
        s,
        W::MonoMedium,
        10.0,
        t.subtle,
    );
    r
}

/// Tinted tag: text in its color on a low-opacity fill of the same color. Returns its rect.
pub fn tag(p: &Painter, t: &Theme, rect: Rect, s: &str, c: Color32) {
    p.rect_filled(rect, CornerRadius::same(5), Theme::tint(c, 0.16));
    let s = fit(p, s, W::SemiBold, 11.0, rect.width() - 16.0);
    text(
        p,
        rect.left_center() + vec2(8.0, 0.0),
        Align2::LEFT_CENTER,
        &s,
        W::SemiBold,
        11.0,
        t.readable(c, t.surface),
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Primary,
    Secondary,
    Ghost,
}

/// Button with an optional icon before the text. Buttons, icon buttons and switches take no
/// keyboard focus: they show no focus ring, so Tab moves only between the fields.
pub fn button(ui: &mut Ui, t: &Theme, label: &str, kind: Btn, ic: Option<Icon>) -> Response {
    let p = ui.painter().clone();
    let ts = text_size(&p, label, W::SemiBold, 12.0);
    let iw = if ic.is_some() { 20.0 } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0 + iw + ts.x, ts.y + 12.0), Sense::CLICK);
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let (fill, stroke, tc) = match kind {
        Btn::Primary => (
            t.iris.lerp_to_gamma(t.text, 0.12 * hover),
            Stroke::NONE,
            t.on_accent(t.iris),
        ),
        Btn::Secondary => (
            t.overlay.lerp_to_gamma(t.hl_med, hover),
            Stroke::new(1.0, t.hl_med),
            t.text,
        ),
        Btn::Ghost => (
            t.overlay.gamma_multiply(hover),
            Stroke::NONE,
            t.subtle.lerp_to_gamma(t.text, hover),
        ),
    };
    p.rect(
        rect,
        CornerRadius::same(6),
        fill,
        stroke,
        StrokeKind::Inside,
    );
    let mut x = rect.min.x + 12.0;
    if let Some(ic) = ic {
        icon(&p, pos2(x + 7.0, rect.center().y), ic, 14.0, tc);
        x += iw;
    }
    text(
        &p,
        pos2(x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        W::SemiBold,
        12.0,
        tc,
    );
    resp
}

/// Square icon button with a hover fill.
pub fn icon_button(ui: &mut Ui, t: &Theme, ic: Icon, on: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(29.0, 29.0), Sense::CLICK);
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    let fill = if on {
        Theme::tint(t.iris, 0.16)
    } else {
        t.overlay.gamma_multiply(hover)
    };
    p.rect_filled(rect, CornerRadius::same(8), fill);
    let c = if on {
        t.iris
    } else {
        t.subtle.lerp_to_gamma(t.text, hover)
    };
    icon(p, rect.center(), ic, 15.0, c);
    resp
}

/// A small on/off switch.
pub fn switch(ui: &mut Ui, t: &Theme, on: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 18.0), Sense::CLICK);
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let k = motion::toggle(ui.ctx(), resp.id.with("on"), on);
    let p = ui.painter();
    p.rect_filled(
        rect,
        CornerRadius::same(9),
        t.hl_med.lerp_to_gamma(t.iris, k),
    );
    let x = rect.min.x + 9.0 + k * 12.0;
    p.circle_filled(
        pos2(x, rect.center().y),
        6.0,
        if k > 0.5 {
            t.on_accent(t.iris)
        } else {
            t.subtle
        },
    );
    resp
}
