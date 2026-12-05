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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Check,
    X,
    Refresh,
    Trash,
    Plus,
    Undo,
    Redo,
    Export,
    Receipt,
    Arrow,
    Gear,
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
        Icon::Export => {
            line(&[(2.5, 10.0), (2.5, 13.5), (13.5, 13.5), (13.5, 10.0)]);
            line(&[(8.0, 2.0), (8.0, 10.0)]);
            line(&[(5.0, 7.0), (8.0, 10.0), (11.0, 7.0)]);
        }
        Icon::Gear => {
            p.circle_stroke(pt(8.0, 8.0), 2.2 * k, st);
            for i in 0..8 {
                let a = (i as f32 * 45.0).to_radians();
                line(&[(8.0 + 4.0 * a.cos(), 8.0 + 4.0 * a.sin()), (8.0 + 6.0 * a.cos(), 8.0 + 6.0 * a.sin())]);
            }
            p.circle_stroke(pt(8.0, 8.0), 4.0 * k, st);
        }
        Icon::Receipt => {
            closed(&[(3.5, 2.0), (12.5, 2.0), (12.5, 14.0), (11.0, 12.8), (9.5, 14.0), (8.0, 12.8), (6.5, 14.0), (5.0, 12.8), (3.5, 14.0)]);
            line(&[(6.0, 5.5), (10.0, 5.5)]);
            line(&[(6.0, 8.5), (10.0, 8.5)]);
        }
        Icon::Arrow => {
            line(&[(2.5, 8.0), (13.0, 8.0)]);
            line(&[(9.0, 4.0), (13.0, 8.0), (9.0, 12.0)]);
        }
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


