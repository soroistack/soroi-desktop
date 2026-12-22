//! Small painted parts the views share. Same look as Lookout and kanbanana. No icon font.

use std::f32::consts::PI;

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui,
    Vec2, pos2, vec2,
};

use super::{Theme, W, font, motion};

pub fn text(p: &Painter, pos: Pos2, anchor: Align2, s: &str, w: W, size: f32, c: Color32) -> Rect {
    p.text(pos, anchor, s, font(w, size), c)
}

pub fn text_size(p: &Painter, s: &str, w: W, size: f32) -> Vec2 {
    p.layout_no_wrap(s.to_string(), font(w, size), Color32::PLACEHOLDER).size()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Check,
    X,
    Copy,
    Palette,
    Sparkle,
    Globe,
    Calculator,
    Lock,
    Moon,
    Power,
    Restart,
    LogOut,
    Terminal,
    Back,
    Forward,
    Open,
    Folder,
    Clipboard,
    Smile,
}

/// Points on a circle arc in the 16 px icon grid. Angles in degrees, 0 is right, 90 is down.
fn arc(cx: f32, cy: f32, r: f32, from: f32, to: f32) -> Vec<(f32, f32)> {
    let n = 24;
    (0..=n)
        .map(|i| {
            let a = (from + (to - from) * i as f32 / n as f32) * PI / 180.0;
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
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
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        let rr = Rect::from_min_max(pt(x0, y0), pt(x1, y1));
        p.rect_stroke(rr, CornerRadius::same((r * k) as u8), st, StrokeKind::Middle);
    };
    match ic {
        Icon::Check => line(&[(3.5, 8.5), (6.5, 11.5), (12.5, 4.5)]),
        Icon::X => {
            line(&[(4.0, 4.0), (12.0, 12.0)]);
            line(&[(12.0, 4.0), (4.0, 12.0)]);
        }
        Icon::Copy => {
            closed(&[(5.5, 5.5), (13.0, 5.5), (13.0, 13.0), (5.5, 13.0)]);
            line(&[(3.0, 10.5), (3.0, 3.0), (10.5, 3.0)]);
        }
        Icon::Palette => {
            p.circle_stroke(pt(8.0, 8.0), 5.5 * k, st);
            for (x, y) in [(5.6, 6.6), (8.0, 5.0), (10.4, 6.6)] {
                p.circle_filled(pt(x, y), 1.0 * k, c);
            }
            p.circle_stroke(pt(9.6, 10.4), 1.2 * k, st);
        }
        Icon::Sparkle => {
            closed(&[(8.0, 1.5), (9.4, 6.6), (14.5, 8.0), (9.4, 9.4), (8.0, 14.5), (6.6, 9.4), (1.5, 8.0), (6.6, 6.6)]);
        }
        Icon::Globe => {
            p.circle_stroke(pt(8.0, 8.0), 5.75 * k, st);
            let meridian: Vec<(f32, f32)> =
                arc(0.0, 0.0, 1.0, -90.0, 270.0).into_iter().map(|(x, y)| (8.0 + x * 2.6, 8.0 + y * 5.75)).collect();
            line(&meridian);
            line(&[(2.25, 8.0), (13.75, 8.0)]);
        }
        Icon::Calculator => {
            rect(3.5, 1.75, 12.5, 14.25, 2.0);
            rect(5.5, 4.0, 10.5, 6.5, 0.5);
            for (x, y) in [(5.9, 9.2), (8.0, 9.2), (10.1, 9.2), (5.9, 11.7), (8.0, 11.7), (10.1, 11.7)] {
                p.circle_filled(pt(x, y), 0.8 * k, c);
            }
        }
        Icon::Lock => {
            rect(3.5, 7.25, 12.5, 14.0, 1.5);
            line(&arc(8.0, 5.25, 2.6, 180.0, 360.0));
            line(&[(5.4, 5.25), (5.4, 7.25)]);
            line(&[(10.6, 5.25), (10.6, 7.25)]);
            p.circle_filled(pt(8.0, 10.6), 1.0 * k, c);
        }
        Icon::Moon => {
            let mut pts = arc(8.0, 8.0, 5.75, -60.0, 210.0);
            pts.extend(arc(10.4, 5.4, 4.2, 156.0, 20.0));
            closed(&pts);
        }
        Icon::Power => {
            line(&arc(8.0, 8.75, 5.5, -50.0, 230.0));
            line(&[(8.0, 1.75), (8.0, 7.5)]);
        }
        Icon::Restart => {
            line(&arc(8.0, 8.0, 5.5, -60.0, 250.0));
            line(&[(11.0, 1.9), (10.75, 3.25), (12.4, 4.0)]);
        }
        Icon::LogOut => {
            line(&[(8.5, 3.0), (3.5, 3.0), (3.5, 13.0), (8.5, 13.0)]);
            line(&[(6.5, 8.0), (14.0, 8.0)]);
            line(&[(11.0, 5.0), (14.0, 8.0), (11.0, 11.0)]);
        }
        Icon::Terminal => {
            rect(1.75, 2.75, 14.25, 13.25, 2.0);
            line(&[(4.75, 6.0), (7.0, 8.0), (4.75, 10.0)]);
            line(&[(8.5, 10.25), (11.25, 10.25)]);
        }
        Icon::Back => {
            line(&[(13.0, 8.0), (3.5, 8.0)]);
            line(&[(7.5, 4.0), (3.5, 8.0), (7.5, 12.0)]);
        }
        Icon::Forward => {
            line(&[(3.0, 8.0), (12.5, 8.0)]);
            line(&[(8.5, 4.0), (12.5, 8.0), (8.5, 12.0)]);
        }
        Icon::Open => {
            line(&[(7.0, 3.5), (3.5, 3.5), (3.5, 12.5), (12.5, 12.5), (12.5, 9.0)]);
            line(&[(9.0, 3.0), (13.0, 3.0), (13.0, 7.0)]);
            line(&[(13.0, 3.0), (7.5, 8.5)]);
        }
        Icon::Folder => {
            closed(&[(2.0, 4.0), (6.5, 4.0), (8.0, 5.75), (14.0, 5.75), (14.0, 12.5), (2.0, 12.5)]);
        }
        Icon::Clipboard => {
            line(&[(5.5, 3.0), (3.5, 3.0), (3.5, 14.25), (12.5, 14.25), (12.5, 3.0), (10.5, 3.0)]);
            rect(5.75, 1.75, 10.25, 4.5, 1.0);
            line(&[(6.0, 8.0), (10.0, 8.0)]);
            line(&[(6.0, 10.75), (9.0, 10.75)]);
        }
        Icon::Smile => {
            p.circle_stroke(pt(8.0, 8.0), 5.75 * k, st);
            p.circle_filled(pt(6.0, 6.6), 0.9 * k, c);
            p.circle_filled(pt(10.0, 6.6), 0.9 * k, c);
            line(&arc(8.0, 8.2, 2.9, 20.0, 160.0));
        }
    }
}

/// The app mark, like assets/icon.svg: a light that sends signal arcs out to both sides, on an iris tile.
pub fn brand(p: &Painter, t: &Theme, rect: Rect) {
    p.rect_filled(rect, CornerRadius::same((rect.width() * 0.24) as u8), t.iris);
    let k = rect.width() / 512.0;
    let at = |x: f32, y: f32| rect.min + vec2(x * k, y * k);
    let ink = if t.dark { t.base } else { t.text };
    p.circle_filled(at(256.0, 256.0), 50.0 * k, ink);
    for r in [116.0, 186.0] {
        for (from, to) in [(-42.0, 42.0), (138.0, 222.0)] {
            let pts = arc(0.0, 0.0, 1.0, from, to).into_iter().map(|(x, y)| at(256.0 + x * r, 256.0 + y * r)).collect();
            p.add(Shape::line(pts, Stroke::new((36.0 * k).max(1.5), ink)));
        }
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
    p.rect(r, CornerRadius::same(4), t.overlay, Stroke::new(1.0, t.hl_med), StrokeKind::Inside);
    text(p, r.center(), Align2::CENTER_CENTER, s, W::MonoMedium, 10.0, t.subtle);
    r
}

/// Tinted tag: text in its color on a low-opacity fill of the same color. Returns its rect.
pub fn tag(p: &Painter, t: &Theme, left_center: Pos2, s: &str, c: Color32, mono: bool) -> Rect {
    let w = if mono { W::MonoMedium } else { W::SemiBold };
    let ts = text_size(p, s, w, 11.0);
    let r = Rect::from_min_size(left_center - vec2(0.0, 10.0), vec2(ts.x + 16.0, 20.0));
    p.rect_filled(r, CornerRadius::same(5), Theme::tint(c, 0.16));
    text(p, r.left_center() + vec2(8.0, 0.0), Align2::LEFT_CENTER, s, w, 11.0, t.readable(c, t.overlay));
    r
}

/// A glyph on a tile tinted with its accent color. Commands use it where apps show their icon.
pub fn glyph_tile(p: &Painter, t: &Theme, rect: Rect, ic: Icon, c: Color32) {
    p.rect_filled(rect, CornerRadius::same((rect.width() * 0.26) as u8), Theme::tint(c, 0.18));
    icon(p, rect.center(), ic, rect.width() * 0.62, t.readable(c, t.surface));
}

/// The first letter of `name` on a tinted tile. Apps without a usable icon get it.
pub fn letter_tile(p: &Painter, t: &Theme, rect: Rect, name: &str, c: Color32) {
    p.rect_filled(rect, CornerRadius::same((rect.width() * 0.26) as u8), Theme::tint(c, 0.18));
    let letter: String = name.chars().find(|ch| ch.is_alphanumeric()).unwrap_or('?').to_uppercase().collect();
    text(p, rect.center(), Align2::CENTER_CENTER, &letter, W::Bold, rect.height() * 0.5, t.readable(c, t.surface));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Danger,
    Ghost,
}

/// Button with a kbd hint after the text.
pub fn button(ui: &mut Ui, t: &Theme, label: &str, kind: Btn, hint: Option<&str>) -> Response {
    let p = ui.painter().clone();
    let ts = text_size(&p, label, W::SemiBold, 12.0);
    let hs = hint.map(|h| text_size(&p, h, W::MonoMedium, 10.0));
    let w = 24.0 + ts.x + hs.map_or(0.0, |h| 6.0 + h.x);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, ts.y + 12.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let (fill, tc) = match kind {
        Btn::Danger => (t.love.lerp_to_gamma(t.text, 0.12 * hover), t.on_accent(t.love)),
        Btn::Ghost => (t.hl_low.gamma_multiply(hover), t.subtle.lerp_to_gamma(t.text, hover)),
    };
    p.rect_filled(rect, CornerRadius::same(6), fill);
    let left = pos2(rect.min.x + 12.0, rect.center().y);
    text(&p, left, Align2::LEFT_CENTER, label, W::SemiBold, 12.0, tc);
    if let Some(h) = hint {
        let at = left + vec2(ts.x + 6.0, 0.0);
        text(&p, at, Align2::LEFT_CENTER, h, W::MonoMedium, 10.0, tc.gamma_multiply(0.7));
    }
    resp
}

/// Floating panel frame: overlay fill, hairline border, small shadow. Menus and dialogs use it.
pub fn float_frame(t: &Theme) -> eframe::egui::Frame {
    eframe::egui::Frame::NONE.fill(t.overlay).stroke(Stroke::new(1.0, t.hl_med)).corner_radius(10).shadow(t.shadow_sm())
}

/// Menu row with an icon, a label and a kbd hint at the right edge.
pub fn menu_item(ui: &mut Ui, t: &Theme, ic: Icon, label: &str, hint: Option<&str>, on: bool, width: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    if on {
        p.rect_filled(rect, CornerRadius::same(6), Theme::tint(t.iris, 0.16));
    } else if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(6), t.hl_med.gamma_multiply(0.7));
    }
    let mid = rect.center().y;
    icon(p, pos2(rect.min.x + 18.0, mid), ic, 14.0, if on { t.iris } else { t.subtle });
    text(p, pos2(rect.min.x + 34.0, mid), Align2::LEFT_CENTER, label, W::Medium, 13.0, t.text);
    if let Some(h) = hint {
        text(p, pos2(rect.max.x - 10.0, mid), Align2::RIGHT_CENTER, h, W::MonoMedium, 10.0, t.muted);
    }
    resp
}
