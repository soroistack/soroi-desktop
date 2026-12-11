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
    /// A filled simple polygon, convex or not. The screen draws it from `triangulate`.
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

/// The soft shadow under marks: a few black layers, each a little wider, lower and fainter.
/// Grow and drop are in steps of the mark's lift, alpha of black.
const SHADOW_LAYERS: [(f32, f32, u8); 3] = [(0.0, 1.0, 30), (1.0, 1.6, 18), (2.0, 2.2, 10)];

/// The arrow outline, like the arrows of common screenshot apps: a shaft that widens from a
/// thin round tail into a wide head with swept-back barbs, all corners rounded.
pub fn arrow(from: Pos2, to: Pos2, width: f32) -> Vec<Pos2> {
    let d = to - from;
    let len = d.length().max(0.001);
    let dir = d / len;
    let n = vec2(-dir.y, dir.x);
    let head = (width * 4.2 + 10.0).min(len * 0.55);
    let half = head * 0.52;
    let back = to - dir * head;
    let notch = back + dir * head * 0.3;
    let neck = half * 0.36;
    let tail = (width * 0.3).min(neck);
    // Rounding cuts the tip short. Push the corner out so the round tip still ends at `to`.
    let tip_r = width * 0.4;
    let tip = to + dir * (tip_r / (half / head).atan().sin() - tip_r);
    let corners = [
        (notch + n * neck, neck * 0.5),
        (back + n * half, width * 0.55),
        (tip, tip_r),
        (back - n * half, width * 0.55),
        (notch - n * neck, neck * 0.5),
    ];
    let pts: Vec<Pos2> = corners.iter().map(|c| c.0).collect();
    let mut out = vec![from + n * tail];
    for (i, (_, r)) in corners.iter().enumerate() {
        let prev = if i == 0 { from + n * tail } else { pts[i - 1] };
        let next = pts.get(i + 1).copied().unwrap_or(from - n * tail);
        out.extend(fillet(prev, pts[i], next, *r));
    }
    out.push(from - n * tail);
    let steps = 6;
    out.extend((1..steps).map(|i| {
        let a = std::f32::consts::PI * i as f32 / steps as f32;
        from - n * (a.cos() * tail) - dir * (a.sin() * tail)
    }));
    out
}

/// The corner at `b` between `a` and `c`, rounded with radius `r` as a few points on an arc.
fn fillet(a: Pos2, b: Pos2, c: Pos2, r: f32) -> Vec<Pos2> {
    let (u, v) = ((a - b).normalized(), (c - b).normalized());
    let angle = u.dot(v).clamp(-1.0, 1.0).acos();
    if r <= 0.0 || angle < 0.01 || angle > std::f32::consts::PI - 0.01 {
        return vec![b];
    }
    // How far the arc starts from the corner, kept within half of each side.
    let t = (r / (angle / 2.0).tan())
        .min(a.distance(b) * 0.45)
        .min(c.distance(b) * 0.45);
    let r = t * (angle / 2.0).tan();
    let center = b + (u + v).normalized() * (r / (angle / 2.0).sin());
    let (p1, p2) = (b + u * t, b + v * t);
    let (a1, a2) = ((p1 - center).angle(), (p2 - center).angle());
    let mut sweep = a2 - a1;
    if sweep > std::f32::consts::PI {
        sweep -= std::f32::consts::TAU;
    } else if sweep < -std::f32::consts::PI {
        sweep += std::f32::consts::TAU;
    }
    let steps = 5;
    (0..=steps)
        .map(|i| {
            let a = a1 + sweep * i as f32 / steps as f32;
            center + vec2(a.cos(), a.sin()) * r
        })
        .collect()
}

/// Splits a simple polygon into triangles by ear clipping. Returns indices into `pts`.
pub fn triangulate(pts: &[Pos2]) -> Vec<[usize; 3]> {
    let cross = |a: Pos2, b: Pos2, c: Pos2| (b - a).x * (c - a).y - (b - a).y * (c - a).x;
    let inside = |p: Pos2, a: Pos2, b: Pos2, c: Pos2| {
        let (d1, d2, d3) = (cross(a, b, p), cross(b, c, p), cross(c, a, p));
        let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
        let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
        !(neg && pos)
    };
    let n = pts.len();
    let area: f32 = (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum();
    let ccw = area > 0.0;
    let mut idx: Vec<usize> = (0..n).collect();
    let mut out = Vec::new();
    while idx.len() > 3 {
        let m = idx.len();
        let ear = (0..m).find(|&i| {
            let (ia, ib, ic) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            let cr = cross(a, b, c);
            cr.abs() > 1e-6
                && (cr > 0.0) == ccw
                && !idx
                    .iter()
                    .any(|&j| j != ia && j != ib && j != ic && inside(pts[j], a, b, c))
        });
        let Some(i) = ear else { break };
        out.push([idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]]);
        idx.remove(i);
    }
    if idx.len() == 3 {
        out.push([idx[0], idx[1], idx[2]]);
    }
    out
}

/// The shapes for one mark, its shadow first.
pub fn of(m: &Mark, measure: &dyn Fn(&str, f32) -> f32) -> Vec<Prim> {
    let w = m.width();
    let c = m.color;
    let body = match &m.shape {
        Shape::Arrow { from, to } => vec![Prim::Fill {
            pts: arrow(*from, *to, w),
            color: c,
        }],
        Shape::Box(r) => vec![Prim::RectStroke {
            rect: *r,
            radius: w * 1.4 + 2.0,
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
        // No shadow: a marker sits on the text like ink.
        Shape::Marker(r) => {
            return vec![Prim::Rect {
                rect: *r,
                radius: 3.0,
                color: c.gamma_multiply(0.36),
            }];
        }
        Shape::Highlight { rect, dark } => {
            let a = (m.size.shade(*dark) * 255.0).round() as u8;
            let color = if *dark {
                Color32::from_black_alpha(a)
            } else {
                Color32::from_white_alpha(a)
            };
            return vec![Prim::Rect {
                rect: *rect,
                radius: 6.0,
                color,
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
            // A white ring keeps the number apart from busy or same-colored backgrounds.
            vec![
                Prim::Circle {
                    center: *at,
                    r: r + (r * 0.14).max(2.0),
                    color: Color32::WHITE,
                },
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
    // The shadow follows the outermost shape only: the step's ring, not the circle inside it.
    let outer = match &m.shape {
        Shape::Step { .. } => &body[..1],
        _ => &body[..],
    };
    let mut out: Vec<Prim> = SHADOW_LAYERS
        .iter()
        .flat_map(|&(grow, drop, a)| {
            outer
                .iter()
                .filter_map(move |p| shadow(p, grow * lift, drop * lift, a))
        })
        .collect();
    out.extend(body);
    out
}

/// One shadow layer of a shape: black with alpha `a`, `grow` wider on each side, `drop` lower.
/// Text casts none: its label box does.
fn shadow(p: &Prim, grow: f32, drop: f32, a: u8) -> Option<Prim> {
    let d = vec2(0.0, drop);
    let color = Color32::from_black_alpha(a);
    Some(match p {
        Prim::Line { pts, width, .. } => {
            // Square ends stand in for round caps. Round caps would overlap the line and
            // darken the translucent shadow where they meet.
            Prim::Line {
                pts: extend_ends(pts, width / 2.0 + grow)
                    .iter()
                    .map(|q| *q + d)
                    .collect(),
                width: width + grow * 2.0,
                color,
                round: false,
            }
        }
        Prim::Fill { pts, .. } => Prim::Fill {
            pts: pts.iter().map(|q| *q + d).collect(),
            color,
        },
        Prim::Rect { rect, radius, .. } => Prim::Rect {
            rect: rect.translate(d).expand(grow),
            radius: radius + grow,
            color,
        },
        Prim::RectStroke {
            rect,
            radius,
            width,
            ..
        } => Prim::RectStroke {
            rect: rect.translate(d),
            radius: *radius,
            width: width + grow * 2.0,
            color,
        },
        Prim::Ellipse {
            center,
            radius,
            width,
            ..
        } => Prim::Ellipse {
            center: *center + d,
            radius: *radius,
            width: width + grow * 2.0,
            color,
        },
        Prim::Circle { center, r, .. } => Prim::Circle {
            center: *center + d,
            r: r + grow,
            color,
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
        assert!(matches!(&p[0], Prim::Rect { color, .. } if color.r() == 0 && color.a() < 255));
        assert_eq!(
            p.iter().filter(|x| matches!(x, Prim::Text { .. })).count(),
            1
        );
    }

    #[test]
    fn arrow_head_points_at_the_target() {
        let a = arrow(pos2(0.0, 0.0), pos2(100.0, 0.0), 4.5);
        let tip = a.iter().map(|p| p.x).fold(f32::MIN, f32::max);
        assert!(
            tip > 98.0 && tip <= 100.0,
            "the rounded tip ends at the target: {tip}"
        );
        let top = a.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        let bottom = a.iter().map(|p| p.y).fold(f32::MAX, f32::min);
        assert!((top + bottom).abs() < 0.01, "the head is symmetric");
        let near_tail = a
            .iter()
            .filter(|p| p.x < 5.0)
            .map(|p| p.y.abs())
            .fold(0.0, f32::max);
        assert!(near_tail < 2.0 && top > 10.0, "a thin tail and a wide head");
    }

    #[test]
    fn the_arrow_splits_into_triangles_that_cover_it() {
        let pts = arrow(pos2(10.0, 10.0), pos2(200.0, 120.0), 4.5);
        let tris = triangulate(&pts);
        assert_eq!(tris.len(), pts.len() - 2);
        let area =
            |a: Pos2, b: Pos2, c: Pos2| ((b - a).x * (c - a).y - (b - a).y * (c - a).x).abs() / 2.0;
        let sum: f32 = tris
            .iter()
            .map(|t| area(pts[t[0]], pts[t[1]], pts[t[2]]))
            .sum();
        let n = pts.len();
        let poly = (0..n)
            .map(|i| pts[i].x * pts[(i + 1) % n].y - pts[(i + 1) % n].x * pts[i].y)
            .sum::<f32>()
            .abs()
            / 2.0;
        assert!((sum - poly).abs() < 0.5, "triangles {sum}, polygon {poly}");
    }

    #[test]
    fn marker_and_highlight_cast_no_shadow() {
        let r = Rect::from_min_max(pos2(0.0, 0.0), pos2(50.0, 10.0));
        for shape in [
            Shape::Marker(r),
            Shape::Highlight {
                rect: r,
                dark: true,
            },
        ] {
            let m = Mark {
                shape,
                color: Color32::YELLOW,
                size: Size::M,
            };
            assert_eq!(of(&m, &measure).len(), 1);
        }
    }
}
