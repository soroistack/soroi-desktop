//! Small painted parts the views share. They match Lookout and Uplink, so the apps look alike. No icon font.

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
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
    Ethernet,
    Power,
    Wifi,
    Cpu,
    Chip,
    Gpu,
    Monitor,
    Disk,
    UsbDrive,
    Bluetooth,
    Speaker,
    Headphones,
    Camera,
    Keyboard,
    Mouse,
    Touchpad,
    Gamepad,
    Battery,
    Plug,
    Usb,
    Hub,
    Fingerprint,
    Button,
    Eject,
    Folder,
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
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        p.rect_stroke(Rect::from_min_max(pt(x0, y0), pt(x1, y1)), CornerRadius::same((r * k) as u8), st, StrokeKind::Middle);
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
        Icon::Ethernet => {
            closed(&[(3.0, 4.5), (13.0, 4.5), (13.0, 10.5), (3.0, 10.5)]);
            line(&[(6.0, 10.5), (6.0, 13.0), (10.0, 13.0), (10.0, 10.5)]);
            for x in [5.5, 8.0, 10.5] {
                line(&[(x, 4.5), (x, 6.5)]);
            }
        }
        Icon::Power => {
            arc(p, pt(8.0, 8.5), 5.0 * k, -50.0, 230.0, st);
            line(&[(8.0, 2.0), (8.0, 7.5)]);
        }
        Icon::Wifi => {
            let base = pt(8.0, 12.0);
            p.circle_filled(base, 1.3 * k, c);
            for r in [4.0, 7.5] {
                arc(p, base, r * k, 225.0, 315.0, st);
            }
        }
        Icon::Cpu => {
            rect(4.0, 4.0, 12.0, 12.0, 1.5);
            rect(6.5, 6.5, 9.5, 9.5, 0.5);
            for v in [6.0, 10.0] {
                line(&[(v, 4.0), (v, 2.0)]);
                line(&[(v, 12.0), (v, 14.0)]);
                line(&[(4.0, v), (2.0, v)]);
                line(&[(12.0, v), (14.0, v)]);
            }
        }
        Icon::Chip => {
            rect(3.0, 5.0, 13.0, 11.0, 1.5);
            for x in [5.5, 8.0, 10.5] {
                line(&[(x, 5.0), (x, 3.0)]);
                line(&[(x, 11.0), (x, 13.0)]);
            }
        }
        Icon::Gpu => {
            rect(1.5, 4.0, 14.5, 11.5, 1.5);
            p.circle_stroke(pt(6.0, 7.75), 2.2 * k, st);
            for y in [6.0, 7.75, 9.5] {
                line(&[(10.0, y), (12.5, y)]);
            }
            line(&[(3.5, 11.5), (3.5, 13.5)]);
        }
        Icon::Monitor => {
            rect(2.0, 3.0, 14.0, 11.0, 1.5);
            line(&[(8.0, 11.0), (8.0, 13.5)]);
            line(&[(5.0, 13.5), (11.0, 13.5)]);
        }
        Icon::Disk => {
            rect(2.0, 4.5, 14.0, 11.5, 2.0);
            line(&[(4.5, 8.0), (8.5, 8.0)]);
            p.circle_filled(pt(11.25, 8.0), 1.0 * k, c);
        }
        Icon::UsbDrive => {
            rect(4.5, 6.5, 11.5, 14.0, 1.5);
            closed(&[(6.0, 6.5), (6.0, 2.5), (10.0, 2.5), (10.0, 6.5)]);
            line(&[(7.3, 4.0), (7.3, 4.8)]);
            line(&[(8.7, 4.0), (8.7, 4.8)]);
        }
        Icon::Bluetooth => line(&[(4.5, 5.0), (11.0, 10.5), (8.0, 13.5), (8.0, 2.5), (11.0, 5.5), (4.5, 11.0)]),
        Icon::Speaker => {
            closed(&[(2.5, 6.0), (5.0, 6.0), (8.5, 3.0), (8.5, 13.0), (5.0, 10.0), (2.5, 10.0)]);
            arc(p, pt(8.5, 8.0), 2.8 * k, -45.0, 45.0, st);
            arc(p, pt(8.5, 8.0), 5.3 * k, -50.0, 50.0, st);
        }
        Icon::Headphones => {
            arc(p, pt(8.0, 9.0), 5.5 * k, 180.0, 360.0, st);
            rect(2.5, 9.0, 5.0, 13.5, 1.0);
            rect(11.0, 9.0, 13.5, 13.5, 1.0);
        }
        Icon::Camera => {
            rect(2.0, 5.0, 14.0, 13.0, 2.0);
            p.circle_stroke(pt(8.0, 9.0), 2.5 * k, st);
            line(&[(5.5, 5.0), (6.5, 3.0), (9.5, 3.0), (10.5, 5.0)]);
        }
        Icon::Keyboard => {
            rect(1.5, 4.0, 14.5, 12.0, 1.5);
            for x in [4.0, 6.67, 9.33, 12.0] {
                p.circle_filled(pt(x, 6.8), 0.75 * k, c);
            }
            line(&[(5.0, 9.5), (11.0, 9.5)]);
        }
        Icon::Mouse => {
            p.add(Shape::ellipse_stroke(pt(8.0, 8.5), vec2(4.0 * k, 5.75 * k), st));
            line(&[(8.0, 2.75), (8.0, 6.5)]);
        }
        Icon::Touchpad => {
            rect(2.5, 3.0, 13.5, 13.0, 1.5);
            line(&[(2.5, 10.0), (13.5, 10.0)]);
            line(&[(8.0, 10.0), (8.0, 13.0)]);
        }
        Icon::Gamepad => {
            closed(&[(3.5, 5.5), (12.5, 5.5), (14.5, 11.5), (12.5, 12.5), (10.5, 10.0), (5.5, 10.0), (3.5, 12.5), (1.5, 11.5)]);
            line(&[(5.5, 6.75), (5.5, 9.25)]);
            line(&[(4.25, 8.0), (6.75, 8.0)]);
            p.circle_filled(pt(10.75, 7.3), 0.8 * k, c);
            p.circle_filled(pt(11.75, 8.7), 0.8 * k, c);
        }
        Icon::Battery => {
            rect(1.5, 5.0, 13.0, 11.0, 1.5);
            line(&[(14.5, 7.0), (14.5, 9.0)]);
            p.rect_filled(Rect::from_min_max(pt(3.5, 7.0), pt(8.0, 9.0)), CornerRadius::ZERO, c);
        }
        Icon::Plug => {
            line(&[(6.0, 2.0), (6.0, 5.0)]);
            line(&[(10.0, 2.0), (10.0, 5.0)]);
            closed(&[(4.0, 5.0), (12.0, 5.0), (12.0, 8.0), (10.0, 10.5), (6.0, 10.5), (4.0, 8.0)]);
            line(&[(8.0, 10.5), (8.0, 14.0)]);
        }
        Icon::Usb => {
            line(&[(8.0, 3.0), (8.0, 12.5)]);
            line(&[(6.5, 4.0), (8.0, 2.0), (9.5, 4.0)]);
            p.circle_filled(pt(8.0, 13.0), 1.4 * k, c);
            line(&[(8.0, 10.5), (4.5, 8.0), (4.5, 6.5)]);
            p.circle_filled(pt(4.5, 5.8), 1.1 * k, c);
            line(&[(8.0, 9.0), (11.5, 7.0), (11.5, 5.5)]);
            p.rect_filled(Rect::from_center_size(pt(11.5, 5.0), vec2(2.2 * k, 2.2 * k)), CornerRadius::ZERO, c);
        }
        Icon::Hub => {
            p.circle_stroke(pt(8.0, 8.5), 2.0 * k, st);
            for (x, y) in [(8.0, 2.5), (2.8, 12.5), (13.2, 12.5)] {
                let from = pt(8.0, 8.5);
                let to = pt(x, y);
                let d = (to - from).normalized();
                p.line_segment([from + d * 2.0 * k, to - d * 1.3 * k], st);
                p.circle_filled(to, 1.3 * k, c);
            }
        }
        Icon::Fingerprint => {
            for (r, a, b) in [(2.0, 180.0, 360.0), (4.0, 175.0, 365.0), (6.0, 190.0, 350.0)] {
                arc(p, pt(8.0, 9.5), r * k, a, b, st);
            }
            line(&[(10.0, 9.5), (10.0, 13.5)]);
            line(&[(6.0, 9.5), (6.0, 12.5)]);
            line(&[(12.0, 9.8), (12.0, 12.0)]);
            line(&[(4.0, 9.8), (4.0, 13.5)]);
        }
        Icon::Button => {
            p.circle_stroke(pt(8.0, 8.0), 5.5 * k, st);
            p.circle_filled(pt(8.0, 8.0), 2.0 * k, c);
        }
        Icon::Eject => {
            closed(&[(3.5, 9.0), (8.0, 3.5), (12.5, 9.0)]);
            line(&[(3.5, 12.0), (12.5, 12.0)]);
        }
        Icon::Folder => closed(&[(2.0, 4.0), (6.5, 4.0), (8.0, 5.5), (14.0, 5.5), (14.0, 13.0), (2.0, 13.0)]),
        Icon::Chevron => line(&[(6.0, 3.5), (10.5, 8.0), (6.0, 12.5)]),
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

/// The app mark, like assets/icon.svg: a chip with pins on a gold tile.
pub fn brand(p: &Painter, t: &Theme, rect: Rect) {
    p.rect_filled(rect, CornerRadius::same((rect.width() * 0.24) as u8), t.gold);
    let k = rect.width() / 512.0;
    let ink = if t.dark { t.base } else { t.text };
    let at = |x: f32, y: f32| rect.min + vec2(x * k, y * k);
    let st = Stroke::new((36.0 * k).max(1.6), ink);
    p.rect_stroke(Rect::from_min_max(at(156.0, 156.0), at(356.0, 356.0)), CornerRadius::same((36.0 * k) as u8), st, StrokeKind::Middle);
    for v in [212.0, 300.0] {
        p.line_segment([at(v, 156.0), at(v, 104.0)], st);
        p.line_segment([at(v, 356.0), at(v, 408.0)], st);
        p.line_segment([at(156.0, v), at(104.0, v)], st);
        p.line_segment([at(356.0, v), at(408.0, v)], st);
    }
    p.rect_filled(Rect::from_min_max(at(220.0, 220.0), at(292.0, 292.0)), CornerRadius::same((14.0 * k) as u8), ink);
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

/// A thin rounded meter from 0 to 1.
pub fn meter(p: &Painter, t: &Theme, rect: Rect, frac: f32, c: Color32) {
    let r = CornerRadius::same((rect.height() / 2.0) as u8);
    p.rect_filled(rect, r, t.hl_low.lerp_to_gamma(t.overlay, 0.5));
    let frac = frac.clamp(0.0, 1.0);
    if frac > 0.0 {
        let w = (rect.width() * frac).max(rect.height());
        p.rect_filled(Rect::from_min_size(rect.min, vec2(w, rect.height())), r, c);
    }
}

/// Floating panel frame: overlay fill, hairline border, small shadow. Menus, toasts and the action bar use it.
pub fn float_frame(t: &Theme) -> eframe::egui::Frame {
    eframe::egui::Frame::NONE.fill(t.overlay).stroke(Stroke::new(1.0, t.hl_med)).corner_radius(10).shadow(t.shadow_sm())
}
