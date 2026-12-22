//! Small painted parts the views share. Ported from Lookout and Upkeep, so the apps look alike. No icon font.

use std::f32::consts::PI;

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
    Terminal,
    Link,
    Back,
    Forward,
    Up,
    Down,
    Home,
    Folder,
    File,
    Doc,
    Drive,
    Trash,
    Plus,
    Pencil,
    Cut,
    Paste,
    Eye,
    EyeOff,
    Desktop,
    Download,
    Music,
    Picture,
    Video,
    Undo,
    Phone,
    Network,
    Eject,
    Archive,
    Cloud,
    Grid,
    List,
    Sidebar,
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
        Icon::Back => line(&[(10.0, 3.5), (5.5, 8.0), (10.0, 12.5)]),
        Icon::Forward => line(&[(6.0, 3.5), (10.5, 8.0), (6.0, 12.5)]),
        Icon::Up => line(&[(3.5, 10.0), (8.0, 5.5), (12.5, 10.0)]),
        Icon::Down => line(&[(3.5, 6.0), (8.0, 10.5), (12.5, 6.0)]),
        Icon::Home => {
            line(&[(2.5, 8.0), (8.0, 3.0), (13.5, 8.0)]);
            line(&[(4.0, 6.8), (4.0, 13.5), (12.0, 13.5), (12.0, 6.8)]);
            line(&[(6.8, 13.5), (6.8, 10.0), (9.2, 10.0), (9.2, 13.5)]);
        }
        Icon::Folder => closed(&[(2.0, 4.0), (6.0, 4.0), (7.5, 5.5), (14.0, 5.5), (14.0, 12.5), (2.0, 12.5)]),
        Icon::File | Icon::Doc => {
            closed(&[(4.0, 2.0), (9.5, 2.0), (12.5, 5.0), (12.5, 14.0), (4.0, 14.0)]);
            line(&[(9.5, 2.0), (9.5, 5.0), (12.5, 5.0)]);
            if ic == Icon::Doc {
                line(&[(6.0, 8.5), (10.5, 8.5)]);
                line(&[(6.0, 11.0), (10.5, 11.0)]);
            }
        }
        Icon::Drive => {
            closed(&[(2.0, 5.0), (14.0, 5.0), (14.0, 11.0), (2.0, 11.0)]);
            line(&[(4.5, 8.0), (8.0, 8.0)]);
            p.circle_filled(pt(11.5, 8.0), 1.0 * k, c);
        }
        Icon::Trash => {
            line(&[(2.5, 4.5), (13.5, 4.5)]);
            line(&[(6.0, 4.5), (6.0, 2.5), (10.0, 2.5), (10.0, 4.5)]);
            line(&[(4.0, 4.5), (4.8, 13.5), (11.2, 13.5), (12.0, 4.5)]);
            line(&[(6.8, 7.0), (6.8, 11.0)]);
            line(&[(9.2, 7.0), (9.2, 11.0)]);
        }
        Icon::Phone => {
            closed(&[(4.5, 1.5), (11.5, 1.5), (11.5, 14.5), (4.5, 14.5)]);
            line(&[(7.0, 12.0), (9.0, 12.0)]);
        }
        Icon::Network => {
            closed(&[(5.0, 2.0), (11.0, 2.0), (11.0, 6.5), (5.0, 6.5)]);
            line(&[(8.0, 6.5), (8.0, 10.0)]);
            line(&[(3.0, 10.0), (13.0, 10.0)]);
            line(&[(3.0, 10.0), (3.0, 12.0)]);
            line(&[(13.0, 10.0), (13.0, 12.0)]);
            p.circle_filled(pt(3.0, 13.2), 1.2 * k, c);
            p.circle_filled(pt(13.0, 13.2), 1.2 * k, c);
            p.circle_filled(pt(8.0, 11.5), 1.2 * k, c);
        }
        Icon::Grid => {
            for (x, y) in [(2.5, 2.5), (9.0, 2.5), (2.5, 9.0), (9.0, 9.0)] {
                closed(&[(x, y), (x + 4.5, y), (x + 4.5, y + 4.5), (x, y + 4.5)]);
            }
        }
        Icon::Sidebar => {
            closed(&[(2.0, 3.0), (14.0, 3.0), (14.0, 13.0), (2.0, 13.0)]);
            line(&[(6.5, 3.0), (6.5, 13.0)]);
        }
        Icon::List => {
            for y in [4.0, 8.0, 12.0] {
                p.circle_filled(pt(3.0, y), 1.0 * k, c);
                line(&[(6.0, y), (13.5, y)]);
            }
        }
        Icon::Cloud => {
            // Three bumps over a flat base: right, top and left arcs, clockwise from the base.
            let mut pts = vec![(4.5, 12.5), (12.0, 12.5)];
            let mut arc = |cx: f32, cy: f32, r: f32, from: f32, to: f32| {
                for i in 0..=8 {
                    let a = (from + (to - from) * i as f32 / 8.0).to_radians();
                    pts.push((cx + r * a.cos(), cy + r * a.sin()));
                }
            };
            arc(12.0, 10.0, 2.5, 90.0, -90.0);
            arc(8.0, 7.8, 3.6, -5.0, -175.0);
            arc(4.5, 10.0, 2.5, -90.0, -270.0);
            closed(&pts);
        }
        Icon::Archive => {
            closed(&[(2.0, 2.5), (14.0, 2.5), (14.0, 5.5), (2.0, 5.5)]);
            line(&[(3.0, 5.5), (3.0, 13.5), (13.0, 13.5), (13.0, 5.5)]);
            line(&[(6.5, 8.5), (9.5, 8.5)]);
        }
        Icon::Eject => {
            closed(&[(8.0, 3.0), (13.0, 9.0), (3.0, 9.0)]);
            line(&[(3.0, 12.5), (13.0, 12.5)]);
        }
        Icon::Plus => {
            line(&[(8.0, 3.0), (8.0, 13.0)]);
            line(&[(3.0, 8.0), (13.0, 8.0)]);
        }
        Icon::Pencil => {
            closed(&[(3.0, 13.0), (3.5, 10.5), (10.5, 3.5), (12.5, 5.5), (5.5, 12.5)]);
            line(&[(9.0, 5.0), (11.0, 7.0)]);
        }
        Icon::Cut => {
            p.circle_stroke(pt(4.5, 11.5), 2.0 * k, st);
            p.circle_stroke(pt(11.5, 11.5), 2.0 * k, st);
            line(&[(5.9, 10.0), (11.0, 2.5)]);
            line(&[(10.1, 10.0), (5.0, 2.5)]);
        }
        Icon::Paste => {
            closed(&[(3.5, 3.5), (12.5, 3.5), (12.5, 14.0), (3.5, 14.0)]);
            closed(&[(6.0, 2.0), (10.0, 2.0), (10.0, 5.0), (6.0, 5.0)]);
        }
        Icon::Eye | Icon::EyeOff => {
            let n = 16;
            let mut pts: Vec<(f32, f32)> = (0..=n)
                .map(|i| {
                    let f = i as f32 / n as f32;
                    (1.5 + 13.0 * f, 8.0 - 4.5 * (PI * f).sin())
                })
                .collect();
            pts.extend((1..n).rev().map(|i| {
                let f = i as f32 / n as f32;
                (1.5 + 13.0 * f, 8.0 + 4.5 * (PI * f).sin())
            }));
            closed(&pts);
            p.circle_stroke(pt(8.0, 8.0), 2.0 * k, st);
            if ic == Icon::EyeOff {
                line(&[(2.5, 13.5), (13.5, 2.5)]);
            }
        }
        Icon::Desktop => {
            closed(&[(2.0, 3.0), (14.0, 3.0), (14.0, 11.0), (2.0, 11.0)]);
            line(&[(8.0, 11.0), (8.0, 13.5)]);
            line(&[(5.0, 13.5), (11.0, 13.5)]);
        }
        Icon::Download => {
            line(&[(8.0, 2.5), (8.0, 10.0)]);
            line(&[(4.5, 6.5), (8.0, 10.0), (11.5, 6.5)]);
            line(&[(3.0, 13.5), (13.0, 13.5)]);
        }
        Icon::Music => {
            line(&[(6.0, 12.0), (6.0, 3.5), (13.0, 2.5), (13.0, 11.0)]);
            p.circle_filled(pt(4.4, 12.0), 1.8 * k, c);
            p.circle_filled(pt(11.4, 11.0), 1.8 * k, c);
        }
        Icon::Picture => {
            closed(&[(2.0, 3.0), (14.0, 3.0), (14.0, 13.0), (2.0, 13.0)]);
            line(&[(2.0, 11.5), (6.0, 7.5), (9.0, 10.5), (10.5, 9.0), (14.0, 12.0)]);
            p.circle_stroke(pt(10.5, 6.0), 1.2 * k, st);
        }
        Icon::Video => {
            closed(&[(2.0, 4.0), (10.5, 4.0), (10.5, 12.0), (2.0, 12.0)]);
            closed(&[(10.5, 7.0), (14.0, 5.0), (14.0, 11.0), (10.5, 9.0)]);
        }
        Icon::Undo => {
            line(&[(5.0, 3.0), (2.5, 5.5), (5.0, 8.0)]);
            line(&[(2.5, 5.5), (10.0, 5.5), (12.0, 6.5), (13.0, 8.5), (12.5, 11.0), (10.5, 12.5), (6.0, 12.5)]);
        }
    }
}

/// The app mark, like assets/icon.svg: the mouth of a burrow, an arch over a ground line, on a gold tile.
pub fn brand(p: &Painter, t: &Theme, rect: Rect) {
    p.rect_filled(rect, CornerRadius::same((rect.width() * 0.24) as u8), t.gold);
    let k = rect.width() / 512.0;
    let pt = |x: f32, y: f32| rect.min + vec2(x * k, y * k);
    let ink = if t.dark { t.base } else { t.text };
    let st = Stroke::new((40.0 * k).max(2.0), ink);
    let arch = |r: f32, top: f32| -> Vec<Pos2> {
        let mut v = vec![pt(256.0 - r, 372.0)];
        v.extend((0..=16).map(|i| {
            let a = PI + PI * i as f32 / 16.0;
            pt(256.0 + r * a.cos(), top + r * a.sin())
        }));
        v.push(pt(256.0 + r, 372.0));
        v
    };
    p.add(Shape::line(arch(104.0, 272.0), st));
    p.add(Shape::convex_polygon(arch(44.0, 320.0), ink, Stroke::NONE));
    p.add(Shape::line(vec![pt(104.0, 384.0), pt(408.0, 384.0)], st));
}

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

/// Segmented control with an optional kbd hint after it. Returns the index the user clicked.
pub fn segmented(ui: &mut Ui, t: &Theme, id: &str, options: &[&str], active: usize) -> Option<usize> {
    let p = ui.painter().clone();
    let texts: Vec<f32> = options.iter().map(|o| text_size(&p, o, W::SemiBold, 12.0).x).collect();
    // The space around each option shrinks when the row is too narrow.
    let n = options.len() as f32;
    let pad = ((ui.available_width() - 4.0 - 2.0 * n - texts.iter().sum::<f32>()) / n).clamp(10.0, 24.0);
    let widths: Vec<f32> = texts.iter().map(|w| w + pad).collect();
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
