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
    Laptop,
    Plug,
    Battery,
    Memory,
    Moon,
    Minus,
    Plus,
    Bolt,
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
        Icon::Laptop => {
            boxed(3.5, 3.5, 12.5, 10.5, 1.0);
            line(&[(1.5, 12.5), (14.5, 12.5)]);
        }
        Icon::Plug => {
            line(&[(6.0, 1.5), (6.0, 4.5)]);
            line(&[(10.0, 1.5), (10.0, 4.5)]);
            boxed(3.5, 4.5, 12.5, 9.0, 1.5);
            line(&[(8.0, 9.0), (8.0, 11.0)]);
            line(&[(8.0, 11.0), (8.0, 12.0), (10.0, 14.5)]);
        }
        Icon::Battery => {
            boxed(1.5, 4.5, 13.0, 11.5, 1.5);
            line(&[(14.5, 6.5), (14.5, 9.5)]);
        }
        Icon::Memory => {
            boxed(1.5, 4.5, 14.5, 10.5, 1.0);
            for x in [4.0, 6.7, 9.3, 12.0] {
                line(&[(x, 10.5), (x, 13.0)]);
            }
        }
        Icon::Moon => {
            // A thin crescent: the outer arc and an inner arc that meets it at both tips.
            arc(p, pt(8.0, 8.0), 5.5 * k, 40.0, 320.0, st);
            arc(p, pt(9.5, 8.0), 4.46 * k, 52.6, 307.4, st);
        }
        Icon::Minus => line(&[(4.0, 8.0), (12.0, 8.0)]),
        Icon::Plus => {
            line(&[(4.0, 8.0), (12.0, 8.0)]);
            line(&[(8.0, 4.0), (8.0, 12.0)]);
        }
        Icon::Bolt => line(&[(9.0, 1.5), (4.5, 9.0), (8.0, 9.0), (7.0, 14.5), (11.5, 7.0), (8.0, 7.0), (9.0, 1.5)]),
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
pub fn switch(ui: &mut Ui, t: &Theme, on: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 20.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let k = motion::toggle(ui.ctx(), resp.id.with("on"), on);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(10), t.hl_med.lerp_to_gamma(t.iris, k));
    let knob = if on { t.on_accent(t.iris) } else { t.text };
    p.circle_filled(pos2(rect.min.x + 10.0 + k * 14.0, rect.center().y), 7.0, knob);
    resp
}

/// The app mark, like assets/icon.svg: a crescent moon and two stars on a pine tile.
pub fn brand(p: &Painter, t: &Theme, rect: Rect) {
    p.rect_filled(rect, CornerRadius::same((rect.width() * 0.24) as u8), t.pine);
    let k = rect.width() / 512.0;
    let ink = if t.dark { t.text } else { t.base };
    let at = |x: f32, y: f32| rect.min + vec2(x * k, y * k);
    p.circle_filled(at(236.0, 268.0), 148.0 * k, ink);
    p.circle_filled(at(312.0, 214.0), 126.0 * k, t.pine);
    p.circle_filled(at(352.0, 176.0), 22.0 * k, ink);
    p.circle_filled(at(296.0, 262.0), 13.0 * k, ink);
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

/// A value between − and + buttons. Returns -1 or 1 when one is clicked. `changed` marks a draft value.
pub fn stepper(ui: &mut Ui, t: &Theme, value: &str, can_dec: bool, can_inc: bool, changed: bool, width: f32) -> i32 {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
    let p = ui.painter().clone();
    let stroke = Stroke::new(1.0, if changed { t.gold } else { t.hl_med });
    p.rect(rect, CornerRadius::same(7), t.overlay, stroke, StrokeKind::Inside);
    let mut out = 0;
    for (dir, ic, ok) in [(-1, Icon::Minus, can_dec), (1, Icon::Plus, can_inc)] {
        let x = if dir < 0 { rect.min.x } else { rect.max.x - 30.0 };
        let r = Rect::from_min_size(pos2(x, rect.min.y), vec2(30.0, 30.0));
        let resp = ui.interact(r, ui.scope_id().with((value, dir, rect.min.x as i32, rect.min.y as i32)), if ok { Sense::click() } else { Sense::hover() });
        let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered() && ok);
        if hover > 0.0 {
            p.rect_filled(r.shrink(3.0), CornerRadius::same(5), t.hl_low.gamma_multiply(hover));
        }
        let c = if ok { t.subtle.lerp_to_gamma(t.text, hover) } else { t.muted.gamma_multiply(0.5) };
        icon(&p, r.center(), ic, 13.0, c);
        if ok && resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            out = dir;
        }
    }
    let face = if value.starts_with(|c: char| c.is_ascii_digit()) { W::MonoMedium } else { W::SemiBold };
    text(&p, rect.center(), Align2::CENTER_CENTER, value, face, 12.0, if changed { t.readable(t.gold, t.overlay) } else { t.text });
    out
}
