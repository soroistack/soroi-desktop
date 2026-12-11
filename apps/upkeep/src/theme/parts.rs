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
    Terminal,
    Link,
    Up,
    Down,
    Trash,
    Minus,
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
            let arc: Vec<(f32, f32)> = (0..=20)
                .map(|i| {
                    let a = (-60.0 + 290.0 * i as f32 / 20.0).to_radians();
                    (8.0 + 5.0 * a.cos(), 8.0 + 5.0 * a.sin())
                })
                .collect();
            line(&arc);
            line(&[(10.0, 2.8), (10.6, 3.7), (9.4, 5.9)]);
        }
        Icon::Terminal => {
            closed(&[(2.0, 3.0), (14.0, 3.0), (14.0, 13.0), (2.0, 13.0)]);
            line(&[(4.5, 6.0), (6.8, 8.0), (4.5, 10.0)]);
            line(&[(8.5, 10.5), (11.5, 10.5)]);
        }
        Icon::Link => {
            line(&[(9.0, 3.0), (13.0, 3.0), (13.0, 7.0)]);
            line(&[(13.0, 3.0), (7.5, 8.5)]);
            line(&[(11.0, 9.5), (11.0, 13.0), (3.0, 13.0), (3.0, 5.0), (6.5, 5.0)]);
        }
        Icon::Up => {
            line(&[(8.0, 11.0), (8.0, 2.5)]);
            line(&[(4.5, 6.0), (8.0, 2.5), (11.5, 6.0)]);
            line(&[(3.0, 13.5), (13.0, 13.5)]);
        }
        Icon::Down => {
            line(&[(8.0, 2.5), (8.0, 11.0)]);
            line(&[(4.5, 7.5), (8.0, 11.0), (11.5, 7.5)]);
            line(&[(3.0, 13.5), (13.0, 13.5)]);
        }
        Icon::Trash => {
            line(&[(2.5, 4.0), (13.5, 4.0)]);
            line(&[(6.0, 4.0), (6.5, 2.5), (9.5, 2.5), (10.0, 4.0)]);
            line(&[(4.0, 4.0), (5.0, 13.5), (11.0, 13.5), (12.0, 4.0)]);
            line(&[(6.8, 6.5), (6.8, 11.0)]);
            line(&[(9.2, 6.5), (9.2, 11.0)]);
        }
        Icon::Minus => line(&[(4.0, 8.0), (12.0, 8.0)]),
    }
}

/// The app mark, like assets/icon.svg: a dark arrow that rises out of a tray, on a foam tile.
pub fn brand(p: &Painter, t: &Theme, rect: Rect) {
    p.rect_filled(rect, CornerRadius::same((rect.width() * 0.24) as u8), t.foam);
    let k = rect.width() / 512.0;
    let pt = |x: f32, y: f32| rect.min + vec2(x * k, y * k);
    let ink = if t.dark { t.base } else { t.text };
    let st = Stroke::new((44.0 * k).max(2.0), ink);
    p.add(Shape::line(vec![pt(256.0, 320.0), pt(256.0, 120.0)], st));
    p.add(Shape::line(vec![pt(172.0, 204.0), pt(256.0, 120.0), pt(340.0, 204.0)], st));
    p.add(Shape::line(vec![pt(128.0, 300.0), pt(128.0, 392.0), pt(384.0, 392.0), pt(384.0, 300.0)], st));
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

/// Segmented control with an optional kbd hint after it. Returns the index the user clicked.
pub fn segmented(ui: &mut Ui, t: &Theme, id: &str, options: &[&str], active: usize) -> Option<usize> {
    let p = ui.painter().clone();
    let widths: Vec<f32> = options.iter().map(|o| text_size(&p, o, W::SemiBold, 12.0).x + 24.0).collect();
    let item_h = text_size(&p, "Ag", W::SemiBold, 12.0).y + 10.0;
    let total = vec2(widths.iter().sum::<f32>() + 2.0 * (options.len() as f32 - 1.0) + 6.0, item_h + 6.0);
    let (rect, _) = ui.allocate_exact_size(total, Sense::hover());
    p.rect_filled(rect, CornerRadius::same(8), t.surface);
    let mut x = rect.min.x + 3.0;
    let mut clicked = None;
    for (i, (o, w)) in options.iter().zip(&widths).enumerate() {
        let r = Rect::from_min_size(pos2(x, rect.min.y + 3.0), vec2(*w, item_h));
        let resp = ui.interact(r, ui.scope_id().with((id, i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let on = i == active;
        if on {
            p.rect_filled(r, CornerRadius::same(5), Theme::tint(t.iris, 0.14));
        }
        let (wt, c) = if on {
            (W::SemiBold, t.iris)
        } else if resp.hovered() {
            (W::Medium, t.text)
        } else {
            (W::Medium, t.subtle)
        };
        text(&p, r.center(), Align2::CENTER_CENTER, o, wt, 12.0, c);
        if resp.clicked() && !on {
            clicked = Some(i);
        }
        x += w + 2.0;
    }
    clicked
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
