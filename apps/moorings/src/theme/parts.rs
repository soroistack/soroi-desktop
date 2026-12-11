//! Small painted parts the views share. They match Lookout and Tidings, so the apps look alike. No icon font.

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
    Search,
    Gear,
    Refresh,
    Open,
    Folder,
    Terminal,
    Stop,
    Branch,
    Server,
    Globe,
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
        Icon::Copy => {
            closed(&[(5.5, 5.5), (13.0, 5.5), (13.0, 13.0), (5.5, 13.0)]);
            line(&[(3.0, 10.5), (3.0, 3.0), (10.5, 3.0)]);
        }
        Icon::Search => {
            p.circle_stroke(pt(7.0, 7.0), 4.25 * k, st);
            line(&[(10.2, 10.2), (13.5, 13.5)]);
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
        Icon::Open => {
            line(&[(6.5, 3.5), (3.0, 3.5), (3.0, 13.0), (12.5, 13.0), (12.5, 9.5)]);
            line(&[(7.5, 8.5), (13.5, 2.5)]);
            line(&[(9.5, 2.5), (13.5, 2.5), (13.5, 6.5)]);
        }
        Icon::Folder => {
            closed(&[(2.0, 4.0), (6.2, 4.0), (7.6, 5.6), (14.0, 5.6), (14.0, 12.8), (2.0, 12.8)]);
        }
        Icon::Terminal => {
            line(&[(3.0, 4.5), (6.5, 8.0), (3.0, 11.5)]);
            line(&[(8.5, 12.0), (13.0, 12.0)]);
        }
        Icon::Stop => {
            p.rect_stroke(
                Rect::from_center_size(center, vec2(9.0 * k, 9.0 * k)),
                CornerRadius::same(2),
                st,
                StrokeKind::Middle,
            );
        }
        Icon::Branch => {
            p.circle_stroke(pt(4.5, 3.6), 1.6 * k, st);
            p.circle_stroke(pt(4.5, 12.4), 1.6 * k, st);
            p.circle_stroke(pt(11.5, 5.2), 1.6 * k, st);
            line(&[(4.5, 5.2), (4.5, 10.8)]);
            line(&[(11.5, 6.8), (11.5, 8.0), (10.5, 9.0), (4.5, 9.4)]);
        }
        Icon::Server => {
            closed(&[(2.5, 3.0), (13.5, 3.0), (13.5, 7.2), (2.5, 7.2)]);
            closed(&[(2.5, 8.8), (13.5, 8.8), (13.5, 13.0), (2.5, 13.0)]);
            p.circle_filled(pt(5.0, 5.1), 0.9 * k, c);
            p.circle_filled(pt(5.0, 10.9), 0.9 * k, c);
        }
        Icon::Globe => {
            p.circle_stroke(pt(8.0, 8.0), 5.5 * k, st);
            line(&[(2.5, 8.0), (13.5, 8.0)]);
            let side = |s: f32| {
                let pts = (0..=12).map(|i| {
                    let a = std::f32::consts::PI * i as f32 / 12.0;
                    pt(8.0 + s * 2.6 * a.sin(), 8.0 - 5.5 * a.cos())
                });
                p.add(Shape::line(pts.collect(), st));
            };
            side(1.0);
            side(-1.0);
        }
    }
}

/// A rounded tile with the app's first letter, in a color picked from its name.
pub fn app_tile(p: &Painter, t: &Theme, rect: Rect, app: &str, dim: bool) {
    let colors = [t.iris, t.foam, t.rose, t.gold, t.pine, t.love];
    let c = colors[crate::format::hash(app) as usize % colors.len()];
    let c = if dim { t.muted } else { c };
    p.rect_filled(rect, CornerRadius::same((rect.width() * 0.28) as u8), Theme::tint(c, 0.18));
    let letter = crate::format::initial(app);
    text(p, rect.center(), Align2::CENTER_CENTER, &letter, W::Bold, rect.width() * 0.46, t.readable(c, t.surface));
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

/// The app mark, like assets/icon.svg: a mooring bollard with a rope, on a rose tile.
pub fn brand(p: &Painter, t: &Theme, rect: Rect) {
    p.rect_filled(rect, CornerRadius::same((rect.width() * 0.24) as u8), t.rose);
    let k = rect.width() / 512.0;
    let ink = if t.dark { t.base } else { t.text };
    let at = |x: f32, y: f32| rect.min + vec2(x * k, y * k);
    let block = |x: f32, y: f32, w: f32, h: f32, r: f32| {
        p.rect_filled(Rect::from_min_size(at(x, y), vec2(w, h) * k), CornerRadius::same((r * k) as u8), ink);
    };
    block(136.0, 104.0, 240.0, 72.0, 36.0);
    block(192.0, 150.0, 128.0, 220.0, 0.0);
    block(104.0, 350.0, 304.0, 58.0, 22.0);
    for y in [222.0, 286.0] {
        let rope = [at(176.0, y), at(336.0, y + 44.0)];
        p.line_segment(rope, Stroke::new((26.0 * k).max(1.2), t.rose));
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
    let (rect, resp) = ui.allocate_exact_size(vec2(w, ts.y + 12.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let (fill, stroke, tc) = match kind {
        Btn::Primary => (t.iris.lerp_to_gamma(t.text, 0.12 * hover), Stroke::NONE, t.on_accent(t.iris)),
        Btn::Secondary => (t.overlay.lerp_to_gamma(t.hl_med, hover), Stroke::new(1.0, t.hl_med), t.text),
        Btn::Danger => (t.love.lerp_to_gamma(t.text, 0.12 * hover), Stroke::NONE, t.on_accent(t.love)),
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

/// Floating panel frame: overlay fill, hairline border, small shadow. Menus, toasts and the action bar use it.
pub fn float_frame(t: &Theme) -> eframe::egui::Frame {
    eframe::egui::Frame::NONE.fill(t.overlay).stroke(Stroke::new(1.0, t.hl_med)).corner_radius(10).shadow(t.shadow_sm())
}
