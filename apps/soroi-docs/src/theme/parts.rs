//! Small painted parts the views share. Ported from Headroom, so the apps look alike. No icon font.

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

/// `s` cut to fit `width`, with an ellipsis when it was cut.
pub fn fit(p: &Painter, s: &str, w: W, size: f32, width: f32) -> String {
    if text_size(p, s, w, size).x <= width {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let cut: String = chars[..mid].iter().collect::<String>() + "…";
        if text_size(p, &cut, w, size).x <= width { lo = mid } else { hi = mid - 1 }
    }
    chars[..lo].iter().collect::<String>().trim_end().to_string() + "…"
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Check,
    X,
    Refresh,
    Trash,
    Plus,
    Undo,
    Redo,
    Bold,
    Italic,
    Underline,
    Strike,
    AlignLeft,
    AlignCenter,
    AlignRight,
    AlignJustify,
    Bullets,
    Numbers,
    PageBreak,
    TextColor,
    Fill,
    ClearFormat,
    Share,
    Import,
    Export,
    Gear,
    Doc,
    Search,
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
        Icon::Trash => {
            line(&[(2.5, 4.5), (13.5, 4.5)]);
            line(&[(6.0, 4.5), (6.0, 2.5), (10.0, 2.5), (10.0, 4.5)]);
            line(&[(4.0, 4.5), (4.8, 13.5), (11.2, 13.5), (12.0, 4.5)]);
        }
        Icon::Plus => {
            line(&[(8.0, 3.0), (8.0, 13.0)]);
            line(&[(3.0, 8.0), (13.0, 8.0)]);
        }
        Icon::Undo | Icon::Redo => {
            let flip = if ic == Icon::Redo { -1.0 } else { 1.0 };
            let x = |v: f32| if flip < 0.0 { 16.0 - v } else { v };
            let arc: Vec<(f32, f32)> = (0..=16)
                .map(|i| {
                    let a = (-90.0 + 180.0 * i as f32 / 16.0).to_radians();
                    (x(9.0 + 4.0 * a.cos()), 9.0 + 4.0 * a.sin())
                })
                .collect();
            line(&arc);
            line(&[(x(9.0), 5.0), (x(3.5), 5.0)]);
            line(&[(x(6.0), 2.5), (x(3.5), 5.0), (x(6.0), 7.5)]);
            line(&[(x(9.0), 13.0), (x(6.0), 13.0)]);
        }
        Icon::Bold => {
            line(&[(5.0, 3.0), (5.0, 13.0)]);
            let top: Vec<(f32, f32)> = (0..=12)
                .map(|i| {
                    let a = (-90.0 + 180.0 * i as f32 / 12.0).to_radians();
                    (8.5 + 2.5 * a.cos(), 5.5 + 2.5 * a.sin())
                })
                .collect();
            let bottom: Vec<(f32, f32)> = (0..=12)
                .map(|i| {
                    let a = (-90.0 + 180.0 * i as f32 / 12.0).to_radians();
                    (9.0 + 2.5 * a.cos(), 10.5 + 2.5 * a.sin())
                })
                .collect();
            line(&[(5.0, 3.0), (8.5, 3.0)]);
            line(&top);
            line(&[(5.0, 8.0), (9.0, 8.0)]);
            line(&bottom);
            line(&[(9.0, 13.0), (5.0, 13.0)]);
        }
        Icon::Italic => {
            line(&[(7.0, 3.0), (12.0, 3.0)]);
            line(&[(4.0, 13.0), (9.0, 13.0)]);
            line(&[(9.5, 3.0), (6.5, 13.0)]);
        }
        Icon::Underline => {
            line(&[(4.5, 2.5), (4.5, 8.0), (5.5, 10.5), (8.0, 11.5), (10.5, 10.5), (11.5, 8.0), (11.5, 2.5)]);
            line(&[(3.0, 14.0), (13.0, 14.0)]);
        }
        Icon::Strike => {
            line(&[(11.5, 4.0), (10.0, 2.8), (6.0, 2.8), (4.5, 4.3), (5.0, 6.5), (8.0, 7.5)]);
            line(&[(9.5, 9.0), (11.2, 10.5), (10.5, 12.8), (8.0, 13.3), (5.0, 12.8), (4.2, 11.5)]);
            line(&[(2.5, 8.0), (13.5, 8.0)]);
        }
        Icon::Bullets | Icon::Numbers => {
            for y in [4.0, 8.0, 12.0] {
                line(&[(6.5, y), (13.5, y)]);
                if ic == Icon::Bullets {
                    p.circle_filled(pt(3.3, y), 1.1 * k, c);
                }
            }
            if ic == Icon::Numbers {
                line(&[(2.6, 2.8), (3.6, 2.4), (3.6, 5.3)]);
                line(&[(2.4, 7.0), (3.2, 6.5), (4.2, 7.0), (2.4, 9.3), (4.4, 9.3)]);
                line(&[(2.4, 11.0), (4.2, 11.0), (3.2, 12.1), (4.3, 12.6), (3.4, 13.6), (2.4, 13.3)]);
            }
        }
        Icon::PageBreak => {
            line(&[(3.5, 2.0), (3.5, 5.5), (12.5, 5.5), (12.5, 2.0)]);
            line(&[(3.5, 14.0), (3.5, 10.5), (12.5, 10.5), (12.5, 14.0)]);
            for x in [1.5, 5.0, 8.5, 12.0] {
                line(&[(x, 8.0), (x + 2.0, 8.0)]);
            }
        }
        Icon::TextColor => {
            line(&[(4.0, 11.0), (8.0, 2.5), (12.0, 11.0)]);
            line(&[(5.5, 8.0), (10.5, 8.0)]);
        }
        Icon::Search => {
            p.circle_stroke(pt(7.0, 7.0), 4.5 * k, st);
            line(&[(10.4, 10.4), (13.5, 13.5)]);
        }
        Icon::Doc => {
            closed(&[(3.5, 2.0), (9.5, 2.0), (12.5, 5.0), (12.5, 14.0), (3.5, 14.0)]);
            line(&[(9.5, 2.0), (9.5, 5.0), (12.5, 5.0)]);
            line(&[(5.5, 8.5), (10.5, 8.5)]);
            line(&[(5.5, 11.0), (9.0, 11.0)]);
        }
        Icon::AlignLeft | Icon::AlignCenter | Icon::AlignRight | Icon::AlignJustify => {
            let short = |w: f32| match ic {
                Icon::AlignLeft => (2.5, 2.5 + w),
                Icon::AlignRight => (13.5 - w, 13.5),
                Icon::AlignJustify => (2.5, 13.5),
                _ => (8.0 - w / 2.0, 8.0 + w / 2.0),
            };
            for (y, w) in [(3.5, 11.0), (6.5, 7.0), (9.5, 11.0), (12.5, 7.0)] {
                let (a, b) = short(w);
                line(&[(a, y), (b, y)]);
            }
        }
        Icon::Fill => {
            closed(&[(7.0, 2.5), (12.5, 8.0), (8.0, 12.5), (2.5, 7.0)]);
            line(&[(2.5, 7.0), (12.5, 7.0)]);
            line(&[(13.5, 10.5), (12.6, 12.4), (13.5, 13.5), (14.4, 12.4), (13.5, 10.5)]);
        }
        Icon::ClearFormat => {
            line(&[(3.0, 3.0), (12.0, 3.0)]);
            line(&[(7.5, 3.0), (5.5, 13.0)]);
            line(&[(9.5, 9.5), (13.5, 13.5)]);
            line(&[(13.5, 9.5), (9.5, 13.5)]);
        }
        Icon::Share => {
            line(&[(5.0, 6.5), (2.5, 6.5), (2.5, 13.5), (13.5, 13.5), (13.5, 6.5), (11.0, 6.5)]);
            line(&[(8.0, 2.0), (8.0, 10.0)]);
            line(&[(5.0, 5.0), (8.0, 2.0), (11.0, 5.0)]);
        }
        Icon::Import | Icon::Export => {
            line(&[(2.5, 10.0), (2.5, 13.5), (13.5, 13.5), (13.5, 10.0)]);
            line(&[(8.0, 2.0), (8.0, 10.0)]);
            if ic == Icon::Export {
                line(&[(5.0, 7.0), (8.0, 10.0), (11.0, 7.0)]);
            } else {
                line(&[(5.0, 5.0), (8.0, 2.0), (11.0, 5.0)]);
            }
        }
        Icon::Gear => {
            p.circle_stroke(pt(8.0, 8.0), 2.2 * k, st);
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                line(&[(8.0 + 4.0 * a.cos(), 8.0 + 4.0 * a.sin()), (8.0 + 6.0 * a.cos(), 8.0 + 6.0 * a.sin())]);
            }
            p.circle_stroke(pt(8.0, 8.0), 4.0 * k, st);
        }
    }
}

/// The app mark, like assets/icon.svg: a sheet of paper with lines, on a dark tile.
pub fn brand(p: &Painter, rect: Rect) {
    let k = rect.width() / 32.0;
    let at = |x: f32, y: f32| rect.min + vec2(x * k, y * k);
    let lime = Color32::from_rgb(0xbf, 0xdc, 0x6e);
    let round = |w: f32, c: Color32| Stroke::new(w * k, c);
    p.rect_filled(rect, CornerRadius::same((7.0 * k) as u8), Color32::from_rgb(0x16, 0x1b, 0x2b));
    let back = lime.gamma_multiply(0.45);
    p.add(Shape::line(vec![at(11.0, 5.5), at(22.5, 5.5), at(24.0, 6.0), at(24.5, 7.5), at(24.5, 22.0)], round(1.6, back)));
    p.rect_stroke(Rect::from_min_max(at(7.5, 8.5), at(21.5, 26.5)), CornerRadius::same((2.0 * k) as u8), round(2.0, lime), StrokeKind::Middle);
    let soft = lime.gamma_multiply(0.55);
    p.line_segment([at(11.0, 13.5), at(18.0, 13.5)], round(1.8, soft));
    p.line_segment([at(11.0, 17.0), at(18.0, 17.0)], round(1.8, soft));
    p.line_segment([at(11.0, 20.5), at(15.5, 20.5)], round(1.8, lime));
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
        Btn::Secondary => (t.hl_low.lerp_to_gamma(t.hl_med, hover), Stroke::NONE, t.text),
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

/// Floating panel frame: overlay fill and a small shadow. Menus, toasts and the action bar use it.
pub fn float_frame(t: &Theme) -> eframe::egui::Frame {
    eframe::egui::Frame::NONE
        .fill(t.overlay)
        .corner_radius(10)
        .shadow(t.shadow_sm())
}

