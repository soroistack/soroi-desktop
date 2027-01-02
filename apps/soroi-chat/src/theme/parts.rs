//! Small painted parts the views share. Ported from Notes, so the apps look alike. No icon font.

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
    Search,
    Plus,
    Link,
    Trash,
    External,
    SignOut,
    Page,
    Gear,
    Bell,
    Left,
    Right,
    Down,
    X,
    Hash,
    Send,
    Smile,
    Clip,
    Pencil,
    Reply,
    Copy,
    Download,
    At,
    Code,
    Block,
    Quote,
    Bullets,
    Numbers,
    Menu,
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
        Icon::Hash => {
            line(&[(6.5, 2.5), (5.0, 13.5)]);
            line(&[(11.0, 2.5), (9.5, 13.5)]);
            line(&[(2.75, 5.75), (13.5, 5.75)]);
            line(&[(2.5, 10.25), (13.25, 10.25)]);
        }
        Icon::Send => {
            line(&[(2.5, 2.75), (13.75, 8.0), (2.5, 13.25), (4.25, 8.0), (2.5, 2.75)]);
            line(&[(4.25, 8.0), (8.5, 8.0)]);
        }
        Icon::Smile => {
            p.circle_stroke(center, 5.75 * k, st);
            p.circle_filled(pt(6.0, 6.75), 0.95 * k, c);
            p.circle_filled(pt(10.0, 6.75), 0.95 * k, c);
            p.add(Shape::line(arc(pt(8.0, 8.25), 2.75 * k, PI * 0.15, PI * 0.85), st));
        }
        Icon::Clip => {
            line(&[
                (12.75, 7.5),
                (7.75, 12.5),
                (5.75, 13.25),
                (3.9, 12.4),
                (3.0, 10.5),
                (3.75, 8.5),
                (8.9, 3.35),
                (10.4, 2.8),
                (11.9, 3.5),
                (12.3, 5.0),
                (11.75, 6.4),
                (6.9, 11.2),
            ]);
        }
        Icon::Pencil => {
            line(&[(3.0, 13.0), (3.6, 10.2), (10.75, 3.0), (13.0, 5.25), (5.8, 12.4), (3.0, 13.0)]);
            line(&[(9.25, 4.5), (11.5, 6.75)]);
        }
        Icon::Reply => {
            line(&[(6.0, 3.5), (2.75, 6.75), (6.0, 10.0)]);
            line(&[(2.75, 6.75), (10.25, 6.75), (12.4, 7.8), (13.25, 10.0), (13.25, 12.75)]);
        }
        Icon::Copy => {
            rect(5.5, 5.5, 13.5, 13.5, 1.5);
            line(&[(10.5, 5.0), (10.5, 2.5), (2.5, 2.5), (2.5, 10.5), (5.0, 10.5)]);
        }
        Icon::Download => {
            line(&[(8.0, 2.5), (8.0, 10.0)]);
            line(&[(4.75, 7.0), (8.0, 10.25), (11.25, 7.0)]);
            line(&[(2.75, 13.25), (13.25, 13.25)]);
        }
        Icon::At => {
            p.circle_stroke(center, 2.4 * k, st);
            line(&[(10.4, 5.6), (10.4, 9.2), (11.4, 10.4), (12.8, 9.9), (13.6, 8.0)]);
            p.add(Shape::line(arc(center, 5.7 * k, PI * 0.3, PI * 2.0), st));
        }
        Icon::Code => {
            line(&[(5.25, 4.25), (1.75, 8.0), (5.25, 11.75)]);
            line(&[(10.75, 4.25), (14.25, 8.0), (10.75, 11.75)]);
        }
        Icon::Block => {
            rect(2.0, 2.75, 14.0, 13.25, 2.0);
            line(&[(6.0, 6.0), (4.25, 8.0), (6.0, 10.0)]);
            line(&[(10.0, 6.0), (11.75, 8.0), (10.0, 10.0)]);
        }
        Icon::Quote => {
            line(&[(3.0, 3.25), (3.0, 12.75)]);
            line(&[(6.25, 5.0), (13.25, 5.0)]);
            line(&[(6.25, 8.0), (13.25, 8.0)]);
            line(&[(6.25, 11.0), (10.5, 11.0)]);
        }
        Icon::Bullets | Icon::Numbers => {
            for y in [4.25, 8.0, 11.75] {
                line(&[(6.25, y), (13.5, y)]);
                if ic == Icon::Bullets {
                    p.circle_filled(pt(3.25, y), 1.0 * k, c);
                }
            }
            if ic == Icon::Numbers {
                line(&[(2.6, 3.4), (3.5, 2.75), (3.5, 6.0)]);
                line(&[(2.4, 10.1), (4.2, 10.1), (2.4, 12.9), (4.3, 12.9)]);
            }
        }
        Icon::Down => line(&[(4.5, 6.5), (8.0, 10.0), (11.5, 6.5)]),
        Icon::Menu => {
            rect(2.0, 3.0, 14.0, 13.0, 2.0);
            line(&[(6.25, 3.0), (6.25, 13.0)]);
        }
        Icon::Page => {
            line(&[(3.5, 1.75), (9.5, 1.75), (12.5, 4.75), (12.5, 14.25), (3.5, 14.25), (3.5, 1.75)]);
            line(&[(6.0, 8.0), (10.0, 8.0)]);
            line(&[(6.0, 11.0), (8.5, 11.0)]);
        }
    }
}

/// The Soroi Chat mark, like the web logo: a filled bubble in front of an outlined one on a dark tile.
pub fn brand(p: &Painter, rect: Rect) {
    let tile = Color32::from_rgb(0x16, 0x1b, 0x2b);
    let sky = Color32::from_rgb(0x8f, 0xb2, 0xf5);
    let k = rect.width() / 32.0;
    let at = |x: f32, y: f32| rect.min + vec2(x * k, y * k);
    let round = |r: f32| CornerRadius::same((r * k).round() as u8);
    p.rect_filled(rect, round(7.0), tile);
    p.rect_filled(Rect::from_min_max(at(7.0, 7.0), at(22.0, 18.0)), round(2.5), sky);
    p.add(Shape::convex_polygon(
        vec![at(9.0, 17.0), at(14.0, 17.0), at(9.0, 21.5)],
        sky,
        Stroke::NONE,
    ));
    let back = vec![
        at(24.5, 12.5),
        at(26.4, 13.1),
        at(27.0, 14.5),
        at(27.0, 20.5),
        at(26.4, 21.9),
        at(25.0, 22.5),
        at(24.5, 22.5),
        at(24.5, 25.5),
        at(21.0, 22.5),
        at(16.0, 22.5),
        at(14.6, 21.9),
        at(14.0, 20.5),
    ];
    p.add(Shape::line(back, Stroke::new((2.0 * k).max(1.2), sky.gamma_multiply(0.6))));
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Secondary,
    Ghost,
    /// For what cannot be undone.
    Danger,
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
            t.overlay.lerp_to_gamma(t.hl_med, hover),
            Stroke::NONE,
            t.subtle.lerp_to_gamma(t.text, hover),
        ),
        Btn::Danger => {
            let fill = t.love.lerp_to_gamma(t.text, 0.12 * hover);
            (fill, Stroke::NONE, t.on_accent(fill))
        }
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

/// An icon button without a fill of its own, for toolbars.
pub fn quiet_icon(ui: &mut Ui, t: &Theme, id: Id, rect: Rect, ic: Icon) -> Response {
    let resp = ui.interact(rect, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(7), t.hl_med.gamma_multiply(hover));
    icon(ui.painter(), rect.center(), ic, 15.0, t.subtle.lerp_to_gamma(t.text, hover));
    resp
}

/// The color of a person, from the name of their color on the web.
pub fn person_color(t: &Theme, name: &str) -> Color32 {
    let mix = |a: Color32, b: Color32| a.lerp_to_gamma(b, 0.5);
    match name {
        "rose" => t.rose,
        "orange" => mix(t.rose, t.gold),
        "amber" => t.gold,
        "lime" => mix(t.gold, t.pine),
        "green" => t.pine,
        "teal" => mix(t.pine, t.foam),
        "sky" => t.foam,
        "indigo" => mix(t.foam, t.iris),
        "pink" => t.love,
        _ => t.iris,
    }
}

/// The first letters of a name on a soft tile in the person's color.
pub fn avatar(p: &Painter, t: &Theme, rect: Rect, name: &str, color: Color32) {
    let size = rect.width();
    p.rect_filled(rect, CornerRadius::same((size * 0.28) as u8), t.surface.lerp_to_gamma(color, 0.24));
    let words: Vec<&str> = name.split_whitespace().collect();
    let first = |w: Option<&&str>| {
        w.and_then(|w| w.chars().next())
            .map_or(String::new(), |c| c.to_uppercase().to_string())
    };
    let initials = if words.len() > 1 && size >= 24.0 {
        first(words.first()) + &first(words.last())
    } else {
        first(words.first())
    };
    let ink = t.readable(color.lerp_to_gamma(t.text, 0.3), t.surface.lerp_to_gamma(color, 0.24));
    text(
        p,
        rect.center(),
        Align2::CENTER_CENTER,
        &initials,
        W::SemiBold,
        size * 0.36 + 1.0,
        ink,
    );
}
