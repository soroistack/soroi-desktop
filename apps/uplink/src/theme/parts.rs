//! Small painted parts the views share. Shared with Lookout, so both apps look alike. No icon font.

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Painter, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, pos2, vec2,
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
    Lock,
    Refresh,
    Ethernet,
    Shield,
    Globe,
    Plus,
    Eye,
    EyeOff,
    Trash,
    Power,
    Down,
    Up,
    Wifi,
    Qr,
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
        Icon::Lock => {
            closed(&[(3.5, 7.5), (12.5, 7.5), (12.5, 13.5), (3.5, 13.5)]);
            arc(p, pt(8.0, 7.5), 2.75 * k, 180.0, 360.0, st);
            line(&[(5.25, 7.5), (5.25, 5.5)]);
            line(&[(10.75, 7.5), (10.75, 5.5)]);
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
        Icon::Shield => {
            line(&[(8.0, 2.5), (13.0, 4.5), (13.0, 8.0), (8.0, 13.5), (3.0, 8.0), (3.0, 4.5), (8.0, 2.5)]);
        }
        Icon::Globe => {
            p.circle_stroke(pt(8.0, 8.0), 5.5 * k, st);
            p.add(Shape::ellipse_stroke(pt(8.0, 8.0), vec2(2.4 * k, 5.5 * k), st));
            line(&[(2.5, 8.0), (13.5, 8.0)]);
        }
        Icon::Plus => {
            line(&[(8.0, 3.5), (8.0, 12.5)]);
            line(&[(3.5, 8.0), (12.5, 8.0)]);
        }
        Icon::Eye | Icon::EyeOff => {
            arc(p, pt(8.0, 11.4), 6.9 * k, 209.5, 330.5, st);
            arc(p, pt(8.0, 4.6), 6.9 * k, 29.5, 150.5, st);
            p.circle_stroke(pt(8.0, 8.0), 1.8 * k, st);
            if ic == Icon::EyeOff {
                line(&[(3.0, 13.0), (13.0, 3.0)]);
            }
        }
        Icon::Trash => {
            line(&[(2.5, 4.5), (13.5, 4.5)]);
            line(&[(6.0, 4.5), (6.5, 2.5), (9.5, 2.5), (10.0, 4.5)]);
            line(&[(4.0, 4.5), (4.75, 13.5), (11.25, 13.5), (12.0, 4.5)]);
        }
        Icon::Power => {
            arc(p, pt(8.0, 8.5), 5.0 * k, -50.0, 230.0, st);
            line(&[(8.0, 2.0), (8.0, 7.5)]);
        }
        Icon::Down => {
            line(&[(8.0, 2.5), (8.0, 13.0)]);
            line(&[(3.5, 8.5), (8.0, 13.0), (12.5, 8.5)]);
        }
        Icon::Up => {
            line(&[(8.0, 13.5), (8.0, 3.0)]);
            line(&[(3.5, 7.5), (8.0, 3.0), (12.5, 7.5)]);
        }
        Icon::Wifi => wifi(p, pt(8.0, 8.0), size, 4, c, c),
        Icon::Qr => {
            for (x, y) in [(2.5, 2.5), (9.5, 2.5), (2.5, 9.5)] {
                closed(&[(x, y), (x + 4.0, y), (x + 4.0, y + 4.0), (x, y + 4.0)]);
            }
            for (x, y) in [(9.5, 9.5), (12.0, 12.0), (12.0, 9.5), (9.5, 12.0)] {
                p.rect_filled(eframe::egui::Rect::from_min_size(pt(x, y), vec2(2.0 * k, 2.0 * k)), 0.0, c);
            }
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

/// Wi-Fi strength as a dot and three arcs. `bars` from 0 to 4 sets how many draw in `on`.
pub fn wifi(p: &Painter, center: Pos2, size: f32, bars: u8, on: Color32, off: Color32) {
    let k = size / 16.0;
    let base = center + vec2(0.0, 5.0 * k);
    p.circle_filled(base, 1.4 * k, if bars >= 1 { on } else { off });
    for (i, r) in [4.5, 8.0, 11.5].into_iter().enumerate() {
        let c = if bars as usize >= i + 2 { on } else { off };
        arc(p, base, r * k, 225.0, 315.0, Stroke::new(1.6 * k.max(0.8), c));
    }
}

/// 0 to 4 bars from a signal percent, with the same steps as most desktop panels.
pub fn bars(signal: u8) -> u8 {
    match signal {
        0..=19 => 1,
        20..=44 => 2,
        45..=69 => 3,
        _ => 4,
    }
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

/// The app mark, like assets/icon.svg: a dot with two rising arcs on a foam tile.
pub fn brand(p: &Painter, t: &Theme, rect: Rect) {
    p.rect_filled(rect, CornerRadius::same((rect.width() * 0.24) as u8), t.foam);
    let k = rect.width() / 512.0;
    let ink = if t.dark { t.base } else { t.text };
    let base = rect.min + vec2(256.0 * k, 352.0 * k);
    p.circle_filled(base, 34.0 * k, ink);
    for r in [110.0, 196.0] {
        arc(p, base, r * k, 222.0, 318.0, Stroke::new((44.0 * k).max(2.0), ink));
    }
}

/// A key hint for this platform: macOS calls Alt "Opt", and its Delete key says "⌫".
pub fn key_hint(linux: &str) -> String {
    if cfg!(target_os = "macos") {
        linux.replace("Alt", "Opt").replace("Ctrl", "Cmd").replace("Del", "⌫")
    } else {
        linux.to_string()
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
    Danger,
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
        Btn::Danger => (t.love.lerp_to_gamma(t.text, 0.12 * hover), Stroke::NONE, t.on_accent(t.love)),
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
    eframe::egui::Frame::NONE
        .fill(t.overlay)
        .stroke(Stroke::new(1.0, t.hl_med))
        .corner_radius(10)
        .shadow(t.shadow_sm())
}

/// Menu row with an icon, a label and a kbd hint at the right edge.
pub fn menu_item(ui: &mut Ui, t: &Theme, ic: Icon, label: &str, hint: Option<&str>, danger: bool, width: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 32.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(6), t.hl_med.gamma_multiply(0.7));
    }
    let base = if danger { t.love } else { t.text };
    let mid = rect.center().y;
    icon(p, pos2(rect.min.x + 18.0, mid), ic, 14.0, if danger { t.love } else { t.subtle });
    text(p, pos2(rect.min.x + 34.0, mid), Align2::LEFT_CENTER, label, W::Medium, 13.0, base);
    if let Some(h) = hint {
        text(p, pos2(rect.max.x - 10.0, mid), Align2::RIGHT_CENTER, h, W::MonoMedium, 10.0, t.muted);
    }
    resp
}
