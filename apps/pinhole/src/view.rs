//! Zoom, pan and rotation of the shown image. Zoom counts screen pixels per image pixel.

use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, TextureId, Vec2, pos2, vec2};

pub const MAX_ZOOM: f32 = 32.0;
const MIN_ZOOM: f32 = 0.02;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct View {
    /// None fits the image in the window.
    pub zoom: Option<f32>,
    /// Offset of the image center from the area center, in points.
    pub pan: Vec2,
    /// Quarter turns clockwise.
    pub turns: u8,
}

/// The window area, the image size in pixels and the screen scale.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub area: Rect,
    pub image: Vec2,
    pub ppp: f32,
}

impl Frame {
    fn turned(&self, turns: u8) -> Vec2 {
        if turns % 2 == 1 {
            vec2(self.image.y, self.image.x)
        } else {
            self.image
        }
    }
}

impl View {
    /// The zoom that fits the image. Small images keep their real size.
    pub fn fit(&self, f: &Frame) -> f32 {
        let s = self.size_px(f);
        let w = f.area.width() * f.ppp / s.x.max(1.0);
        let h = f.area.height() * f.ppp / s.y.max(1.0);
        w.min(h).min(1.0)
    }

    pub fn zoom(&self, f: &Frame) -> f32 {
        self.zoom.unwrap_or_else(|| self.fit(f))
    }

    fn size_px(&self, f: &Frame) -> Vec2 {
        f.turned(self.turns)
    }

    /// Where the image lands on screen, after zoom, pan and turns.
    pub fn rect(&self, f: &Frame) -> Rect {
        let size = self.size_px(f) * self.zoom(f) / f.ppp;
        Rect::from_center_size(f.area.center() + self.pan, size)
    }

    /// Zooms by `factor` and keeps the image point under `anchor` in place.
    /// Zooming out past the fit goes back to the fit.
    pub fn zoom_by(&mut self, f: &Frame, factor: f32, anchor: Pos2) {
        let old = self.zoom(f);
        let new = (old * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        self.zoom_to(f, new, anchor, old);
    }

    pub fn set_zoom(&mut self, f: &Frame, zoom: f32, anchor: Pos2) {
        let old = self.zoom(f);
        self.zoom_to(f, zoom.clamp(MIN_ZOOM, MAX_ZOOM), anchor, old);
    }

    fn zoom_to(&mut self, f: &Frame, new: f32, anchor: Pos2, old: f32) {
        let fit = self.fit(f);
        if new <= fit && old > new {
            self.reset();
            return;
        }
        let c = f.area.center();
        self.pan = (anchor - c) - (anchor - c - self.pan) * (new / old);
        self.zoom = Some(new);
        self.clamp(f);
    }

    pub fn drag(&mut self, f: &Frame, delta: Vec2) {
        self.pan += delta;
        self.clamp(f);
    }

    /// Keeps the image edges outside the area, and centers an axis that fits.
    pub fn clamp(&mut self, f: &Frame) {
        let size = self.rect(f).size();
        let room = (size - f.area.size()) * 0.5;
        self.pan.x = if room.x <= 0.0 {
            0.0
        } else {
            self.pan.x.clamp(-room.x, room.x)
        };
        self.pan.y = if room.y <= 0.0 {
            0.0
        } else {
            self.pan.y.clamp(-room.y, room.y)
        };
    }

    pub fn reset(&mut self) {
        self.zoom = None;
        self.pan = Vec2::ZERO;
    }

    pub fn turn(&mut self, clockwise: bool) {
        self.turns = (self.turns + if clockwise { 1 } else { 3 }) % 4;
        self.reset();
    }

    /// True when the image is larger than the area, so dragging moves it.
    pub fn can_pan(&self, f: &Frame) -> bool {
        let s = self.rect(f).size();
        s.x > f.area.width() + 0.5 || s.y > f.area.height() + 0.5
    }
}

/// Paints the texture into `rect`, turned clockwise by `turns` quarter turns.
pub fn paint(p: &Painter, tex: TextureId, rect: Rect, turns: u8) {
    let corners = [
        rect.left_top(),
        rect.right_top(),
        rect.right_bottom(),
        rect.left_bottom(),
    ];
    let uv = [
        pos2(0.0, 0.0),
        pos2(1.0, 0.0),
        pos2(1.0, 1.0),
        pos2(0.0, 1.0),
    ];
    let mut mesh = Mesh::with_texture(tex);
    for (i, c) in corners.iter().enumerate() {
        mesh.vertices.push(eframe::egui::epaint::Vertex {
            pos: *c,
            uv: uv[(i + 4 - turns as usize % 4) % 4],
            color: Color32::WHITE,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    p.add(mesh);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame() -> Frame {
        Frame {
            area: Rect::from_min_size(Pos2::ZERO, vec2(800.0, 600.0)),
            image: vec2(4000.0, 3000.0),
            ppp: 1.0,
        }
    }

    #[test]
    fn fits_and_keeps_small_images_at_real_size() {
        let f = frame();
        let v = View::default();
        assert!((v.fit(&f) - 0.2).abs() < 1e-6);
        let small = Frame {
            image: vec2(100.0, 50.0),
            ..f
        };
        assert_eq!(v.fit(&small), 1.0);
        let hidpi = Frame { ppp: 2.0, ..small };
        assert_eq!(v.rect(&hidpi).size(), vec2(50.0, 25.0));
    }

    #[test]
    fn zoom_keeps_the_anchor_still() {
        let f = frame();
        let mut v = View::default();
        let anchor = pos2(600.0, 200.0);
        let before = v.rect(&f);
        let rel = (anchor - before.min) / before.size();
        v.zoom_by(&f, 2.0, anchor);
        let after = v.rect(&f);
        let rel2 = (anchor - after.min) / after.size();
        assert!((rel - rel2).length() < 1e-4);
    }

    #[test]
    fn zooming_out_past_fit_resets() {
        let f = frame();
        let mut v = View::default();
        v.zoom_by(&f, 3.0, pos2(100.0, 100.0));
        assert!(v.zoom.is_some());
        v.zoom_by(&f, 0.1, pos2(100.0, 100.0));
        assert_eq!(v, View::default());
    }

    #[test]
    fn turns_swap_the_size() {
        let f = frame();
        let mut v = View::default();
        v.turn(true);
        assert_eq!(v.turns, 1);
        assert!((v.fit(&f) - 0.15).abs() < 1e-6);
        assert_eq!(v.rect(&f).size(), vec2(450.0, 600.0));
        v.turn(false);
        v.turn(false);
        assert_eq!(v.turns, 3);
    }

    #[test]
    fn pan_is_clamped() {
        let f = frame();
        let mut v = View::default();
        v.drag(&f, vec2(500.0, 0.0));
        assert_eq!(v.pan, Vec2::ZERO);
        v.set_zoom(&f, 1.0, f.area.center());
        v.drag(&f, vec2(1e6, -1e6));
        assert_eq!(v.pan, vec2(1600.0, -1200.0));
    }
}
