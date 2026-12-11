//! Painted icons and buttons. Same look as the other Soroi Desktop apps. No icon font.

use std::f32::consts::PI;

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Painter, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, Ui, Vec2, pos2, vec2,
};

use super::{Theme, W, font, motion};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Pointer,
    Arrow,
    Box,
    Ellipse,
    Pen,
    Marker,
    Highlight,
    Text,
    Step,
    Pixelate,
    Crop,
    Undo,
    Redo,
    Copy,
    Check,
    Record,
    Markup,
    X,
    Play,
    Pause,
}

fn arc(cx: f32, cy: f32, r: f32, from: f32, to: f32) -> Vec<(f32, f32)> {
    let n = 20;
    (0..=n)
        .map(|i| {
            let a = (from + (to - from) * i as f32 / n as f32) * PI / 180.0;
            (cx + r * a.cos(), cy + r * a.sin())
        })
        .collect()
}

/// Paints an icon from a 16 px grid, scaled to `size`.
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
    let fill = |pts: &[(f32, f32)]| {
        p.add(Shape::convex_polygon(
            pts.iter().map(|&(x, y)| pt(x, y)).collect(),
            c,
            Stroke::NONE,
        ));
    };
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        let rr = Rect::from_min_max(pt(x0, y0), pt(x1, y1));
        p.rect_stroke(
            rr,
            CornerRadius::same((r * k) as u8),
            st,
            StrokeKind::Middle,
        );
    };
    match ic {
        Icon::Pointer => closed(&[
            (4.0, 2.5),
            (12.5, 9.0),
            (8.5, 9.5),
            (10.5, 13.5),
            (9.0, 14.0),
            (7.0, 10.0),
            (4.0, 12.5),
        ]),
        Icon::Arrow => {
            line(&[(3.0, 13.0), (12.5, 3.5)]);
            fill(&[(13.5, 2.5), (13.0, 8.5), (7.5, 3.0)]);
        }
        Icon::Box => rect(2.5, 3.5, 13.5, 12.5, 1.5),
        Icon::Ellipse => {
            p.add(Shape::ellipse_stroke(
                pt(8.0, 8.0),
                vec2(5.8 * k, 4.6 * k),
                st,
            ));
        }
        Icon::Pen => {
            line(&[
                (3.0, 13.0),
                (3.5, 10.5),
                (11.0, 3.0),
                (13.0, 5.0),
                (5.5, 12.5),
                (3.0, 13.0),
            ]);
            line(&[(9.5, 4.5), (11.5, 6.5)]);
        }
        Icon::Marker => {
            line(&[
                (5.0, 9.5),
                (10.0, 3.0),
                (13.0, 5.5),
                (8.0, 12.0),
                (5.0, 9.5),
            ]);
            p.add(Shape::line_segment(
                [pt(2.5, 14.0), pt(13.5, 14.0)],
                Stroke::new(2.0 * k, c.gamma_multiply(0.55)),
            ));
        }
        Icon::Highlight => {
            rect(2.5, 3.5, 13.5, 12.5, 2.0);
            let r = (2.0 * k) as u8;
            p.rect_filled(
                Rect::from_min_max(pt(2.5, 3.5), pt(8.0, 12.5)),
                CornerRadius {
                    nw: r,
                    sw: r,
                    ne: 0,
                    se: 0,
                },
                c,
            );
        }
        Icon::Text => {
            line(&[(3.5, 4.5), (3.5, 3.0), (12.5, 3.0), (12.5, 4.5)]);
            line(&[(8.0, 3.0), (8.0, 13.0)]);
            line(&[(6.0, 13.0), (10.0, 13.0)]);
        }
        Icon::Step => {
            p.circle_stroke(pt(8.0, 8.0), 5.8 * k, st);
            line(&[(6.8, 6.2), (8.4, 5.0), (8.4, 11.0)]);
        }
        Icon::Pixelate => {
            for (x, y, on) in [
                (3.0, 3.0, true),
                (8.0, 3.0, false),
                (3.0, 8.0, false),
                (8.0, 8.0, true),
            ] {
                let r = Rect::from_min_max(pt(x, y), pt(x + 5.0, y + 5.0));
                if on {
                    p.rect_filled(r, CornerRadius::same(1), c);
                } else {
                    p.rect_stroke(r, CornerRadius::same(1), st, StrokeKind::Inside);
                }
            }
        }
        Icon::Crop => {
            line(&[(4.5, 1.5), (4.5, 11.5), (14.5, 11.5)]);
            line(&[(1.5, 4.5), (11.5, 4.5), (11.5, 14.5)]);
        }
        Icon::Undo | Icon::Redo => {
            let flip = |x: f32| if ic == Icon::Redo { 16.0 - x } else { x };
            let pts: Vec<(f32, f32)> = arc(8.5, 9.5, 4.5, -90.0, 90.0)
                .into_iter()
                .map(|(x, y)| (flip(x), y))
                .collect();
            let mut path = vec![(flip(3.0), 5.0)];
            path.extend(pts);
            path.push((flip(5.0), 14.0));
            line(&path);
            line(&[(flip(5.5), 2.5), (flip(3.0), 5.0), (flip(5.5), 7.5)]);
        }
        Icon::Copy => {
            closed(&[(5.5, 5.5), (13.0, 5.5), (13.0, 13.0), (5.5, 13.0)]);
            line(&[(3.0, 10.5), (3.0, 3.0), (10.5, 3.0)]);
        }
        Icon::Check => line(&[(3.5, 8.5), (6.5, 11.5), (12.5, 4.5)]),
        Icon::Record => {
            p.circle_stroke(pt(8.0, 8.0), 6.0 * k, st);
            p.circle_filled(pt(8.0, 8.0), 3.2 * k, c);
        }
        Icon::Markup => {
            rect(2.0, 3.0, 14.0, 13.0, 1.5);
            line(&[
                (4.5, 10.5),
                (7.0, 7.5),
                (9.0, 9.5),
                (10.5, 8.0),
                (12.0, 10.5),
            ]);
            p.circle_filled(pt(10.8, 5.8), 1.1 * k, c);
        }
        Icon::X => {
            line(&[(4.0, 4.0), (12.0, 12.0)]);
            line(&[(12.0, 4.0), (4.0, 12.0)]);
        }
        Icon::Play => fill(&[(4.5, 2.5), (13.0, 8.0), (4.5, 13.5)]),
        Icon::Pause => {
            p.rect_filled(
                Rect::from_min_max(pt(4.0, 3.0), pt(6.8, 13.0)),
                CornerRadius::same(1),
                c,
            );
            p.rect_filled(
                Rect::from_min_max(pt(9.2, 3.0), pt(12.0, 13.0)),
                CornerRadius::same(1),
                c,
            );
        }
    }
}

pub fn text(p: &Painter, pos: Pos2, anchor: Align2, s: &str, w: W, size: f32, c: Color32) -> Rect {
    p.text(pos, anchor, s, font(w, size), c)
}

pub fn text_size(p: &Painter, s: &str, w: W, size: f32) -> Vec2 {
    p.layout_no_wrap(s.to_string(), font(w, size), Color32::PLACEHOLDER)
        .size()
}

/// A square icon button for the tool bar.
pub fn tool(ui: &mut Ui, t: &Theme, ic: Icon, selected: bool, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
    let hover = motion::toggle(ui.ctx(), resp.id.with("h"), resp.hovered());
    let on = motion::toggle(ui.ctx(), resp.id.with("s"), selected);
    let p = ui.painter();
    let bg = t
        .overlay
        .gamma_multiply(hover)
        .lerp_to_gamma(t.iris.gamma_multiply(0.22), on);
    p.rect_filled(rect, CornerRadius::same(8), bg);
    let fg = t
        .subtle
        .lerp_to_gamma(t.text, hover.max(on))
        .lerp_to_gamma(t.iris, on);
    icon(p, rect.center(), ic, 18.0, fg);
    resp.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tip)
}

/// A button with an icon, a label and a key hint.
pub fn action(ui: &mut Ui, t: &Theme, ic: Icon, label: &str, key: &str, primary: bool) -> Response {
    let label_w = text_size(ui.painter(), label, W::SemiBold, 13.0).x;
    let key_w = if key.is_empty() {
        0.0
    } else {
        text_size(ui.painter(), key, W::MonoMedium, 11.0).x + 12.0
    };
    let size = vec2(12.0 + 16.0 + 8.0 + label_w + key_w + 14.0, 34.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hover = motion::toggle(ui.ctx(), resp.id.with("h"), resp.hovered());
    let p = ui.painter();
    let (bg, fg) = if primary {
        (t.iris.lerp_to_gamma(t.text, 0.12 * hover), t.base)
    } else {
        (t.overlay.lerp_to_gamma(t.hl_med, hover), t.text)
    };
    p.rect_filled(rect, CornerRadius::same(8), bg);
    icon(
        p,
        pos2(rect.left() + 12.0 + 8.0, rect.center().y),
        ic,
        16.0,
        fg,
    );
    text(
        p,
        pos2(rect.left() + 36.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        W::SemiBold,
        13.0,
        fg,
    );
    if !key.is_empty() {
        let kc = if primary {
            t.base.gamma_multiply(0.7)
        } else {
            t.muted
        };
        text(
            p,
            pos2(rect.right() - 14.0, rect.center().y),
            Align2::RIGHT_CENTER,
            key,
            W::MonoMedium,
            11.0,
            kc,
        );
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// A round color well.
pub fn swatch(ui: &mut Ui, t: &Theme, c: Color32, selected: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 34.0), Sense::click());
    let on = motion::toggle(ui.ctx(), resp.id.with("s"), selected);
    let p = ui.painter();
    let center = rect.center();
    if on > 0.0 {
        p.circle_stroke(center, 11.0, Stroke::new(2.0, t.text.gamma_multiply(on)));
    }
    p.circle_filled(center, 8.0, c);
    p.circle_stroke(center, 8.0, Stroke::new(1.0, t.hl_high));
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// The tool bar button that shows the current color and size, and opens their popover.
pub fn color_button(
    ui: &mut Ui,
    t: &Theme,
    c: Color32,
    size: crate::features::edit::marks::Size,
    open: bool,
) -> Response {
    use crate::features::edit::marks::Size;
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
    let hover = motion::toggle(ui.ctx(), resp.id.with("h"), resp.hovered() || open);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), t.overlay.gamma_multiply(hover));
    let r = match size {
        Size::S => 6.0,
        Size::M => 7.5,
        Size::L => 9.0,
    };
    p.circle_filled(rect.center(), r, c);
    p.circle_stroke(rect.center(), r, Stroke::new(1.0, t.hl_high));
    resp.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Color and size (1 to 8)")
}

/// The fill of a lighter or a darker highlight, for its buttons.
fn shade_color(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(0x1d, 0x1d, 0x22)
    } else {
        Color32::WHITE
    }
}

/// The tool bar button for the highlight tool: lighter or darker, and the strength.
pub fn shade_button(
    ui: &mut Ui,
    t: &Theme,
    dark: bool,
    size: crate::features::edit::marks::Size,
    open: bool,
) -> Response {
    use crate::features::edit::marks::Size;
    let (rect, resp) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
    let hover = motion::toggle(ui.ctx(), resp.id.with("h"), resp.hovered() || open);
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), t.overlay.gamma_multiply(hover));
    let r = match size {
        Size::S => 6.0,
        Size::M => 7.5,
        Size::L => 9.0,
    };
    p.circle_filled(rect.center(), r, shade_color(dark));
    p.circle_stroke(rect.center(), r, Stroke::new(1.0, t.hl_high));
    resp.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Lighter or darker (1, 2), and strength")
}

/// A choice between a lighter and a darker highlight, with its name.
pub fn shade_swatch(ui: &mut Ui, t: &Theme, dark: bool, selected: bool) -> Response {
    let label = if dark { "Darker" } else { "Lighter" };
    let w = text_size(ui.painter(), label, W::Medium, 13.0).x + 40.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
    let hover = motion::toggle(ui.ctx(), resp.id.with("h"), resp.hovered());
    let on = motion::toggle(ui.ctx(), resp.id.with("s"), selected);
    let p = ui.painter();
    p.rect_filled(
        rect.shrink2(vec2(1.0, 3.0)),
        CornerRadius::same(8),
        t.overlay.gamma_multiply(hover.max(on)),
    );
    let dot = pos2(rect.left() + 17.0, rect.center().y);
    p.circle_filled(dot, 7.0, shade_color(dark));
    p.circle_stroke(dot, 7.0, Stroke::new(1.0, t.hl_high));
    let c = t.subtle.lerp_to_gamma(t.text, hover.max(on));
    text(
        p,
        pos2(rect.left() + 30.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        W::Medium,
        13.0,
        c,
    );
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// A dot that shows a stroke width.
pub fn width_button(ui: &mut Ui, t: &Theme, radius: f32, selected: bool, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(28.0, 34.0), Sense::click());
    let hover = motion::toggle(ui.ctx(), resp.id.with("h"), resp.hovered());
    let on = motion::toggle(ui.ctx(), resp.id.with("s"), selected);
    let p = ui.painter();
    p.rect_filled(
        rect.shrink2(vec2(1.0, 3.0)),
        CornerRadius::same(8),
        t.overlay.gamma_multiply(hover.max(on * 0.8)),
    );
    p.circle_filled(
        rect.center(),
        radius,
        t.subtle.lerp_to_gamma(t.text, hover.max(on)),
    );
    resp.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tip)
}

pub fn divider(ui: &mut Ui, t: &Theme) {
    let (rect, _) = ui.allocate_exact_size(vec2(9.0, 34.0), Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range().shrink(8.0),
        Stroke::new(1.0, t.hl_med),
    );
}
