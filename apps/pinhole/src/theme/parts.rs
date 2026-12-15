//! Small painted parts the views share. Ported from Lookout, so the apps look alike. No icon font.

use std::f32::consts::PI;

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Painter, Pos2, Rect, Response, Sense, Shape,
    Stroke, Ui, Vec2, pos2, vec2,
};

use super::{Theme, W, font, motion};

pub fn text(p: &Painter, pos: Pos2, anchor: Align2, s: &str, w: W, size: f32, c: Color32) -> Rect {
    p.text(pos, anchor, s, font(w, size), c)
}

pub fn text_size(p: &Painter, s: &str, w: W, size: f32) -> Vec2 {
    p.layout_no_wrap(s.to_string(), font(w, size), Color32::PLACEHOLDER)
        .size()
}

/// Cuts `s` with "…" so it fits in `max` pixels.
pub fn fit(p: &Painter, s: &str, w: W, size: f32, max: f32) -> String {
    if text_size(p, s, w, size).x <= max {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let cut: String = chars[..mid].iter().collect::<String>() + "…";
        if text_size(p, &cut, w, size).x <= max {
            lo = mid
        } else {
            hi = mid - 1
        }
    }
    let cut: String = chars[..lo].iter().collect();
    format!("{}…", cut.trim_end())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Check,
    Gear,
    Prev,
    Next,
    ZoomIn,
    ZoomOut,
    Rotate,
    RotateLeft,
    Info,
    Expand,
    Play,
    Pause,
    Trash,
    Folder,
    Strip,
    Grid,
    Image,
    Copy,
    Export,
}

fn arc(center: Pos2, r: f32, from: f32, to: f32) -> Vec<Pos2> {
    let n = 16;
    (0..=n)
        .map(|i| {
            let a = from + (to - from) * i as f32 / n as f32;
            center + vec2(a.cos() * r, a.sin() * r)
        })
        .collect()
}

/// Paints an icon in a 16 px box scaled to `size`.
pub fn icon(p: &Painter, center: Pos2, ic: Icon, size: f32, c: Color32) {
    let k = size / 16.0;
    let pt = |x: f32, y: f32| center + vec2((x - 8.0) * k, (y - 8.0) * k);
    let st = Stroke::new(1.5, c);
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(
            pts.iter().map(|&(x, y)| pt(x, y)).collect(),
            st,
        ));
    };
    let closed = |pts: &[(f32, f32)]| {
        p.add(Shape::closed_line(
            pts.iter().map(|&(x, y)| pt(x, y)).collect(),
            st,
        ));
    };
    match ic {
        Icon::Check => line(&[(3.5, 8.5), (6.5, 11.5), (12.5, 4.5)]),
        Icon::Gear => {
            p.circle_stroke(pt(8.0, 8.0), 2.2 * k, st);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let (s, co) = a.sin_cos();
                p.line_segment([pt(8.0 + co * 4.4, 8.0 + s * 4.4), pt(8.0 + co * 6.2, 8.0 + s * 6.2)], st);
            }
            p.circle_stroke(pt(8.0, 8.0), 4.4 * k, st);
        }
        Icon::Prev => line(&[(10.0, 3.0), (5.0, 8.0), (10.0, 13.0)]),
        Icon::Next => line(&[(6.0, 3.0), (11.0, 8.0), (6.0, 13.0)]),
        Icon::ZoomIn | Icon::ZoomOut => {
            p.circle_stroke(pt(7.0, 7.0), 4.5 * k, st);
            line(&[(10.3, 10.3), (14.0, 14.0)]);
            line(&[(5.0, 7.0), (9.0, 7.0)]);
            if ic == Icon::ZoomIn {
                line(&[(7.0, 5.0), (7.0, 9.0)]);
            }
        }
        Icon::Rotate => {
            p.add(Shape::line(
                arc(pt(8.0, 8.5), 5.0 * k, -PI * 0.5, PI * 1.25),
                st,
            ));
            line(&[(5.5, 1.5), (8.0, 3.5), (5.5, 5.5)]);
        }
        Icon::Export => {
            line(&[(2.5, 10.0), (2.5, 13.5), (13.5, 13.5), (13.5, 10.0)]);
            line(&[(8.0, 2.5), (8.0, 10.5)]);
            line(&[(5.0, 7.5), (8.0, 10.5), (11.0, 7.5)]);
        }
        Icon::Info => {
            p.circle_stroke(pt(8.0, 8.0), 6.0 * k, st);
            line(&[(8.0, 7.0), (8.0, 11.5)]);
            p.circle_filled(pt(8.0, 4.8), 0.9 * k, c);
        }
        Icon::Expand => {
            line(&[(2.5, 6.0), (2.5, 2.5), (6.0, 2.5)]);
            line(&[(10.0, 2.5), (13.5, 2.5), (13.5, 6.0)]);
            line(&[(13.5, 10.0), (13.5, 13.5), (10.0, 13.5)]);
            line(&[(6.0, 13.5), (2.5, 13.5), (2.5, 10.0)]);
        }
        Icon::Play => {
            p.add(Shape::convex_polygon(
                [(5.0, 3.0), (13.0, 8.0), (5.0, 13.0)]
                    .iter()
                    .map(|&(x, y)| pt(x, y))
                    .collect(),
                c,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            for x in [4.5, 9.5] {
                p.rect_filled(
                    Rect::from_min_max(pt(x, 3.0), pt(x + 2.5, 13.0)),
                    CornerRadius::same(1),
                    c,
                );
            }
        }
        Icon::Trash => {
            line(&[(2.5, 4.0), (13.5, 4.0)]);
            line(&[(6.0, 4.0), (6.5, 2.0), (9.5, 2.0), (10.0, 4.0)]);
            closed(&[(4.0, 4.0), (12.0, 4.0), (11.2, 14.0), (4.8, 14.0)]);
            line(&[(6.8, 6.5), (6.8, 11.5)]);
            line(&[(9.2, 6.5), (9.2, 11.5)]);
        }
        Icon::Folder => closed(&[
            (2.0, 4.0),
            (6.0, 4.0),
            (7.5, 5.5),
            (14.0, 5.5),
            (14.0, 13.0),
            (2.0, 13.0),
        ]),
        Icon::Strip => {
            closed(&[(1.5, 4.0), (14.5, 4.0), (14.5, 12.0), (1.5, 12.0)]);
            line(&[(6.0, 4.0), (6.0, 12.0)]);
            line(&[(10.0, 4.0), (10.0, 12.0)]);
        }
        Icon::Grid => {
            closed(&[(2.5, 2.5), (6.5, 2.5), (6.5, 6.5), (2.5, 6.5)]);
            closed(&[(9.5, 2.5), (13.5, 2.5), (13.5, 6.5), (9.5, 6.5)]);
            closed(&[(2.5, 9.5), (6.5, 9.5), (6.5, 13.5), (2.5, 13.5)]);
            closed(&[(9.5, 9.5), (13.5, 9.5), (13.5, 13.5), (9.5, 13.5)]);
        }
        Icon::RotateLeft => {
            p.add(Shape::line(
                arc(pt(8.0, 8.5), 5.0 * k, PI * 1.5, -PI * 0.25),
                st,
            ));
            line(&[(10.5, 1.5), (8.0, 3.5), (10.5, 5.5)]);
        }
        Icon::Copy => {
            closed(&[(5.5, 5.5), (13.0, 5.5), (13.0, 13.0), (5.5, 13.0)]);
            line(&[(3.0, 10.5), (3.0, 3.0), (10.5, 3.0)]);
        }
        Icon::Image => {
            closed(&[(2.0, 3.0), (14.0, 3.0), (14.0, 13.0), (2.0, 13.0)]);
            line(&[
                (2.0, 11.0),
                (6.0, 7.5),
                (9.0, 10.0),
                (11.0, 8.5),
                (14.0, 11.0),
            ]);
            p.circle_filled(pt(10.5, 5.8), 1.1 * k, c);
        }
    }
}

/// The app mark, like assets/icon.svg: a camera aperture ring with the pinhole on a foam to iris tile.
pub fn brand(p: &Painter, t: &Theme, rect: Rect) {
    let r = CornerRadius::same((rect.width() * 0.24) as u8);
    p.rect_filled(rect, r, t.foam.lerp_to_gamma(t.iris, 0.5));
    let k = rect.width() / 512.0;
    let ink = if t.dark { t.base } else { t.text };
    let c = rect.min + vec2(256.0 * k, 256.0 * k);
    p.circle_stroke(c, 128.0 * k, Stroke::new((36.0 * k).max(1.6), ink));
    p.circle_filled(c, (34.0 * k).max(1.4), ink);
}

/// Tinted tag: text in its color on a low-opacity fill of the same color. Returns its rect.
pub fn tag(p: &Painter, t: &Theme, left_center: Pos2, s: &str, c: Color32) -> Rect {
    let ts = text_size(p, s, W::SemiBold, 11.0);
    let r = Rect::from_min_size(left_center - vec2(0.0, 10.0), vec2(ts.x + 16.0, 20.0));
    p.rect_filled(r, CornerRadius::same(5), Theme::tint(c, 0.16));
    text(
        p,
        r.left_center() + vec2(8.0, 0.0),
        Align2::LEFT_CENTER,
        s,
        W::SemiBold,
        11.0,
        t.readable(c, t.overlay),
    );
    r
}

/// Button with an icon before the text. `danger` tints the hover love.
pub fn button(ui: &mut Ui, t: &Theme, label: &str, ic: Icon, danger: bool) -> Response {
    let p = ui.painter().clone();
    let ts = text_size(&p, label, W::SemiBold, 12.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(44.0 + ts.x, 30.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let fill = if danger {
        t.overlay.lerp_to_gamma(Theme::tint(t.love, 0.22), hover)
    } else {
        t.overlay.lerp_to_gamma(t.hl_med, hover)
    };
    let tc = if danger {
        t.subtle.lerp_to_gamma(t.readable(t.love, t.overlay), hover)
    } else {
        t.subtle.lerp_to_gamma(t.text, hover)
    };
    p.rect_filled(rect, CornerRadius::same(8), fill);
    icon(&p, pos2(rect.min.x + 19.0, rect.center().y), ic, 14.0, tc);
    text(
        &p,
        pos2(rect.min.x + 32.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        W::SemiBold,
        12.0,
        tc,
    );
    resp
}

/// Square icon button with a hover fill. `on` tints it iris.
pub fn icon_button(ui: &mut Ui, t: &Theme, id: Id, rect: Rect, ic: Icon, on: bool) -> Response {
    let resp = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    let fill = if on {
        Theme::tint(t.iris, 0.16 + 0.08 * hover)
    } else {
        t.hl_low
            .lerp_to_gamma(t.overlay, hover)
            .gamma_multiply(hover)
    };
    p.rect_filled(rect, CornerRadius::same(8), fill);
    let c = if on {
        t.iris
    } else {
        t.subtle.lerp_to_gamma(t.text, hover)
    };
    icon(p, rect.center(), ic, 15.0, c);
    resp
}

/// Round button that floats over the image: the previous and next arrows.
pub fn float_button(ui: &mut Ui, t: &Theme, id: Id, center: Pos2, ic: Icon, show: f32) -> Response {
    let rect = Rect::from_center_size(center, vec2(40.0, 40.0));
    let resp = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    let fill = t.overlay.lerp_to_gamma(t.hl_med, hover);
    p.circle_filled(center, 20.0, fill.gamma_multiply(0.92 * show));
    p.circle_stroke(
        center,
        20.0,
        Stroke::new(1.0, t.hl_med.gamma_multiply(show)),
    );
    icon(p, center, ic, 16.0, t.text.gamma_multiply(show));
    resp
}

/// Floating panel frame: overlay fill, hairline border, small shadow. Menus and toasts use it.
pub fn float_frame(t: &Theme) -> eframe::egui::Frame {
    eframe::egui::Frame::NONE
        .fill(t.overlay)
        .stroke(Stroke::new(1.0, t.hl_med))
        .corner_radius(10)
        .shadow(t.shadow_sm())
}

/// Menu row with an icon, a label and a key hint at the right edge.
pub fn menu_item(
    ui: &mut Ui,
    t: &Theme,
    ic: Icon,
    label: &str,
    hint: &str,
    danger: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(MENU_W, 32.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(6), t.hl_med.gamma_multiply(0.7));
    }
    let tc = if danger {
        t.readable(t.love, t.overlay)
    } else {
        t.text
    };
    let ic_c = if danger { tc } else { t.subtle };
    let mid = rect.center().y;
    icon(p, pos2(rect.min.x + 18.0, mid), ic, 14.0, ic_c);
    text(
        p,
        pos2(rect.min.x + 34.0, mid),
        Align2::LEFT_CENTER,
        label,
        W::Medium,
        13.0,
        tc,
    );
    text(
        p,
        pos2(rect.max.x - 10.0, mid),
        Align2::RIGHT_CENTER,
        hint,
        W::MonoMedium,
        10.0,
        t.muted,
    );
    resp
}

pub const MENU_W: f32 = 230.0;

pub fn menu_separator(ui: &mut Ui, t: &Theme) {
    let (r, _) = ui.allocate_exact_size(vec2(MENU_W, 7.0), Sense::hover());
    ui.painter().hline(
        r.x_range().shrink(6.0),
        r.center().y,
        Stroke::new(1.0, t.hl_med),
    );
}
