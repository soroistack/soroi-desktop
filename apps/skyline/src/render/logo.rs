//! Draws a tray app icon in its own colors, cropped to its visible pixels so every logo looks the same size.

use tiny_skia::{IntSize, Pixmap, PixmapPaint, Transform};

use crate::model::Icon;

/// The share of the box the logo's longer side fills. The status icons leave about this much room.
const FILL: f32 = 0.84;

/// Draws `icon` cropped to its visible pixels and centered in a square box.
pub fn draw(pm: &mut Pixmap, icon: &Icon, x: f32, y: f32, size: f32) {
    let (w, h) = (icon.width as usize, icon.height as usize);
    if icon.rgba.len() != w * h * 4 {
        return;
    }
    let Some((x0, y0, x1, y1)) = ink_box(&icon.rgba, w, h) else { return };
    let (cw, ch) = (x1 - x0 + 1, y1 - y0 + 1);
    let mut rgba = Vec::with_capacity(cw * ch * 4);
    for row in y0..=y1 {
        rgba.extend_from_slice(&icon.rgba[(row * w + x0) * 4..(row * w + x1 + 1) * 4]);
    }
    let k = size * FILL / cw.max(ch) as f32;
    let tw = ((cw as f32 * k).round() as usize).max(1);
    let th = ((ch as f32 * k).round() as usize).max(1);
    let out = resample(&rgba, cw, ch, tw, th);
    let Some(size_ok) = IntSize::from_wh(tw as u32, th as u32) else { return };
    let Some(src) = Pixmap::from_vec(out, size_ok) else { return };
    // Whole-pixel position: a fractional offset would blur the already sized logo again.
    let dx = (x + (size - tw as f32) / 2.0).round() as i32;
    let dy = (y + (size - th as f32) / 2.0).round() as i32;
    pm.draw_pixmap(dx, dy, src.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
}

/// Scales premultiplied RGBA to `tw` x `th` with a Catmull-Rom filter that widens when shrinking.
/// Bilinear sampling reads only 4 source pixels per output pixel, so a 64 px logo drawn at 15 px
/// skips most rows and looks grainy.
fn resample(src: &[u8], sw: usize, sh: usize, tw: usize, th: usize) -> Vec<u8> {
    let xs = weights(sw, tw);
    let ys = weights(sh, th);
    let mut mid = vec![0f32; tw * sh * 4];
    for y in 0..sh {
        for (x, (start, ws)) in xs.iter().enumerate() {
            let o = (y * tw + x) * 4;
            for (i, wt) in ws.iter().enumerate() {
                let p = (y * sw + start + i) * 4;
                for c in 0..4 {
                    mid[o + c] += src[p + c] as f32 * wt;
                }
            }
        }
    }
    let mut out = vec![0u8; tw * th * 4];
    for (y, (start, ws)) in ys.iter().enumerate() {
        for x in 0..tw {
            let mut px = [0f32; 4];
            for (i, wt) in ws.iter().enumerate() {
                let p = ((start + i) * tw + x) * 4;
                for (c, v) in px.iter_mut().enumerate() {
                    *v += mid[p + c] * wt;
                }
            }
            let a = px[3].round().clamp(0.0, 255.0);
            let o = (y * tw + x) * 4;
            for c in 0..3 {
                out[o + c] = px[c].round().clamp(0.0, a) as u8;
            }
            out[o + 3] = a as u8;
        }
    }
    out
}

/// For each output pixel: the first source pixel it reads and the normalized weights from there.
fn weights(src: usize, dst: usize) -> Vec<(usize, Vec<f32>)> {
    let scale = src as f32 / dst as f32;
    let support = scale.max(1.0);
    let cubic = |t: f32| {
        let t = t.abs();
        if t < 1.0 {
            1.5 * t * t * t - 2.5 * t * t + 1.0
        } else if t < 2.0 {
            -0.5 * t * t * t + 2.5 * t * t - 4.0 * t + 2.0
        } else {
            0.0
        }
    };
    (0..dst)
        .map(|i| {
            let center = (i as f32 + 0.5) * scale;
            let lo = ((center - 2.0 * support).floor().max(0.0)) as usize;
            let hi = ((center + 2.0 * support).ceil() as usize).min(src);
            let mut ws: Vec<f32> = (lo..hi).map(|j| cubic((j as f32 + 0.5 - center) / support)).collect();
            let sum: f32 = ws.iter().sum();
            if sum.abs() > f32::EPSILON {
                ws.iter_mut().for_each(|w| *w /= sum);
            }
            (lo, ws)
        })
        .collect()
}

/// The box around pixels that are more than faintly visible. Soft shadows at the edge do not count.
fn ink_box(rgba: &[u8], w: usize, h: usize) -> Option<(usize, usize, usize, usize)> {
    let mut b: Option<(usize, usize, usize, usize)> = None;
    for y in 0..h {
        for x in 0..w {
            if rgba[(y * w + x) * 4 + 3] > 25 {
                b = Some(b.map_or((x, y, x, y), |(x0, y0, x1, y1)| (x0.min(x), y0.min(y), x1.max(x), y1.max(y))));
            }
        }
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_box_skips_clear_and_faint_pixels() {
        let rgba: Vec<u8> = (0..16 * 16)
            .flat_map(|i| {
                let (x, y) = (i % 16, i / 16);
                if (4..12).contains(&x) && (5..9).contains(&y) {
                    [255, 0, 0, 255]
                } else if x == 0 {
                    [0, 0, 0, 10]
                } else {
                    [0; 4]
                }
            })
            .collect();
        assert_eq!(ink_box(&rgba, 16, 16), Some((4, 5, 11, 8)));
    }

    #[test]
    fn shrinking_keeps_flat_color_and_reads_every_row() {
        let flat = [200u8, 100, 50, 255].repeat(64 * 64);
        assert!(resample(&flat, 64, 64, 15, 15).as_chunks::<4>().0.iter().all(|p| *p == [200, 100, 50, 255]));
        let stripes: Vec<u8> = (0..64 * 64).flat_map(|i| if (i / 64) % 2 == 0 { [255; 4] } else { [0; 4] }).collect();
        let out = resample(&stripes, 64, 64, 16, 16);
        assert!(out.as_chunks::<4>().0.iter().all(|p| (110..=145).contains(&p[3])));
    }
}
