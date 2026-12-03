//! Status icons drawn as paths on a 16 by 16 grid, so the bar needs no icon font.

use std::f32::consts::PI;

use tiny_skia::{Path, PathBuilder, Pixmap};

use super::paint::{Rgba, circle, fill, rounded, stroke};

/// Maps the 16-unit grid onto a box at (x, y) with side `size`.
#[derive(Clone, Copy)]
pub struct Grid {
    x: f32,
    y: f32,
    k: f32,
}

impl Grid {
    pub fn new(x: f32, y: f32, size: f32) -> Grid {
        Grid { x, y, k: size / 16.0 }
    }

    fn p(&self, u: f32, v: f32) -> (f32, f32) {
        (self.x + u * self.k, self.y + v * self.k)
    }

    fn w(&self, u: f32) -> f32 {
        u * self.k
    }

    fn path(&self, f: impl FnOnce(&mut Pen)) -> Option<Path> {
        let mut pen = Pen { g: *self, b: PathBuilder::new() };
        f(&mut pen);
        pen.b.finish()
    }
}

struct Pen {
    g: Grid,
    b: PathBuilder,
}

impl Pen {
    fn m(&mut self, u: f32, v: f32) {
        let (x, y) = self.g.p(u, v);
        self.b.move_to(x, y);
    }
    fn l(&mut self, u: f32, v: f32) {
        let (x, y) = self.g.p(u, v);
        self.b.line_to(x, y);
    }
    fn q(&mut self, cu: f32, cv: f32, u: f32, v: f32) {
        let (cx, cy) = self.g.p(cu, cv);
        let (x, y) = self.g.p(u, v);
        self.b.quad_to(cx, cy, x, y);
    }
    /// An arc around (cu, cv), from angle a0 to a1 in radians, as short line pieces.
    fn arc(&mut self, cu: f32, cv: f32, r: f32, a0: f32, a1: f32, start: bool) {
        let n = 16;
        for i in 0..=n {
            let a = a0 + (a1 - a0) * i as f32 / n as f32;
            let (u, v) = (cu + r * a.cos(), cv + r * a.sin());
            if i == 0 && start {
                self.m(u, v);
            } else {
                self.l(u, v);
            }
        }
    }
    fn close(&mut self) {
        self.b.close();
    }
}

fn line(pm: &mut Pixmap, g: Grid, w: f32, c: Rgba, f: impl FnOnce(&mut Pen)) {
    if let Some(p) = g.path(f) {
        stroke(pm, &p, g.w(w), c);
    }
}

fn slash(pm: &mut Pixmap, g: Grid, c: Rgba) {
    line(pm, g, 1.6, c, |p| {
        p.m(2.5, 2.5);
        p.l(13.5, 13.5);
    });
}

/// Three arcs and a dot. Arcs above the signal level are faint.
pub fn wifi(pm: &mut Pixmap, g: Grid, signal: Option<u8>, c: Rgba) {
    let (cu, cv) = (8.0, 13.0);
    let lit = match signal {
        None => 0,
        Some(s) if s >= 67 => 3,
        Some(s) if s >= 34 => 2,
        Some(_) => 1,
    };
    let (a0, a1) = (-PI * 0.78, -PI * 0.22);
    for (i, r) in [4.0, 7.5, 11.0].into_iter().enumerate() {
        let col = if i < lit { c } else { c.alpha(0.28) };
        line(pm, g, 1.6, col, |p| p.arc(cu, cv, r, a0, a1, true));
    }
    let (x, y) = g.p(cu, cv);
    circle(pm, x, y, g.w(1.2), if signal.is_some() { c } else { c.alpha(0.28) });
    if signal.is_none() {
        slash(pm, g, c);
    }
}

/// Three linked boxes, like a wired network.
pub fn ethernet(pm: &mut Pixmap, g: Grid, c: Rgba) {
    for (u, v) in [(5.5, 1.5), (1.0, 10.5), (10.0, 10.5)] {
        let (x, y) = g.p(u, v);
        if let Some(r) = rounded(x, y, g.w(5.0), g.w(4.0), g.w(1.0)) {
            stroke(pm, &r, g.w(1.4), c);
        }
    }
    line(pm, g, 1.4, c, |p| {
        p.m(8.0, 5.5);
        p.l(8.0, 8.0);
        p.m(3.5, 10.5);
        p.l(3.5, 8.0);
        p.l(12.5, 8.0);
        p.l(12.5, 10.5);
    });
}

/// A battery on its side, filled to the level. A bolt shows while it charges.
pub fn battery(pm: &mut Pixmap, g: Grid, percent: f32, charging: bool, c: Rgba, level: Rgba) {
    let (x, y) = g.p(0.2, 3.2);
    let (w, h) = (g.w(13.8), g.w(9.6));
    if let Some(body) = rounded(x, y, w, h, g.w(2.6)) {
        stroke(pm, &body, g.w(1.3), c);
    }
    let (cx, cy) = g.p(14.6, 6.2);
    if let Some(cap) = rounded(cx, cy, g.w(1.4), g.w(3.6), g.w(0.7)) {
        fill(pm, &cap, c);
    }
    let inner = g.w(2.0);
    let fw = (w - inner * 2.0) * (percent / 100.0).clamp(0.0, 1.0);
    if fw > 0.5
        && let Some(f) = rounded(x + inner, y + inner, fw.max(g.w(1.2)), h - inner * 2.0, g.w(0.8))
    {
        fill(pm, &f, level);
    }
    if charging && let Some(b) = g.path(bolt) {
        fill(pm, &b, c);
    }
}

fn bolt(p: &mut Pen) {
    p.m(8.4, 2.6);
    p.l(4.6, 8.6);
    p.l(7.4, 8.6);
    p.l(6.6, 13.4);
    p.l(10.4, 7.4);
    p.l(7.6, 7.4);
    p.close();
}

/// A sun whose rays grow with the brightness.
pub fn sun(pm: &mut Pixmap, g: Grid, percent: u32, c: Rgba) {
    let (x, y) = g.p(8.0, 8.0);
    if let Some(p) = PathBuilder::from_circle(x, y, g.w(2.6)) {
        stroke(pm, &p, g.w(1.4), c);
    }
    let fill_r = g.w(2.6) * (percent as f32 / 100.0).clamp(0.0, 1.0);
    if fill_r > 0.3 {
        circle(pm, x, y, fill_r, c);
    }
    // At full brightness the rays end 6.4 from the center, like the other icons' outer edge.
    let len = 1.0 + 0.9 * (percent as f32 / 100.0);
    for i in 0..8 {
        let a = i as f32 * PI / 4.0;
        line(pm, g, 1.4, c, |p| {
            p.m(8.0 + 4.5 * a.cos(), 8.0 + 4.5 * a.sin());
            p.l(8.0 + (4.5 + len) * a.cos(), 8.0 + (4.5 + len) * a.sin());
        });
    }
}

/// A bell, crossed out while notifications are paused.
pub fn bell(pm: &mut Pixmap, g: Grid, paused: bool, c: Rgba) {
    line(pm, g, 1.4, c, |p| {
        p.m(3.0, 11.5);
        p.l(13.0, 11.5);
        p.q(11.6, 10.2, 11.6, 8.0);
        p.l(11.6, 6.4);
        p.q(11.6, 2.4, 8.0, 2.4);
        p.q(4.4, 2.4, 4.4, 6.4);
        p.l(4.4, 8.0);
        p.q(4.4, 10.2, 3.0, 11.5);
        p.close();
        p.m(6.6, 13.6);
        p.q(8.0, 14.8, 9.4, 13.6);
    });
    if paused {
        slash(pm, g, c);
    }
}

/// A speaker with up to three waves. Muted shows a cross instead.
pub fn speaker(pm: &mut Pixmap, g: Grid, percent: u32, muted: bool, c: Rgba) {
    if let Some(body) = g.path(|p| {
        p.m(1.5, 6.0);
        p.l(4.0, 6.0);
        p.l(7.5, 3.0);
        p.l(7.5, 13.0);
        p.l(4.0, 10.0);
        p.l(1.5, 10.0);
        p.close();
    }) {
        fill(pm, &body, c);
    }
    if muted {
        line(pm, g, 1.5, c, |p| {
            p.m(10.0, 6.0);
            p.l(14.0, 10.0);
            p.m(14.0, 6.0);
            p.l(10.0, 10.0);
        });
        return;
    }
    let waves = match percent {
        0 => 0,
        1..=33 => 1,
        34..=66 => 2,
        _ => 3,
    };
    for (i, r) in [2.6, 4.8, 7.0].into_iter().enumerate() {
        let col = if i < waves { c } else { c.alpha(0.25) };
        line(pm, g, 1.4, col, |p| p.arc(7.5, 8.0, r, -PI * 0.3, PI * 0.3, true));
    }
}

/// A parcel, for package updates.
pub fn package(pm: &mut Pixmap, g: Grid, c: Rgba) {
    line(pm, g, 1.4, c, |p| {
        p.m(8.0, 1.8);
        p.l(14.0, 4.8);
        p.l(14.0, 11.2);
        p.l(8.0, 14.2);
        p.l(2.0, 11.2);
        p.l(2.0, 4.8);
        p.close();
        p.m(2.0, 4.8);
        p.l(8.0, 7.8);
        p.l(14.0, 4.8);
        p.m(8.0, 7.8);
        p.l(8.0, 14.2);
        p.m(5.0, 3.3);
        p.l(11.0, 6.3);
    });
}

/// A calendar page.
pub fn calendar(pm: &mut Pixmap, g: Grid, c: Rgba) {
    let (x, y) = g.p(1.8, 3.0);
    if let Some(r) = rounded(x, y, g.w(12.4), g.w(11.2), g.w(2.2)) {
        stroke(pm, &r, g.w(1.4), c);
    }
    line(pm, g, 1.4, c, |p| {
        p.m(1.8, 6.8);
        p.l(14.2, 6.8);
        p.m(5.2, 1.6);
        p.l(5.2, 4.2);
        p.m(10.8, 1.6);
        p.l(10.8, 4.2);
    });
    let (dx, dy) = g.p(5.4, 10.2);
    circle(pm, dx, dy, g.w(1.1), c);
}
