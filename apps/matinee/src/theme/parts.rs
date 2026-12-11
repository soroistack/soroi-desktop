//! Small painted parts the views share, in the style of Pinhole and Lookout. No icon font.

use std::f32::consts::PI;

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, Ui, Vec2, pos2,
    vec2,
};

use super::{Theme, W, font, motion};

pub fn text(p: &Painter, pos: Pos2, anchor: Align2, s: &str, w: W, size: f32, c: Color32) -> Rect {
    p.text(pos, anchor, s, font(w, size), c)
}

pub fn text_size(p: &Painter, s: &str, w: W, size: f32) -> Vec2 {
    p.layout_no_wrap(s.to_string(), font(w, size), Color32::PLACEHOLDER).size()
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
        if text_size(p, &cut, w, size).x <= max { lo = mid } else { hi = mid - 1 }
    }
    let cut: String = chars[..lo].iter().collect();
    format!("{}…", cut.trim_end())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Play,
    Pause,
    SkipNext,
    SkipPrev,
    Volume(u8),
    Muted,
    Subtitles,
    List,
    Info,
    Expand,
    Shrink,
    Film,
    Music,
    Link,
    Close,
    Back,
    Minus,
    Plus,
}

fn arc(center: Pos2, r: f32, from: f32, to: f32) -> Vec<Pos2> {
    let n = 16;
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
    let st = Stroke::new(1.5 * k.max(1.0), c);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), st));
    };
    let closed = |pts: &[(f32, f32)]| {
        p.add(Shape::closed_line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), st));
    };
    let fill = |pts: &[(f32, f32)]| {
        p.add(Shape::convex_polygon(pts.iter().map(|&(x, y)| pt(x, y)).collect(), c, Stroke::NONE));
    };
    let speaker = || fill(&[(2.0, 6.0), (5.0, 6.0), (9.0, 2.5), (9.0, 13.5), (5.0, 10.0), (2.0, 10.0)]);
    match ic {
        Icon::Play => fill(&[(4.5, 2.5), (13.5, 8.0), (4.5, 13.5)]),
        Icon::Pause => {
            for x in [4.0, 9.5] {
                p.rect_filled(Rect::from_min_max(pt(x, 2.5), pt(x + 2.5, 13.5)), CornerRadius::same(1), c);
            }
        }
        Icon::SkipNext => {
            fill(&[(3.0, 3.0), (10.5, 8.0), (3.0, 13.0)]);
            p.rect_filled(Rect::from_min_max(pt(11.0, 3.0), pt(13.0, 13.0)), CornerRadius::same(1), c);
        }
        Icon::SkipPrev => {
            fill(&[(13.0, 3.0), (13.0, 13.0), (5.5, 8.0)]);
            p.rect_filled(Rect::from_min_max(pt(3.0, 3.0), pt(5.0, 13.0)), CornerRadius::same(1), c);
        }
        Icon::Volume(level) => {
            speaker();
            if level >= 1 {
                p.add(Shape::line(arc(pt(9.0, 8.0), 2.6 * k, -PI * 0.3, PI * 0.3), st));
            }
            if level >= 2 {
                p.add(Shape::line(arc(pt(9.0, 8.0), 5.2 * k, -PI * 0.3, PI * 0.3), st));
            }
        }
        Icon::Muted => {
            speaker();
            line(&[(11.0, 6.0), (15.0, 10.0)]);
            line(&[(15.0, 6.0), (11.0, 10.0)]);
        }
        Icon::Subtitles => {
            p.rect_stroke(
                Rect::from_min_max(pt(1.5, 3.0), pt(14.5, 13.0)),
                CornerRadius::same((2.0 * k) as u8),
                st,
                eframe::egui::StrokeKind::Middle,
            );
            line(&[(4.0, 8.5), (7.5, 8.5)]);
            line(&[(9.0, 8.5), (12.0, 8.5)]);
            line(&[(4.0, 10.8), (10.0, 10.8)]);
        }
        Icon::List => {
            for y in [4.0, 8.0, 12.0] {
                line(&[(5.5, y), (14.0, y)]);
                p.circle_filled(pt(2.5, y), 1.0 * k, c);
            }
        }
        Icon::Info => {
            p.circle_stroke(pt(8.0, 8.0), 6.0 * k, st);
            line(&[(8.0, 7.0), (8.0, 11.5)]);
            p.circle_filled(pt(8.0, 4.8), 0.9 * k, c);
        }
        Icon::Expand => {
            line(&[(2.5, 6.0), (2.5, 2.5), (6.0, 2.5)]);
            line(&[(10.0, 2.5), (13.5, 2.5), (13.5, 6.0)]);
            line(&[(13.5, 10.0), (13.5, 13.5), (10.0, 13.5)]);
            line(&[(6.0, 13.5), (2.5, 13.5), (2.5, 10.0)]);
        }
        Icon::Shrink => {
            line(&[(2.5, 6.0), (6.0, 6.0), (6.0, 2.5)]);
            line(&[(10.0, 2.5), (10.0, 6.0), (13.5, 6.0)]);
            line(&[(13.5, 10.0), (10.0, 10.0), (10.0, 13.5)]);
            line(&[(6.0, 13.5), (6.0, 10.0), (2.5, 10.0)]);
        }
        Icon::Film => {
            closed(&[(2.0, 2.5), (14.0, 2.5), (14.0, 13.5), (2.0, 13.5)]);
            line(&[(5.0, 2.5), (5.0, 13.5)]);
            line(&[(11.0, 2.5), (11.0, 13.5)]);
            for y in [5.5, 8.0, 10.5] {
                line(&[(2.0, y), (5.0, y)]);
                line(&[(11.0, y), (14.0, y)]);
            }
        }
        Icon::Music => {
            line(&[(6.0, 12.0), (6.0, 3.0), (13.0, 1.8), (13.0, 10.5)]);
            p.circle_filled(pt(4.3, 12.2), 2.0 * k, c);
            p.circle_filled(pt(11.3, 10.7), 2.0 * k, c);
        }
        Icon::Link => {
            p.add(Shape::line(arc(pt(5.5, 10.5), 3.0 * k, PI * 0.25, PI * 1.25), st));
            p.add(Shape::line(arc(pt(10.5, 5.5), 3.0 * k, -PI * 0.75, PI * 0.25), st));
            line(&[(6.0, 10.0), (10.0, 6.0)]);
        }
        Icon::Back => {
            line(&[(13.0, 8.0), (3.5, 8.0)]);
            line(&[(7.5, 4.0), (3.5, 8.0), (7.5, 12.0)]);
        }
        Icon::Close => {
            line(&[(4.0, 4.0), (12.0, 12.0)]);
            line(&[(12.0, 4.0), (4.0, 12.0)]);
        }
        Icon::Minus => line(&[(4.0, 8.0), (12.0, 8.0)]),
        Icon::Plus => {
            line(&[(4.0, 8.0), (12.0, 8.0)]);
            line(&[(8.0, 4.0), (8.0, 12.0)]);
        }
    }
}

/// The app mark, like assets/icon.svg: a play triangle over a seek bar on a rose to iris tile.
pub fn brand(p: &Painter, t: &Theme, rect: Rect) {
    let r = CornerRadius::same((rect.width() * 0.24) as u8);
    p.rect_filled(rect, r, t.rose.lerp_to_gamma(t.iris, 0.55));
    let k = rect.width() / 512.0;
    let ink = if t.dark { t.base } else { t.text };
    let at = |x: f32, y: f32| rect.min + vec2(x * k, y * k);
    let pts = [(190.0, 156.0), (360.0, 256.0), (190.0, 356.0)];
    p.add(Shape::convex_polygon(pts.iter().map(|&(x, y)| at(x, y)).collect(), ink, Stroke::NONE));
    let bar = |w: f32, c: Color32| {
        p.rect_filled(
            Rect::from_min_max(at(120.0, 392.0), at(120.0 + w, 412.0)),
            CornerRadius::same((10.0 * k) as u8),
            c,
        );
    };
    bar(272.0, ink.gamma_multiply(0.35));
    bar(150.0, ink);
}

/// Round icon button on the video. `on` tints it iris.
pub fn round_button(ui: &mut Ui, t: &Theme, id: Id, rect: Rect, ic: Icon, on: bool, show: f32) -> Response {
    let (center, size) = (rect.center(), rect.width());
    let resp = ui.interact(rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    if hover > 0.0 {
        p.circle_filled(center, size / 2.0, Color32::from_white_alpha((28.0 * hover * show) as u8));
    }
    let c = if on { t.iris } else { Color32::WHITE.gamma_multiply(0.82 + 0.18 * hover) };
    icon(p, center, ic, size * 0.45, c.gamma_multiply(show));
    resp
}

/// A small square button with an icon, for the panels.
pub fn small_button(ui: &mut Ui, t: &Theme, id: Id, rect: Rect, ic: Icon) -> Response {
    let resp = ui.interact(rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(6), t.surface.lerp_to_gamma(t.hl_med, hover));
    icon(p, rect.center(), ic, 12.0, t.subtle.lerp_to_gamma(t.text, hover));
    resp
}

/// The fill of a list row: nothing, a hint on hover, a brighter fill when selected.
pub fn row_fill(t: &Theme, hover: f32, selected: bool) -> Color32 {
    if selected { t.hl_med } else { t.hl_low.lerp_to_gamma(t.overlay, 0.5).gamma_multiply(hover) }
}

/// Floating frame for toasts: overlay fill, no border, small shadow.
pub fn float_frame(t: &Theme) -> eframe::egui::Frame {
    eframe::egui::Frame::NONE.fill(t.overlay).corner_radius(10).shadow(t.shadow_sm())
}

/// A switch like the one in the crash reports row.
pub fn switch(p: &Painter, t: &Theme, center: Pos2, k: f32) {
    let sw = Rect::from_center_size(center, vec2(30.0, 18.0));
    p.rect_filled(sw, CornerRadius::same(9), t.hl_high.lerp_to_gamma(t.iris, k));
    let knob = if k > 0.5 { t.on_accent(t.iris) } else { t.surface };
    p.circle_filled(pos2(sw.min.x + 9.0 + k * 12.0, sw.center().y), 6.0, knob);
}
