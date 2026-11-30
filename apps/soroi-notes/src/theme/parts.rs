//! Small painted parts the views share. Ported from Lookout, so the apps look alike. No icon font.

use std::f32::consts::PI;

use eframe::egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2,
};

use super::{Theme, W, font, motion};

pub fn text(p: &Painter, pos: Pos2, anchor: Align2, s: &str, w: W, size: f32, c: Color32) -> Rect {
    p.text(pos, anchor, s, font(w, size), c)
}

pub fn text_size(p: &Painter, s: &str, w: W, size: f32) -> Vec2 {
    p.layout_no_wrap(s.to_string(), font(w, size), Color32::PLACEHOLDER).size()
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
    Palette,
    Search,
    Plus,
    Link,
    Trash,
    External,
    Image,
    SignOut,
    Page,
    Gear,
    Calendar,
    Bell,
    Left,
    Right,
    X,
}

fn arc(center: Pos2, r: f32, from: f32, to: f32) -> Vec<Pos2> {
    let n = 14;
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
        p.add(Shape::line(pts.iter().map(|&(x, y)| pt(x, y)).collect(), st));
    };
    let rect = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        p.rect_stroke(
            Rect::from_min_max(pt(x0, y0), pt(x1, y1)),
            CornerRadius::same((r * k) as u8),
            st,
            StrokeKind::Middle,
        );
    };
    match ic {
        Icon::Check => line(&[(3.5, 8.5), (6.5, 11.5), (12.5, 4.5)]),
        Icon::Palette => {
            p.circle_stroke(pt(8.0, 8.0), 5.5 * k, st);
            for (x, y) in [(5.6, 6.6), (8.0, 5.0), (10.4, 6.6)] {
                p.circle_filled(pt(x, y), 1.0 * k, c);
            }
            p.circle_stroke(pt(9.6, 10.4), 1.2 * k, st);
        }
        Icon::Search => {
            p.circle_stroke(pt(7.0, 7.0), 4.25 * k, st);
            line(&[(10.2, 10.2), (13.5, 13.5)]);
        }
        Icon::Plus => {
            line(&[(8.0, 3.0), (8.0, 13.0)]);
            line(&[(3.0, 8.0), (13.0, 8.0)]);
        }
        Icon::Link => {
            p.add(Shape::line(arc(pt(5.5, 10.5), 2.75 * k, PI * 0.25, PI * 1.25), st));
            p.add(Shape::line(arc(pt(10.5, 5.5), 2.75 * k, PI * 1.25, PI * 2.25), st));
            line(&[(6.25, 9.75), (9.75, 6.25)]);
        }
        Icon::Trash => {
            line(&[(2.5, 4.5), (13.5, 4.5)]);
            line(&[(6.0, 4.5), (6.0, 2.5), (10.0, 2.5), (10.0, 4.5)]);
            line(&[(4.0, 4.5), (4.75, 13.5), (11.25, 13.5), (12.0, 4.5)]);
        }
        Icon::External => {
            line(&[(9.5, 2.5), (13.5, 2.5), (13.5, 6.5)]);
            line(&[(13.5, 2.5), (7.5, 8.5)]);
            line(&[(11.5, 9.5), (11.5, 13.5), (2.5, 13.5), (2.5, 4.5), (6.5, 4.5)]);
        }
        Icon::Image => {
            rect(2.0, 3.0, 14.0, 13.0, 2.0);
            p.circle_filled(pt(5.75, 6.5), 1.25 * k, c);
            line(&[(2.5, 12.0), (6.5, 8.5), (9.0, 10.5), (11.0, 8.75), (13.5, 11.0)]);
        }
        Icon::SignOut => {
            line(&[(6.5, 2.5), (2.5, 2.5), (2.5, 13.5), (6.5, 13.5)]);
            line(&[(6.0, 8.0), (13.5, 8.0)]);
            line(&[(10.5, 5.0), (13.5, 8.0), (10.5, 11.0)]);
        }
        Icon::Gear => {
            p.circle_stroke(pt(8.0, 8.0), 2.25 * k, st);
            p.circle_stroke(pt(8.0, 8.0), 4.75 * k, st);
            for i in 0..8 {
                let a = i as f32 * PI / 4.0;
                let (s, c2) = a.sin_cos();
                line(&[(8.0 + c2 * 4.75, 8.0 + s * 4.75), (8.0 + c2 * 6.5, 8.0 + s * 6.5)]);
            }
        }
        Icon::Calendar => {
            rect(2.5, 3.5, 13.5, 13.5, 2.0);
            line(&[(2.5, 6.75), (13.5, 6.75)]);
            line(&[(5.5, 2.0), (5.5, 4.5)]);
            line(&[(10.5, 2.0), (10.5, 4.5)]);
        }
        Icon::Bell => {
            let mut body = vec![pt(3.0, 11.5), pt(4.25, 9.75)];
            body.extend(arc(pt(8.0, 6.5), 3.75 * k, PI, PI * 2.0));
            body.extend([pt(11.75, 9.75), pt(13.0, 11.5), pt(3.0, 11.5)]);
            p.add(Shape::line(body, st));
            p.add(Shape::line(arc(pt(8.0, 12.25), 1.5 * k, PI * 0.1, PI * 0.9), st));
        }
        Icon::Left => line(&[(9.75, 4.0), (5.75, 8.0), (9.75, 12.0)]),
        Icon::Right => line(&[(6.25, 4.0), (10.25, 8.0), (6.25, 12.0)]),
        Icon::X => {
            line(&[(4.5, 4.5), (11.5, 11.5)]);
            line(&[(11.5, 4.5), (4.5, 11.5)]);
        }
        Icon::Page => {
            line(&[(3.5, 1.75), (9.5, 1.75), (12.5, 4.75), (12.5, 14.25), (3.5, 14.25), (3.5, 1.75)]);
            line(&[(6.0, 8.0), (10.0, 8.0)]);
            line(&[(6.0, 11.0), (8.5, 11.0)]);
        }
    }
}

/// A square check box, 16 px.
pub fn checkbox(p: &Painter, t: &Theme, center: Pos2, on: bool) {
    let r = Rect::from_center_size(center, vec2(16.0, 16.0));
    let radius = CornerRadius::same(5);
    if on {
        p.rect_filled(r, radius, t.iris);
        icon(p, center, Icon::Check, 12.0, if t.dark { t.base } else { t.surface });
    } else {
        p.rect_stroke(r, radius, Stroke::new(1.5, t.muted), StrokeKind::Inside);
    }
}

/// The round check mark of a task. Overdue tasks get a love ring.
pub fn task_circle(ui: &Ui, t: &Theme, id: Id, center: Pos2, r: f32, done: bool, overdue: bool) -> Response {
    let hit = Rect::from_center_size(center, Vec2::splat(r * 2.0 + 8.0));
    let resp = ui.interact(hit, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    if done {
        p.circle_filled(center, r, t.iris);
        icon(p, center, Icon::Check, r * 1.6, if t.dark { t.base } else { t.surface });
    } else {
        let c = if overdue { t.readable(t.love, t.surface) } else { t.muted };
        p.circle_stroke(center, r, Stroke::new(1.5, if resp.hovered() { t.iris } else { c }));
        if resp.hovered() {
            icon(p, center, Icon::Check, r * 1.5, t.iris);
        }
    }
    resp
}

/// The Soroi Notes mark, like the web logo: a page with a folded corner and a link dot on a dark tile.
pub fn brand(p: &Painter, _t: &Theme, rect: Rect) {
    let tile = Color32::from_rgb(0x1b, 0x22, 0x1e);
    let moss = Color32::from_rgb(0x86, 0xd1, 0xa0);
    p.rect_filled(rect, CornerRadius::same((rect.width() * 7.0 / 32.0) as u8), tile);
    let k = rect.width() / 32.0;
    let at = |x: f32, y: f32| rect.min + vec2(x * k, y * k);
    let st = Stroke::new((2.0 * k).max(1.2), moss);
    p.add(Shape::closed_line(
        vec![at(8.5, 6.5), at(18.5, 6.5), at(23.5, 11.5), at(23.5, 25.5), at(8.5, 25.5)],
        st,
    ));
    p.add(Shape::line(
        vec![at(18.5, 6.5), at(18.5, 11.5), at(23.5, 11.5)],
        Stroke::new((1.6 * k).max(1.0), moss.gamma_multiply(0.5)),
    ));
    p.line_segment([at(12.0, 15.5), at(19.0, 15.5)], st);
    p.line_segment([at(12.0, 20.0), at(15.5, 20.0)], Stroke::new(st.width, moss.gamma_multiply(0.55)));
    p.circle_filled(at(19.0, 20.0), 2.0 * k, moss);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Secondary,
    Ghost,
}

/// Button with an optional icon before the text.
pub fn button(ui: &mut Ui, t: &Theme, label: &str, kind: Btn, ic: Option<Icon>) -> Response {
    let p = ui.painter().clone();
    let ts = text_size(&p, label, W::SemiBold, 12.0);
    let iw = if ic.is_some() { 20.0 } else { 0.0 };
    let w = 24.0 + iw + ts.x;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 29.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let (fill, stroke, tc) = match kind {
        Btn::Secondary => (
            t.surface.lerp_to_gamma(t.overlay, hover),
            Stroke::NONE,
            t.subtle.lerp_to_gamma(t.text, hover),
        ),
        Btn::Ghost => (t.hl_low.gamma_multiply(hover), Stroke::NONE, t.subtle.lerp_to_gamma(t.text, hover)),
    };
    p.rect(rect, CornerRadius::same(8), fill, stroke, StrokeKind::Inside);
    let mut x = rect.min.x + 12.0;
    if let Some(ic) = ic {
        icon(&p, pos2(x + 7.0, rect.center().y), ic, 14.0, tc);
        x += iw;
    }
    text(&p, pos2(x, rect.center().y), Align2::LEFT_CENTER, label, W::SemiBold, 12.0, tc);
    resp
}

/// Square icon button with a hover fill. `on` tints it iris, `alert` tints it love.
pub fn icon_button(ui: &mut Ui, t: &Theme, id: Id, rect: Rect, ic: Icon, on: bool, alert: bool) -> Response {
    let resp = ui.interact(rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let p = ui.painter();
    let fill = if alert {
        Theme::tint(t.love, 0.16 + 0.08 * hover)
    } else if on {
        Theme::tint(t.iris, 0.16 + 0.08 * hover)
    } else {
        t.surface.lerp_to_gamma(t.overlay, hover)
    };
    p.rect_filled(rect, CornerRadius::same(8), fill);
    let c = if alert {
        t.readable(t.love, t.surface)
    } else if on {
        t.iris
    } else {
        t.subtle.lerp_to_gamma(t.text, hover)
    };
    icon(p, rect.center(), ic, 15.0, c);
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
