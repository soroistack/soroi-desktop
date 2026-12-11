//! Marks on the picture. All positions are in picture pixels, so zoom never changes them.

use eframe::egui::{Color32, Pos2, Rect, Vec2, vec2};

/// Geist's hhea metrics, in em. egui and resvg both place lines with them.
pub const ASCENT: f32 = 1.005;
pub const LINE: f32 = 1.3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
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
}

/// Small, medium and large.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    S,
    M,
    L,
}

impl Size {
    fn pick(self, v: [f32; 3]) -> f32 {
        match self {
            Size::S => v[0],
            Size::M => v[1],
            Size::L => v[2],
        }
    }

    pub fn stroke(self) -> f32 {
        self.pick([3.0, 4.5, 7.0])
    }

    pub fn font(self) -> f32 {
        self.pick([15.0, 20.0, 30.0])
    }

    /// Radius of a numbered step.
    pub fn step(self) -> f32 {
        self.pick([11.0, 14.0, 19.0])
    }

    pub fn block(self) -> f32 {
        self.pick([8.0, 14.0, 22.0])
    }

    /// How strongly a highlight lightens or darkens, as the alpha of white or black.
    pub fn shade(self, dark: bool) -> f32 {
        if dark {
            self.pick([0.16, 0.26, 0.4])
        } else {
            self.pick([0.1, 0.18, 0.28])
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Arrow {
        from: Pos2,
        to: Pos2,
    },
    Box(Rect),
    Ellipse(Rect),
    Pen(Vec<Pos2>),
    /// A translucent band over text, like a highlighter pen.
    Marker(Rect),
    /// An area made lighter or darker, so it stands out without a frame.
    Highlight {
        rect: Rect,
        dark: bool,
    },
    Text {
        at: Pos2,
        text: String,
    },
    Step {
        at: Pos2,
        n: u32,
    },
    Pixelate(Rect),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub shape: Shape,
    pub color: Color32,
    pub size: Size,
}

/// Geometry of a text label: its box and the top left of each line.
pub struct Label {
    pub rect: Rect,
    pub lines: Vec<(Pos2, String)>,
    pub font: f32,
    pub radius: f32,
}

pub fn label(at: Pos2, text: &str, size: Size, measure: &dyn Fn(&str, f32) -> f32) -> Label {
    let font = size.font();
    let pad = vec2(font * 0.5, font * 0.24);
    let line_h = font * LINE;
    let rows: Vec<&str> = if text.is_empty() {
        vec![""]
    } else {
        text.split('\n').collect()
    };
    let w = rows
        .iter()
        .map(|r| measure(r, font))
        .fold(font * 0.3, f32::max);
    let rect = Rect::from_min_size(at, vec2(w, line_h * rows.len() as f32) + pad * 2.0);
    let lines = rows
        .iter()
        .enumerate()
        .map(|(i, r)| (at + pad + vec2(0.0, line_h * i as f32), r.to_string()))
        .collect();
    Label {
        rect,
        lines,
        font,
        radius: font * 0.32,
    }
}

/// Text that reads on `bg`: white on dark colors, near black on light ones.
pub fn on_color(bg: Color32) -> Color32 {
    let l = 0.2126 * bg.r() as f32 + 0.7152 * bg.g() as f32 + 0.0722 * bg.b() as f32;
    if l > 150.0 {
        Color32::from_rgb(20, 20, 24)
    } else {
        Color32::WHITE
    }
}

fn seg_dist(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_sq().max(0.0001)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

fn poly_dist(p: Pos2, pts: &[Pos2]) -> f32 {
    match pts {
        [] => f32::INFINITY,
        [one] => p.distance(*one),
        _ => pts
            .windows(2)
            .map(|w| seg_dist(p, w[0], w[1]))
            .fold(f32::INFINITY, f32::min),
    }
}

impl Mark {
    pub fn width(&self) -> f32 {
        self.size.stroke()
    }

    /// True when `p` touches the mark. `slack` is the extra reach in picture pixels.
    pub fn hit(&self, p: Pos2, slack: f32, measure: &dyn Fn(&str, f32) -> f32) -> bool {
        let reach = self.width() / 2.0 + slack;
        match &self.shape {
            Shape::Arrow { from, to } => seg_dist(p, *from, *to) <= reach,
            Shape::Box(r) => {
                let c = [
                    r.left_top(),
                    r.right_top(),
                    r.right_bottom(),
                    r.left_bottom(),
                    r.left_top(),
                ];
                poly_dist(p, &c) <= reach
            }
            Shape::Ellipse(r) => {
                let c = r.center();
                let (rx, ry) = (r.width() / 2.0 + reach, r.height() / 2.0 + reach);
                let (ix, iy) = (
                    (r.width() / 2.0 - reach).max(0.1),
                    (r.height() / 2.0 - reach).max(0.1),
                );
                let d = |a: f32, b: f32| ((p.x - c.x) / a).powi(2) + ((p.y - c.y) / b).powi(2);
                d(rx, ry) <= 1.0 && d(ix, iy) >= 1.0
            }
            Shape::Pen(pts) => poly_dist(p, pts) <= reach,
            Shape::Marker(r) | Shape::Highlight { rect: r, .. } => r.expand(slack).contains(p),
            Shape::Text { at, text } => label(*at, text, self.size, measure)
                .rect
                .expand(slack)
                .contains(p),
            Shape::Step { at, .. } => at.distance(p) <= self.size.step() + slack,
            Shape::Pixelate(r) => r.expand(slack).contains(p),
        }
    }

    pub fn translate(&mut self, d: Vec2) {
        match &mut self.shape {
            Shape::Arrow { from, to } => {
                *from += d;
                *to += d;
            }
            Shape::Box(r)
            | Shape::Ellipse(r)
            | Shape::Pixelate(r)
            | Shape::Marker(r)
            | Shape::Highlight { rect: r, .. } => *r = r.translate(d),
            Shape::Pen(pts) => pts.iter_mut().for_each(|p| *p += d),
            Shape::Text { at, .. } | Shape::Step { at, .. } => *at += d,
        }
    }

    /// The area of a mark drawn as a rectangle: box, ellipse, marker, highlight or pixelation.
    pub fn area_mut(&mut self) -> Option<&mut Rect> {
        match &mut self.shape {
            Shape::Box(r)
            | Shape::Ellipse(r)
            | Shape::Pixelate(r)
            | Shape::Marker(r)
            | Shape::Highlight { rect: r, .. } => Some(r),
            _ => None,
        }
    }

    /// Too small to keep, like a click with the box tool.
    pub fn is_empty(&self) -> bool {
        match &self.shape {
            Shape::Arrow { from, to } => from.distance(*to) < 4.0,
            Shape::Box(r)
            | Shape::Ellipse(r)
            | Shape::Pixelate(r)
            | Shape::Marker(r)
            | Shape::Highlight { rect: r, .. } => r.width() < 3.0 || r.height() < 3.0,
            Shape::Pen(pts) => pts.len() < 2,
            Shape::Text { text, .. } => text.trim().is_empty(),
            Shape::Step { .. } => false,
        }
    }
}

/// Snaps a drag to 45 degree steps, for straight arrows with Shift.
pub fn snap_angle(from: Pos2, to: Pos2) -> Pos2 {
    let d = to - from;
    let step = std::f32::consts::FRAC_PI_4;
    let a = (d.y.atan2(d.x) / step).round() * step;
    from + vec2(a.cos(), a.sin()) * d.length()
}

/// The square that a drag spans, for squares and circles with Shift.
pub fn square(from: Pos2, to: Pos2) -> Rect {
    let d = to - from;
    let side = d.x.abs().max(d.y.abs());
    Rect::from_two_pos(from, from + vec2(side * d.x.signum(), side * d.y.signum()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::pos2;

    fn measure(s: &str, font: f32) -> f32 {
        s.len() as f32 * font * 0.5
    }

    fn mark(shape: Shape) -> Mark {
        Mark {
            shape,
            color: Color32::RED,
            size: Size::M,
        }
    }

    #[test]
    fn hits_lines_and_misses_far_points() {
        let a = mark(Shape::Arrow {
            from: pos2(0.0, 0.0),
            to: pos2(100.0, 0.0),
        });
        assert!(a.hit(pos2(50.0, 4.0), 2.0, &measure));
        assert!(!a.hit(pos2(50.0, 20.0), 2.0, &measure));
        let b = mark(Shape::Box(Rect::from_min_max(
            pos2(0.0, 0.0),
            pos2(100.0, 100.0),
        )));
        assert!(b.hit(pos2(100.0, 50.0), 2.0, &measure));
        assert!(!b.hit(pos2(50.0, 50.0), 2.0, &measure), "a box is hollow");
        let e = mark(Shape::Ellipse(Rect::from_min_max(
            pos2(0.0, 0.0),
            pos2(100.0, 50.0),
        )));
        assert!(e.hit(pos2(100.0, 25.0), 3.0, &measure));
        assert!(!e.hit(pos2(50.0, 25.0), 3.0, &measure));
    }

    #[test]
    fn label_grows_with_lines() {
        let one = label(pos2(0.0, 0.0), "hi", Size::M, &measure);
        let two = label(pos2(0.0, 0.0), "hi\nthere", Size::M, &measure);
        assert!(two.rect.height() > one.rect.height());
        assert!(two.rect.width() > one.rect.width());
        assert_eq!(two.lines.len(), 2);
    }

    #[test]
    fn snapping() {
        let p = snap_angle(pos2(0.0, 0.0), pos2(100.0, 8.0));
        assert!(p.y.abs() < 0.01);
        let r = square(pos2(0.0, 0.0), pos2(-30.0, 10.0));
        assert_eq!(r.size(), vec2(30.0, 30.0));
    }

    #[test]
    fn readable_label_text() {
        assert_eq!(
            on_color(Color32::from_rgb(250, 220, 60)),
            Color32::from_rgb(20, 20, 24)
        );
        assert_eq!(on_color(Color32::from_rgb(220, 40, 60)), Color32::WHITE);
    }
}
