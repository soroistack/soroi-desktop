use std::f32::consts::PI;

use ab_glyph::FontArc;
use tiny_skia::{PathBuilder, Pixmap};

use super::blur;
use super::paint::{Rgba, blend_coverage, circle, fade, fill, rounded, stroke};
use super::text::{Line, Shadow};
use super::{Assets, Colors};
use crate::field::View;
use crate::layout::{BOX_H, BOX_W, PILL_CX, PILL_CY, PILL_H, PILL_W};

const DOT_R: f32 = 5.0;
const DOT_GAP: f32 = 17.0;
const MAX_DOTS: usize = 13;
const SHAKE_PX: f32 = 12.0;

pub struct Look<'a> {
    pub cx: f32,
    pub cy: f32,
    pub w: f32,
    pub h: f32,
    pub fill: Rgba,
    pub border: Option<Rgba>,
    pub hint: &'a str,
}

/// The password field, drawn on a transparent box of BOX_W x BOX_H logical pixels.
pub fn render(assets: &Assets, view: &View, scale: f32) -> Pixmap {
    let mut pm = Pixmap::new((BOX_W as f32 * scale) as u32, (BOX_H as f32 * scale) as u32).expect("box size");
    if view.alpha <= 0.0 {
        return pm;
    }
    let c = &assets.colors;
    let s = scale;
    let (w, h) = (PILL_W * s, PILL_H * s);
    let y = PILL_CY * s - h / 2.0;
    drop_shadow(&mut pm, (PILL_CX + shake(view)) * s - w / 2.0, y, w, h, s);
    let look = Look {
        cx: PILL_CX,
        cy: PILL_CY,
        w: PILL_W,
        h: PILL_H,
        fill: c.surface.alpha(0.94),
        border: Some(c.hl_high),
        hint: "Password",
    };
    draw(&mut pm, c, &assets.ui, view, &look, s);

    let note = view
        .message
        .clone()
        .map(|m| (m, c.love))
        .or_else(|| view.caps.then(|| ("Caps Lock is on".to_string(), c.gold)));
    if let Some((text, color)) = note {
        let line = Line::new(&assets.ui, 10.0 * s, &text);
        let shadow = Shadow { radius: (3.0 * s) as usize, boost: 1.4, color: Rgba(0.0, 0.0, 0.0, 0.5) };
        line.draw(&assets.ui, &mut pm, PILL_CX * s - line.width / 2.0, y + h + 14.0 * s, color, Some(shadow));
    }

    fade(&mut pm, view.alpha);
    pm
}

fn shake(view: &View) -> f32 {
    view.shake.map_or(0.0, |p| (p * PI * 6.0).sin() * (1.0 - p).powi(2) * SHAKE_PX)
}

pub fn draw(pm: &mut Pixmap, c: &Colors, ui: &FontArc, view: &View, look: &Look, s: f32) {
    let cx = (look.cx + shake(view)) * s;
    let cy = look.cy * s;
    let (w, h) = (look.w * s, look.h * s);
    let (x, y) = (cx - w / 2.0, cy - h / 2.0);
    let Some(pill) = rounded(x, y, w, h, h / 2.0) else { return };
    fill(pm, &pill, look.fill);
    if let Some(rest) = look.border {
        stroke(pm, &pill, 1.5 * s, border(c, view, rest));
    }

    lock_icon(pm, x + 26.0 * s, cy, s, if view.failed { c.love } else { c.muted });

    if view.dots == 0 {
        let hint = if view.checking.is_some() { "Checking" } else { look.hint };
        let line = Line::new(ui, 11.5 * s, hint);
        line.draw(ui, pm, cx - line.width / 2.0, cy - line.height() / 2.0, c.muted, None);
    } else {
        dots(pm, view, cx, cy, s, c.rose);
    }
}

fn border(c: &Colors, view: &View, rest: Rgba) -> Rgba {
    if let Some(t) = view.checking {
        let pulse = 0.5 + 0.5 * (t * 5.0).sin();
        return c.hl_high.mix(c.foam, 0.35 + 0.65 * pulse);
    }
    if view.failed {
        return c.love;
    }
    if view.caps {
        return c.gold;
    }
    rest
}

/// Soft shadow under the pill, so it reads on light wallpapers too.
fn drop_shadow(pm: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, s: f32) {
    let r = (10.0 * s) as usize;
    let mut mask = Pixmap::new(pm.width(), pm.height()).expect("box size");
    if let Some(p) = rounded(x, y + 6.0 * s, w, h, h / 2.0) {
        fill(&mut mask, &p, Rgba(0.0, 0.0, 0.0, 1.0));
    }
    let (mw, mh) = (mask.width() as usize, mask.height() as usize);
    let mut cov: Vec<f32> = mask.data().as_chunks::<4>().0.iter().map(|p| p[3] as f32 / 255.0).collect();
    blur::gaussian(&mut cov, mw, mh, 1, r);
    blend_coverage(pm, &cov, mw, mh, 0, 0, Rgba(0.0, 0.0, 0.0, 0.32));
}

fn dots(pm: &mut Pixmap, view: &View, cx: f32, cy: f32, s: f32, color: Rgba) {
    let n = view.dots.min(MAX_DOTS);
    let start = cx - (n as f32 - 1.0) * DOT_GAP * s / 2.0;
    for i in 0..n {
        let mut r = DOT_R * s;
        if i == n - 1 && view.newest < 1.0 {
            let t = view.newest;
            // Ease out with a small overshoot, so a new dot pops instead of sliding in.
            r *= 0.4 + 0.6 * (1.0 + 1.6 * (t - 1.0).powi(3) + 0.6 * (t - 1.0).powi(2));
        }
        let mut col = color;
        if let Some(t) = view.checking {
            let wave = 0.5 + 0.5 * (t * 6.0 - i as f32 * 0.7).sin();
            col = col.alpha(0.35 + 0.65 * wave);
        }
        circle(pm, start + i as f32 * DOT_GAP * s, cy, r, col);
    }
}

/// A small padlock: a stroked shackle over a filled body.
pub fn lock_icon(pm: &mut Pixmap, cx: f32, cy: f32, s: f32, color: Rgba) {
    let (bw, bh) = (12.0 * s, 9.0 * s);
    let body_top = cy - bh / 2.0 + 3.0 * s;
    let sr = 3.6 * s;
    let mut b = PathBuilder::new();
    b.move_to(cx - sr, body_top);
    b.line_to(cx - sr, body_top - 3.0 * s);
    let k = sr * 0.552_284_8;
    let top = body_top - 3.0 * s - sr;
    b.cubic_to(cx - sr, body_top - 3.0 * s - k, cx - k, top, cx, top);
    b.cubic_to(cx + k, top, cx + sr, body_top - 3.0 * s - k, cx + sr, body_top - 3.0 * s);
    b.line_to(cx + sr, body_top);
    if let Some(p) = b.finish() {
        stroke(pm, &p, 1.6 * s, color);
    }
    if let Some(p) = rounded(cx - bw / 2.0, body_top, bw, bh, 2.0 * s) {
        fill(pm, &p, color);
    }
}
