//! Small painted parts the views share. Ported from Sheets, so the apps look alike. No icon font.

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
    Refresh,
    Trash,
    Undo,
    Redo,
    Gear,
    Folder,
    Open,
    Download,
    Copy,
    Bookmark,
    Pointer,
    Highlight,
    Pen,
    Text,
    Note,
    RotateLeft,
    RotateRight,
    Split,
    AddPages,
    ZoomIn,
    ZoomOut,
    Search,
    Print,
    Back,
    Up,
    Down,
    Page,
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
    let arc = |cx: f32, cy: f32, r: f32, from: f32, to: f32| -> Vec<(f32, f32)> {
        (0..=20)
            .map(|i| {
                let a = (from + (to - from) * i as f32 / 20.0).to_radians();
                (cx + r * a.cos(), cy + r * a.sin())
            })
            .collect()
    };
    match ic {
        Icon::Check => line(&[(3.5, 8.5), (6.5, 11.5), (12.5, 4.5)]),
        Icon::X => {
            line(&[(4.0, 4.0), (12.0, 12.0)]);
            line(&[(12.0, 4.0), (4.0, 12.0)]);
        }
        Icon::Refresh => {
            line(&arc(8.0, 8.0, 5.0, -60.0, 230.0));
            line(&[(10.0, 2.8), (10.6, 3.7), (9.4, 5.9)]);
        }
        Icon::Trash => {
            line(&[(2.5, 4.5), (13.5, 4.5)]);
            line(&[(6.0, 4.5), (6.0, 2.5), (10.0, 2.5), (10.0, 4.5)]);
            line(&[(4.0, 4.5), (4.8, 13.5), (11.2, 13.5), (12.0, 4.5)]);
        }
        Icon::Undo | Icon::Redo => {
            let x = |v: f32| if ic == Icon::Redo { 16.0 - v } else { v };
            let a: Vec<(f32, f32)> = arc(9.0, 9.0, 4.0, -90.0, 90.0).into_iter().map(|(px, py)| (x(px), py)).collect();
            line(&a);
            line(&[(x(9.0), 5.0), (x(3.5), 5.0)]);
            line(&[(x(6.0), 2.5), (x(3.5), 5.0), (x(6.0), 7.5)]);
            line(&[(x(9.0), 13.0), (x(6.0), 13.0)]);
        }
        Icon::Gear => {
            p.circle_stroke(pt(8.0, 8.0), 2.2 * k, st);
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                line(&[(8.0 + 4.0 * a.cos(), 8.0 + 4.0 * a.sin()), (8.0 + 6.0 * a.cos(), 8.0 + 6.0 * a.sin())]);
            }
            p.circle_stroke(pt(8.0, 8.0), 4.0 * k, st);
        }
        Icon::Folder => closed(&[(2.0, 3.5), (6.5, 3.5), (8.0, 5.0), (14.0, 5.0), (14.0, 12.5), (2.0, 12.5)]),
        Icon::Open => {
            line(&[(2.0, 12.5), (2.0, 3.5), (6.5, 3.5), (8.0, 5.0), (12.5, 5.0), (12.5, 7.0)]);
            closed(&[(2.0, 12.5), (4.5, 7.5), (15.0, 7.5), (12.5, 12.5)]);
        }
        Icon::Download => {
            line(&[(2.5, 10.0), (2.5, 13.5), (13.5, 13.5), (13.5, 10.0)]);
            line(&[(8.0, 2.0), (8.0, 10.0)]);
            line(&[(5.0, 7.0), (8.0, 10.0), (11.0, 7.0)]);
        }
        Icon::Copy => {
            closed(&[(5.5, 5.5), (13.5, 5.5), (13.5, 13.5), (5.5, 13.5)]);
            line(&[(3.0, 10.5), (2.5, 10.5), (2.5, 2.5), (10.5, 2.5), (10.5, 3.0)]);
        }
        Icon::Bookmark => closed(&[(4.0, 2.5), (12.0, 2.5), (12.0, 13.5), (8.0, 10.0), (4.0, 13.5)]),
        Icon::Pointer => closed(&[(4.0, 2.5), (12.5, 9.0), (8.5, 9.5), (10.5, 13.5), (9.0, 14.2), (7.0, 10.3), (4.0, 13.0)]),
        Icon::Highlight => {
            closed(&[(9.5, 2.5), (13.5, 6.5), (8.0, 12.0), (4.0, 8.0)]);
            line(&[(4.0, 8.0), (2.5, 11.5), (4.5, 13.5), (8.0, 12.0)]);
            line(&[(2.0, 14.5), (14.0, 14.5)]);
        }
        Icon::Pen => {
            closed(&[(11.0, 2.5), (13.5, 5.0), (5.5, 13.0), (2.5, 13.5), (3.0, 10.5)]);
            line(&[(9.5, 4.0), (12.0, 6.5)]);
        }
        Icon::Text => {
            line(&[(3.0, 3.5), (13.0, 3.5)]);
            line(&[(3.0, 3.5), (3.0, 5.0)]);
            line(&[(13.0, 3.5), (13.0, 5.0)]);
            line(&[(8.0, 3.5), (8.0, 13.0)]);
            line(&[(6.0, 13.0), (10.0, 13.0)]);
        }
        Icon::Note => {
            closed(&[(2.5, 2.5), (13.5, 2.5), (13.5, 10.0), (10.0, 13.5), (2.5, 13.5)]);
            line(&[(13.5, 10.0), (10.0, 10.0), (10.0, 13.5)]);
            line(&[(5.0, 6.0), (11.0, 6.0)]);
            line(&[(5.0, 8.5), (8.5, 8.5)]);
        }
        Icon::RotateLeft | Icon::RotateRight => {
            let x = |v: f32| if ic == Icon::RotateRight { 16.0 - v } else { v };
            let a: Vec<(f32, f32)> = arc(8.5, 9.0, 5.0, -150.0, 120.0).into_iter().map(|(px, py)| (x(px), py)).collect();
            line(&a);
            line(&[(x(2.0), 3.0), (x(4.2), 6.6), (x(7.8), 5.0)]);
        }
        Icon::Split => {
            p.circle_stroke(pt(4.5, 4.5), 2.0 * k, st);
            p.circle_stroke(pt(4.5, 11.5), 2.0 * k, st);
            line(&[(6.2, 5.6), (14.0, 12.0)]);
            line(&[(6.2, 10.4), (14.0, 4.0)]);
        }
        Icon::AddPages => {
            closed(&[(2.5, 2.5), (9.0, 2.5), (11.5, 5.0), (11.5, 8.0)]);
            line(&[(11.5, 8.0), (11.5, 5.0)]);
            line(&[(2.5, 2.5), (2.5, 13.5), (8.0, 13.5)]);
            line(&[(12.0, 9.5), (12.0, 15.0)]);
            line(&[(9.25, 12.25), (14.75, 12.25)]);
        }
        Icon::ZoomIn | Icon::ZoomOut => {
            p.circle_stroke(pt(7.0, 7.0), 4.5 * k, st);
            line(&[(10.3, 10.3), (14.0, 14.0)]);
            line(&[(5.0, 7.0), (9.0, 7.0)]);
            if ic == Icon::ZoomIn {
                line(&[(7.0, 5.0), (7.0, 9.0)]);
            }
        }
        Icon::Search => {
            p.circle_stroke(pt(7.0, 7.0), 4.5 * k, st);
            line(&[(10.3, 10.3), (14.0, 14.0)]);
        }
        Icon::Print => {
            closed(&[(4.5, 2.5), (11.5, 2.5), (11.5, 6.0), (4.5, 6.0)]);
            line(&[(4.5, 11.0), (2.0, 11.0), (2.0, 6.0), (14.0, 6.0), (14.0, 11.0), (11.5, 11.0)]);
            closed(&[(4.5, 9.0), (11.5, 9.0), (11.5, 14.0), (4.5, 14.0)]);
        }
        Icon::Back => {
            line(&[(13.0, 8.0), (3.0, 8.0)]);
            line(&[(7.5, 3.5), (3.0, 8.0), (7.5, 12.5)]);
        }
        Icon::Up => line(&[(3.5, 10.5), (8.0, 6.0), (12.5, 10.5)]),
        Icon::Down => line(&[(3.5, 6.0), (8.0, 10.5), (12.5, 6.0)]),
        Icon::Page => {
            closed(&[(3.5, 1.5), (9.5, 1.5), (12.5, 4.5), (12.5, 14.5), (3.5, 14.5)]);
            line(&[(9.5, 1.5), (9.5, 4.5), (12.5, 4.5)]);
        }
    }
}

/// The app mark, like assets/icon.svg: a page with a folded corner and a signature, on a dark tile.
pub fn brand(p: &Painter, rect: Rect) {
    let k = rect.width() / 32.0;
    let at = |x: f32, y: f32| rect.min + vec2(x * k, y * k);
    let red = Color32::from_rgb(0xf0, 0x6a, 0x6a);
    p.rect_filled(rect, CornerRadius::same((7.0 * k) as u8), Color32::from_rgb(0x16, 0x1b, 0x2b));
    let st = Stroke::new(2.0 * k, red);
    p.add(Shape::closed_line(
        vec![at(8.0, 6.5), at(18.5, 6.5), at(23.5, 11.5), at(23.5, 25.5), at(8.0, 25.5)],
        st,
    ));
    p.add(Shape::line(vec![at(18.5, 6.5), at(18.5, 11.5), at(23.5, 11.5)], Stroke::new(1.6 * k, red.gamma_multiply(0.5))));
    p.line_segment([at(11.0, 15.0), at(18.0, 15.0)], Stroke::new(1.8 * k, red.gamma_multiply(0.55)));
    let sig: Vec<Pos2> = (0..=24)
        .map(|i| {
            let x = 11.0 + 8.0 * i as f32 / 24.0;
            at(x, 21.0 - 1.2 * (i as f32 * 0.8).sin())
        })
        .collect();
    p.add(Shape::line(sig, Stroke::new(1.8 * k, red)));
}

/// A key hint for this platform: macOS calls Alt "Opt", and its Delete key says "⌫".
pub fn key_hint(linux: &str) -> String {
    if cfg!(target_os = "macos") {
        linux.replace("Alt", "Opt").replace("Ctrl", "Cmd").replace("Del", "⌫")
    } else {
        linux.to_string()
    }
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
        Btn::Secondary => (t.overlay.lerp_to_gamma(t.hl_med, hover), Stroke::NONE, t.text),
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
    if !ui.is_enabled() {
        icon(ui.painter(), rect.center(), ic, 15.0, t.muted.gamma_multiply(0.7));
        return resp;
    }
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    let fill = if on { Theme::tint(t.iris, 0.16) } else { t.hl_low.gamma_multiply(hover) };
    p.rect_filled(rect, CornerRadius::same(8), fill);
    let c = if on { t.iris } else { t.subtle.lerp_to_gamma(t.text, hover) };
    icon(p, rect.center(), ic, 15.0, c);
    resp
}

/// Floating panel frame: overlay fill and a small shadow. Menus, toasts and dialogs use it.
pub fn float_frame(t: &Theme) -> eframe::egui::Frame {
    eframe::egui::Frame::NONE
        .fill(t.overlay)
        .corner_radius(10)
        .shadow(t.shadow_sm())
}

