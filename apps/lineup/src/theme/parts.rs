//! Small painted parts the views share. Shared with Lookout, so the apps look alike. No icon font.

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
    pos2, vec2,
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
    Gear,
    Refresh,
    Left,
    Right,
    Monitor,
    Laptop,
    Mirror,
    Trash,
    Undo,
}

/// Paints an icon in a 16 px box scaled to `size`.
pub fn icon(p: &Painter, center: Pos2, ic: Icon, size: f32, c: Color32) {
    let k = size / 16.0;
    let pt = |x: f32, y: f32| center + vec2((x - 8.0) * k, (y - 8.0) * k);
    let st = Stroke::new(1.5, c);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), st));
    };
    let boxed = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        p.rect_stroke(Rect::from_min_max(pt(x0, y0), pt(x1, y1)), CornerRadius::same((r * k) as u8), st, StrokeKind::Middle);
    };
    match ic {
        Icon::Check => line(&[(3.5, 8.5), (6.5, 11.5), (12.5, 4.5)]),
        Icon::X => {
            line(&[(4.0, 4.0), (12.0, 12.0)]);
            line(&[(12.0, 4.0), (4.0, 12.0)]);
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
        Icon::Refresh => {
            arc(p, pt(8.0, 8.0), 5.0 * k, -60.0, 230.0, st);
            line(&[(12.6, 1.9), (12.5, 4.0), (10.4, 4.1)]);
        }
        Icon::Left => {
            line(&[(13.0, 8.0), (3.0, 8.0)]);
            line(&[(7.5, 3.5), (3.0, 8.0), (7.5, 12.5)]);
        }
        Icon::Right => {
            line(&[(3.0, 8.0), (13.0, 8.0)]);
            line(&[(8.5, 3.5), (13.0, 8.0), (8.5, 12.5)]);
        }
        Icon::Monitor => {
            boxed(2.0, 3.0, 14.0, 11.0, 1.5);
            line(&[(8.0, 11.0), (8.0, 13.5)]);
            line(&[(5.0, 13.5), (11.0, 13.5)]);
        }
        Icon::Laptop => {
            boxed(3.5, 3.5, 12.5, 10.5, 1.0);
            line(&[(1.5, 12.5), (14.5, 12.5)]);
        }
        Icon::Mirror => {
            boxed(1.5, 3.0, 9.5, 9.0, 1.0);
            boxed(6.5, 7.0, 14.5, 13.0, 1.0);
        }
        Icon::Trash => {
            line(&[(2.5, 4.5), (13.5, 4.5)]);
            line(&[(6.0, 4.5), (6.5, 2.5), (9.5, 2.5), (10.0, 4.5)]);
            line(&[(4.0, 4.5), (4.75, 13.5), (11.25, 13.5), (12.0, 4.5)]);
        }
        Icon::Undo => {
            arc(p, pt(8.5, 9.0), 4.5 * k, -90.0, 150.0, st);
            line(&[(8.5, 4.5), (4.0, 4.5)]);
            line(&[(6.0, 2.5), (4.0, 4.5), (6.0, 6.5)]);
        }
    }
}

/// An arc from `from` to `to` degrees. 0 points right, 90 points down, as on screen.
fn arc(p: &Painter, center: Pos2, r: f32, from: f32, to: f32, st: Stroke) {
    let n = (((to - from).abs() / 12.0).ceil() as usize).max(2);
    let pts = (0..=n)
        .map(|i| {
            let a = (from + (to - from) * i as f32 / n as f32).to_radians();
            center + vec2(a.cos() * r, a.sin() * r)
        })
        .collect();
    p.add(Shape::line(pts, st));
}

/// A turning arc. The caller asks for repaints while it shows.
pub fn spinner(p: &Painter, center: Pos2, r: f32, c: Color32, time: f64) {
    let start = (time * 360.0) as f32 % 360.0;
    arc(p, center, r, start, start + 270.0, Stroke::new(1.6, c));
}

/// An on/off switch, 34 by 20.
pub fn switch(ui: &mut Ui, t: &Theme, on: bool, enabled: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 20.0), if enabled { Sense::click() } else { Sense::hover() });
    let resp = if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
    let k = motion::toggle(ui.ctx(), resp.id.with("on"), on);
    let p = ui.painter();
    let track = t.hl_med.lerp_to_gamma(t.iris, k);
    let track = if enabled { track } else { track.gamma_multiply(0.5) };
    p.rect_filled(rect, CornerRadius::same(10), track);
    let x = rect.min.x + 10.0 + k * 14.0;
    let knob = if on { t.on_accent(t.iris) } else { t.text };
    p.circle_filled(pos2(x, rect.center().y), 7.0, if enabled { knob } else { knob.gamma_multiply(0.6) });
    resp
}

/// A horizontal slider from 0 to 1. Returns the new value while the pointer drags or clicks it.
pub fn slider(ui: &mut Ui, t: &Theme, value: f32, width: f32) -> (Response, Option<f32>) {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 20.0), Sense::click_and_drag());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let track = Rect::from_center_size(rect.center(), vec2(rect.width() - 16.0, 6.0));
    let new = resp
        .interact_pointer_pos()
        .filter(|_| resp.dragged() || resp.clicked() || resp.is_pointer_button_down_on())
        .map(|p| ((p.x - track.min.x) / track.width()).clamp(0.0, 1.0));
    let v = new.unwrap_or(value).clamp(0.0, 1.0);
    let p = ui.painter();
    p.rect_filled(track, CornerRadius::same(3), t.hl_med);
    let x = track.min.x + track.width() * v;
    p.rect_filled(Rect::from_min_max(track.min, pos2(x, track.max.y)), CornerRadius::same(3), t.iris);
    let hot = resp.hovered() || resp.dragged();
    p.circle_filled(pos2(x, track.center().y), if hot { 8.0 } else { 7.0 }, t.text);
    (resp, new)
}

/// The app mark, like assets/icon.svg: a wide screen and a tall one on stands, on a rose tile.
pub fn brand(p: &Painter, t: &Theme, rect: Rect) {
    p.rect_filled(rect, CornerRadius::same((rect.width() * 0.24) as u8), t.rose);
    let k = rect.width() / 512.0;
    let ink = if t.dark { t.base } else { t.text };
    let r = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(rect.min + vec2(x * k, y * k), vec2(w * k, h * k));
    let round = |v: f32| CornerRadius::same((v * k).max(1.0) as u8);
    p.rect_filled(r(80.0, 152.0, 232.0, 144.0), round(22.0), ink);
    p.rect_filled(r(180.0, 296.0, 32.0, 48.0), CornerRadius::ZERO, ink);
    p.rect_filled(r(140.0, 336.0, 112.0, 28.0), round(14.0), ink);
    p.rect_stroke(r(344.0, 112.0, 88.0, 184.0), round(20.0), Stroke::new((28.0 * k).max(1.5), ink), StrokeKind::Inside);
    p.rect_filled(r(372.0, 296.0, 32.0, 48.0), CornerRadius::ZERO, ink);
    p.rect_filled(r(344.0, 336.0, 88.0, 28.0), round(14.0), ink);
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Primary,
    Secondary,
    Ghost,
}

/// Button with an optional icon before and a kbd hint after the text.
pub fn button(ui: &mut Ui, t: &Theme, label: &str, kind: Btn, ic: Option<Icon>, hint: Option<&str>) -> Response {
    let p = ui.painter().clone();
    let ts = text_size(&p, label, W::SemiBold, 12.0);
    let hs = hint.map(|h| text_size(&p, h, W::MonoMedium, 10.0));
    let iw = if ic.is_some() { 20.0 } else { 0.0 };
    let w = 24.0 + iw + ts.x + hs.map_or(0.0, |h| 6.0 + h.x);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, ts.y + 12.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let (fill, stroke, tc) = match kind {
        Btn::Primary => (t.iris.lerp_to_gamma(t.text, 0.12 * hover), Stroke::NONE, t.on_accent(t.iris)),
        Btn::Secondary => (t.overlay.lerp_to_gamma(t.hl_med, hover), Stroke::new(1.0, t.hl_med), t.text),
        Btn::Ghost => (t.hl_low.gamma_multiply(hover), Stroke::NONE, t.subtle.lerp_to_gamma(t.text, hover)),
    };
    p.rect(rect, CornerRadius::same(6), fill, stroke, StrokeKind::Inside);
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
pub fn icon_button(ui: &mut Ui, t: &Theme, ic: Icon, on: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(29.0, 29.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    let fill = if on { Theme::tint(t.iris, 0.16) } else { t.surface.lerp_to_gamma(t.overlay, hover) };
    p.rect_filled(rect, CornerRadius::same(8), fill);
    let c = if on { t.iris } else { t.subtle.lerp_to_gamma(t.text, hover) };
    icon(p, rect.center(), ic, 15.0, c);
    resp
}

/// A choice chip. `on` marks the chosen one. Disabled chips still show, dimmed.
pub fn chip(ui: &mut Ui, t: &Theme, label: &str, on: bool, enabled: bool) -> Response {
    let p = ui.painter().clone();
    // Numbers line up in mono. Words read better in the UI face.
    let face = if label.starts_with(|c: char| c.is_ascii_digit()) { W::MonoMedium } else { W::SemiBold };
    let ts = text_size(&p, label, face, 12.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(vec2(ts.x + 22.0, 28.0), sense);
    let resp = if enabled { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered() && enabled);
    let (fill, stroke, tc) = if on {
        (Theme::tint(t.iris, 0.18), Stroke::new(1.0, t.iris), t.readable(t.iris, t.surface))
    } else {
        (t.overlay.lerp_to_gamma(t.hl_med, hover * 0.6), Stroke::new(1.0, t.hl_med), if enabled { t.text } else { t.muted })
    };
    p.rect(rect, CornerRadius::same(7), fill, stroke, StrokeKind::Inside);
    text(&p, rect.center(), Align2::CENTER_CENTER, label, face, 12.0, tc);
    resp
}

/// Floating panel frame: overlay fill, hairline border, small shadow. Menus, toasts and the action bar use it.
pub fn float_frame(t: &Theme) -> eframe::egui::Frame {
    eframe::egui::Frame::NONE.fill(t.overlay).stroke(Stroke::new(1.0, t.hl_med)).corner_radius(10).shadow(t.shadow_sm())
}
