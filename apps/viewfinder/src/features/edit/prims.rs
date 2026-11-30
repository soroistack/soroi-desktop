//! Turns each mark into simple shapes. The screen (`paint.rs`) and the saved file (`render.rs`)
//! both draw these, so the two always match.

use eframe::egui::{Color32, Pos2, Rect, Vec2, pos2, vec2};

use super::marks::{self, Mark, Shape};
use crate::theme::W;

#[derive(Clone, Debug, PartialEq)]
pub enum Prim {
    /// An open line. `round` gives it round caps and joins.
    Line {
        pts: Vec<Pos2>,
        width: f32,
        color: Color32,
        round: bool,
    },
    /// A filled polygon. It must be convex, because egui fills only convex shapes.
    Fill { pts: Vec<Pos2>, color: Color32 },
    Rect {
        rect: Rect,
        radius: f32,
        color: Color32,
    },
    RectStroke {
        rect: Rect,
        radius: f32,
        width: f32,
        color: Color32,
    },
    Ellipse {
        center: Pos2,
        radius: Vec2,
        width: f32,
        color: Color32,
    },
    Circle {
        center: Pos2,
        r: f32,
        color: Color32,
    },
    /// One line of text. `at` is the top left of the line box, or its center when `centered`.
    Text {
        at: Pos2,
        text: String,
        size: f32,
        weight: W,
        color: Color32,
        centered: bool,
    },
}

/// The drop shadow under marks: soft black, a little below.
pub const SHADOW: Color32 = Color32::from_black_alpha(64);

/// The arrow: shaft end, tip, left corner, notch and right corner of the head.
pub struct ArrowGeo {
    pub shaft_end: Pos2,
    pub tip: Pos2,
    pub left: Pos2,
    pub notch: Pos2,
    pub right: Pos2,
}

pub fn arrow(from: Pos2, to: Pos2, width: f32) -> ArrowGeo {
    let d = to - from;
    let len = d.length().max(0.001);
    let dir = d / len;
    let head = (width * 3.4 + 9.0).min(len * 0.55);
    let side = vec2(-dir.y, dir.x) * head * 0.52;
    let back = to - dir * head;
    // A shallow notch in the back of the head reads as a drawn arrow, not a triangle.
    let notch = back + dir * head * 0.26;
    ArrowGeo {
        shaft_end: notch,
        tip: to,
        left: back + side,
        notch,
        right: back - side,
    }
}

/// The shapes for one mark, its shadow first.
pub fn of(m: &Mark, measure: &dyn Fn(&str, f32) -> f32) -> Vec<Prim> {
    let w = m.width();
    let c = m.color;
    let body = match &m.shape {
        Shape::Arrow { from, to } => {
            let a = arrow(*from, *to, w);
            vec![
                Prim::Line {
                    pts: vec![*from, a.shaft_end],
                    width: w,
                    color: c,
                    round: true,
                },
                // Two halves, because the notched head is not convex.
                Prim::Fill {
                    pts: vec![a.tip, a.left, a.notch],
                    color: c,
                },
                Prim::Fill {
                    pts: vec![a.tip, a.notch, a.right],
                    color: c,
                },
            ]
        }
        Shape::Box(r) => vec![Prim::RectStroke {
            rect: *r,
            radius: w * 0.9,
            width: w,
            color: c,
        }],
        Shape::Ellipse(r) => vec![Prim::Ellipse {
            center: r.center(),
            radius: r.size() / 2.0,
            width: w,
            color: c,
        }],
        Shape::Pen(pts) => vec![Prim::Line {
            pts: pts.clone(),
            width: w,
            color: c,
            round: true,
        }],
        // No shadow: a highlight sits on the text like ink.
        Shape::Highlight(r) => {
            return vec![Prim::Rect {
                rect: *r,
                radius: 3.0,
                color: c.gamma_multiply(0.36),
            }];
        }
        Shape::Text { at, text } => {
            let l = marks::label(*at, text, m.size, measure);
            let fg = marks::on_color(c);
            let mut v = vec![Prim::Rect {
                rect: l.rect,
                radius: l.radius,
                color: c,
            }];
            v.extend(l.lines.into_iter().map(|(top, line)| Prim::Text {
                at: top,
                text: line,
                size: l.font,
                weight: W::SemiBold,
                color: fg,
                centered: false,
            }));
            v
        }
        Shape::Step { at, n } => {
            let r = m.size.step();
            vec![
                Prim::Circle {
                    center: *at,
                    r,
                    color: c,
                },
                Prim::Text {
                    at: *at,
                    text: n.to_string(),
                    size: r * 1.05,
                    weight: W::Bold,
                    color: marks::on_color(c),
                    centered: true,
                },
            ]
        }
        Shape::Pixelate(_) => return Vec::new(),
    };
    let lift = (w * 0.3).max(1.2);
    let mut out: Vec<Prim> = body.iter().filter_map(|p| shadow(p, lift)).collect();
    if let Shape::Arrow { from, to } = &m.shape {
        let a = arrow(*from, *to, w);
        let d = vec2(0.0, lift);
        out.push(Prim::Fill {
            pts: vec![a.tip + d, a.left + d, a.right + d],
            color: SHADOW,
        });
    }
    out.extend(body);
    out
}

/// The same shape in shadow color, moved down. Text casts none: its label box does.
fn shadow(p: &Prim, lift: f32) -> Option<Prim> {
    let d = vec2(0.0, lift);
    Some(match p {
        Prim::Line { pts, width, .. } => {
            // Square ends stand in for round caps. Round caps would overlap the line and
            // darken the translucent shadow where they meet.
            Prim::Line {
                pts: extend_ends(pts, width / 2.0)
                    .iter()
                    .map(|q| *q + d)
                    .collect(),
                width: *width,
                color: SHADOW,
                round: false,
            }
        }
        // Arrow heads get one shadow triangle in `of`. Two halves would darken their seam.
        Prim::Fill { .. } => return None,
        Prim::Rect { rect, radius, .. } => Prim::Rect {
            rect: rect.translate(d),
            radius: *radius,
            color: SHADOW,
        },
        Prim::RectStroke {
            rect,
            radius,
            width,
            ..
        } => Prim::RectStroke {
            rect: rect.translate(d),
            radius: *radius,
            width: *width,
            color: SHADOW,
        },
        Prim::Ellipse {
            center,
            radius,
            width,
            ..
        } => Prim::Ellipse {
            center: *center + d,
            radius: *radius,
            width: *width,
            color: SHADOW,
        },
        Prim::Circle { center, r, .. } => Prim::Circle {
            center: *center + d,
            r: *r,
            color: SHADOW,
        },
        Prim::Text { .. } => return None,
    })
}

fn extend_ends(pts: &[Pos2], by: f32) -> Vec<Pos2> {
    let mut v = pts.to_vec();
    if v.len() >= 2 {
        let n = v.len();
        let start = (v[0] - v[1]).normalized() * by;
        let end = (v[n - 1] - v[n - 2]).normalized() * by;
        v[0] += start;
        v[n - 1] += end;
    } else if let Some(p) = v.first().copied() {
        v = vec![p - vec2(by, 0.0), p + vec2(by, 0.0)];
    }
    v
}

/// The area a mark covers, for the selection frame.
pub fn bounds(prims: &[Prim]) -> Rect {
    let mut r = Rect::NOTHING;
    for p in prims {
        match p {
            Prim::Line { pts, width, .. } => {
                pts.iter()
                    .for_each(|q| r = r.union(Rect::from_center_size(*q, Vec2::splat(*width))));
            }
            Prim::Fill { pts, .. } => pts.iter().for_each(|q| r.extend_with(*q)),
            Prim::Rect { rect, .. } => r = r.union(*rect),
            Prim::RectStroke { rect, width, .. } => r = r.union(rect.expand(width / 2.0)),
            Prim::Ellipse {
                center,
                radius,
                width,
                ..
            } => {
                r = r.union(Rect::from_center_size(
                    *center,
                    *radius * 2.0 + Vec2::splat(*width),
                ))
            }
            Prim::Circle { center, r: rad, .. } => {
                r = r.union(Rect::from_center_size(*center, Vec2::splat(rad * 2.0)))
            }
            Prim::Text { at, .. } => r.extend_with(*at),
        }
    }
    if r.is_positive() {
        r
    } else {
        Rect::from_center_size(pos2(r.min.x, r.min.y), Vec2::splat(2.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::features::edit::marks::Size;

    fn measure(s: &str, font: f32) -> f32 {
        s.len() as f32 * font * 0.5
    }

    #[test]
    fn shadows_come_first_and_text_has_none() {
        let m = Mark {
            shape: Shape::Text {
                at: pos2(0.0, 0.0),
                text: "hi".into(),
            },
            color: Color32::RED,
            size: Size::M,
        };
        let p = of(&m, &measure);
        assert!(matches!(&p[0], Prim::Rect { color, .. } if *color == SHADOW));
        assert_eq!(
            p.iter().filter(|x| matches!(x, Prim::Text { .. })).count(),
            1
        );
    }

    #[test]
    fn arrow_head_points_at_the_target() {
        let a = arrow(pos2(0.0, 0.0), pos2(100.0, 0.0), 4.5);
        assert_eq!(a.tip, pos2(100.0, 0.0));
        assert!(
            a.notch.x > a.left.x && a.notch.x < a.tip.x,
            "the notch sits inside the head"
        );
        assert!((a.left.y + a.right.y).abs() < 0.001);
    }

    #[test]
    fn highlight_casts_no_shadow() {
        let m = Mark {
            shape: Shape::Highlight(Rect::from_min_max(pos2(0.0, 0.0), pos2(50.0, 10.0))),
            color: Color32::YELLOW,
            size: Size::M,
        };
        assert_eq!(of(&m, &measure).len(), 1);
    }
}
