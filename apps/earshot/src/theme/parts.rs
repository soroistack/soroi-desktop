//! Small painted parts the views share. Ported from Lookout, so the apps look alike. No icon font.

use std::f32::consts::PI;

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Painter, Pos2, Rect, Response, Sense, Shape,
    Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use super::{Theme, W, font, motion};

pub fn text(p: &Painter, pos: Pos2, anchor: Align2, s: &str, w: W, size: f32, c: Color32) -> Rect {
    p.text(pos, anchor, s, font(w, size), c)
}

pub fn text_size(p: &Painter, s: &str, w: W, size: f32) -> Vec2 {
    p.layout_no_wrap(s.to_string(), font(w, size), Color32::PLACEHOLDER)
        .size()
}

/// Cuts `s` with "…" so it fits in `max` pixels.
pub fn fit(p: &Painter, s: &str, w: W, size: f32, max: f32) -> String {
    if text_size(p, s, w, size).x <= max {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let cut: String = chars[..mid].iter().collect::<String>() + "…";
        if text_size(p, &cut, w, size).x <= max {
            lo = mid
        } else {
            hi = mid - 1
        }
    }
    let cut: String = chars[..lo].iter().collect();
    format!("{}…", cut.trim_end())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Check,
    Gear,
    Speaker,
    Muted,
    Mic,
    MicOff,
    Headphones,
    Headset,
    Screen,
    Waves,
    Chevron,
    Channels,
    Sliders,
}

fn arc(center: Pos2, r: f32, from: f32, to: f32) -> Vec<Pos2> {
    let n = 14;
    (0..=n)
        .map(|i| {
            let a = from + (to - from) * i as f32 / n as f32;
            center + vec2(a.cos() * r, a.sin() * r)
        })
        .collect()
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
    let closed = |pts: &[(f32, f32)]| {
        p.add(Shape::closed_line(
            pts.iter().map(|&(x, y)| pt(x, y)).collect(),
            st,
        ));
    };
    let curve = |x: f32, y: f32, r: f32, from: f32, to: f32| {
        p.add(Shape::line(arc(pt(x, y), r * k, from, to), st));
    };
    let speaker = || {
        closed(&[
            (2.0, 6.0),
            (4.75, 6.0),
            (8.25, 3.0),
            (8.25, 13.0),
            (4.75, 10.0),
            (2.0, 10.0),
        ])
    };
    let mic = || {
        p.rect_stroke(
            Rect::from_min_max(pt(6.0, 1.75), pt(10.0, 9.75)),
            CornerRadius::same((2.0 * k) as u8),
            st,
            StrokeKind::Middle,
        );
        curve(8.0, 7.75, 4.25, 0.0, PI);
        line(&[(8.0, 12.0), (8.0, 14.25)]);
        line(&[(5.5, 14.25), (10.5, 14.25)]);
    };
    let headphones = || {
        curve(8.0, 9.0, 5.5, PI, 2.0 * PI);
        line(&[(2.5, 9.0), (2.5, 13.0)]);
        line(&[(13.5, 9.0), (13.5, 13.0)]);
        p.rect_filled(
            Rect::from_min_max(pt(2.5, 9.0), pt(5.0, 13.5)),
            CornerRadius::same((1.0 * k) as u8),
            c,
        );
        p.rect_filled(
            Rect::from_min_max(pt(11.0, 9.0), pt(13.5, 13.5)),
            CornerRadius::same((1.0 * k) as u8),
            c,
        );
    };
    match ic {
        Icon::Check => line(&[(3.5, 8.5), (6.5, 11.5), (12.5, 4.5)]),
        Icon::Gear => {
            p.circle_stroke(pt(8.0, 8.0), 2.2 * k, st);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let (s, co) = a.sin_cos();
                p.line_segment([pt(8.0 + co * 4.4, 8.0 + s * 4.4), pt(8.0 + co * 6.2, 8.0 + s * 6.2)], st);
            }
            p.circle_stroke(pt(8.0, 8.0), 4.4 * k, st);
        }
        Icon::Speaker => {
            speaker();
            curve(8.25, 8.0, 3.0, -PI / 4.0, PI / 4.0);
            curve(8.25, 8.0, 5.75, -PI / 3.6, PI / 3.6);
        }
        Icon::Muted => {
            speaker();
            line(&[(10.75, 6.0), (14.25, 9.5)]);
            line(&[(14.25, 6.0), (10.75, 9.5)]);
        }
        Icon::Mic => mic(),
        Icon::MicOff => {
            mic();
            line(&[(2.5, 2.5), (13.5, 13.5)]);
        }
        Icon::Headphones => headphones(),
        Icon::Headset => {
            headphones();
            line(&[(12.25, 13.5), (12.25, 14.5), (8.5, 14.5)]);
        }
        Icon::Screen => {
            p.rect_stroke(
                Rect::from_min_max(pt(2.0, 3.0), pt(14.0, 11.0)),
                CornerRadius::same((1.5 * k) as u8),
                st,
                StrokeKind::Middle,
            );
            line(&[(8.0, 11.0), (8.0, 13.5)]);
            line(&[(5.0, 13.5), (11.0, 13.5)]);
        }
        Icon::Waves => {
            p.circle_filled(pt(8.0, 8.0), 1.5 * k, c);
            curve(8.0, 8.0, 3.5, -PI / 4.0, PI / 4.0);
            curve(8.0, 8.0, 3.5, PI * 0.75, PI * 1.25);
            curve(8.0, 8.0, 6.0, -PI / 4.0, PI / 4.0);
            curve(8.0, 8.0, 6.0, PI * 0.75, PI * 1.25);
        }
        Icon::Chevron => line(&[(4.5, 6.5), (8.0, 10.0), (11.5, 6.5)]),
        Icon::Channels => {
            line(&[(5.0, 2.5), (5.0, 13.5)]);
            line(&[(11.0, 2.5), (11.0, 13.5)]);
            p.circle_filled(pt(5.0, 10.0), 2.0 * k, c);
            p.circle_filled(pt(11.0, 6.0), 2.0 * k, c);
        }
        Icon::Sliders => {
            for (y, x) in [(4.0, 10.5), (8.0, 5.5), (12.0, 9.0)] {
                line(&[(2.0, y), (14.0, y)]);
                p.circle_filled(pt(x, y), 2.0 * k, c);
            }
        }
    }
}

/// The app mark, like assets/icon.svg: a dot with two sound arcs on an iris tile.
pub fn brand(p: &Painter, t: &Theme, rect: Rect) {
    p.rect_filled(
        rect,
        CornerRadius::same((rect.width() * 0.24) as u8),
        t.iris,
    );
    let k = rect.width() / 512.0;
    let ink = if t.dark { t.base } else { t.text };
    let c = rect.min + vec2(176.0 * k, 256.0 * k);
    let st = Stroke::new((40.0 * k).max(2.0), ink);
    p.circle_filled(c, 40.0 * k, ink);
    p.add(Shape::line(arc(c, 120.0 * k, -PI / 4.0, PI / 4.0), st));
    p.add(Shape::line(arc(c, 210.0 * k, -PI / 4.0, PI / 4.0), st));
}

/// Tinted tag: text in its color on a low-opacity fill of the same color. Returns its rect.
pub fn tag(p: &Painter, t: &Theme, left_center: Pos2, s: &str, c: Color32) -> Rect {
    let ts = text_size(p, s, W::SemiBold, 11.0);
    let r = Rect::from_min_size(left_center - vec2(0.0, 10.0), vec2(ts.x + 16.0, 20.0));
    p.rect_filled(r, CornerRadius::same(5), Theme::tint(c, 0.16));
    text(
        p,
        r.left_center() + vec2(8.0, 0.0),
        Align2::LEFT_CENTER,
        s,
        W::SemiBold,
        11.0,
        t.readable(c, t.overlay),
    );
    r
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Secondary,
    Ghost,
}

/// Button with an optional icon before the text.
pub fn button(ui: &mut Ui, t: &Theme, label: &str, kind: Btn, ic: Option<Icon>) -> Response {
    let p = ui.painter().clone();
    let ts = text_size(&p, label, W::SemiBold, 12.0);
    let iw = if ic.is_some() { 20.0 } else { 0.0 };
    let w = 24.0 + iw + ts.x;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 29.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let (fill, stroke, tc) = match kind {
        Btn::Secondary => (
            t.surface.lerp_to_gamma(t.overlay, hover),
            Stroke::NONE,
            t.subtle.lerp_to_gamma(t.text, hover),
        ),
        Btn::Ghost => (
            t.hl_low.gamma_multiply(hover),
            Stroke::NONE,
            t.subtle.lerp_to_gamma(t.text, hover),
        ),
    };
    p.rect(
        rect,
        CornerRadius::same(8),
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

/// Square icon button with a hover fill. `on` tints it iris, `alert` tints it love.
pub fn icon_button(
    ui: &mut Ui,
    t: &Theme,
    id: Id,
    rect: Rect,
    ic: Icon,
    on: bool,
    alert: bool,
) -> Response {
    let resp = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    let fill = if alert {
        Theme::tint(t.love, 0.16 + 0.08 * hover)
    } else if on {
        Theme::tint(t.iris, 0.16 + 0.08 * hover)
    } else {
        t.surface.lerp_to_gamma(t.overlay, hover)
    };
    p.rect_filled(rect, CornerRadius::same(8), fill);
    let c = if alert {
        t.readable(t.love, t.surface)
    } else if on {
        t.iris
    } else {
        t.subtle.lerp_to_gamma(t.text, hover)
    };
    icon(p, rect.center(), ic, 15.0, c);
    resp
}

/// Floating panel frame: overlay fill, hairline border, small shadow. Menus and toasts use it.
pub fn float_frame(t: &Theme) -> eframe::egui::Frame {
    eframe::egui::Frame::NONE
        .fill(t.overlay)
        .stroke(Stroke::new(1.0, t.hl_med))
        .corner_radius(10)
        .shadow(t.shadow_sm())
}
