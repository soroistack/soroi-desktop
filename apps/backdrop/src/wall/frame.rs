//! Pixels for the wallpaper surfaces: scales an image to fill a screen, and mixes two images for
//! the change effects. Buffers are XRGB8888 in memory order B, G, R, X.

use std::path::Path;

use image::imageops::FilterType;

use crate::backend::Effect;

/// One screen-sized picture, ready to copy into a Wayland buffer.
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Reads `path` and scales it to cover `width` x `height`, cropped in the middle.
pub fn load(path: &Path, width: u32, height: u32) -> Result<Frame, String> {
    let img = image::ImageReader::open(path)
        .map_err(|e| format!("cannot open {}: {e}", path.display()))?
        .with_guessed_format()
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?
        .decode()
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?
        .to_rgb8();
    let (iw, ih) = img.dimensions();
    let scale = (width as f32 / iw as f32).max(height as f32 / ih as f32);
    let (sw, sh) = (
        ((iw as f32 * scale).ceil() as u32).max(width),
        ((ih as f32 * scale).ceil() as u32).max(height),
    );
    let img = if (sw, sh) == (iw, ih) {
        img
    } else {
        image::imageops::resize(&img, sw, sh, FilterType::Triangle)
    };
    let (x0, y0) = ((sw - width) / 2, (sh - height) / 2);
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    for (y, row) in pixels.chunks_exact_mut(width as usize * 4).enumerate() {
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let p = img.get_pixel(x0 + x as u32, y0 + y as u32).0;
            px.copy_from_slice(&[p[2], p[1], p[0], 255]);
        }
    }
    Ok(Frame {
        width,
        height,
        pixels,
    })
}

/// How long each effect runs, in seconds.
pub fn duration(effect: Effect) -> f32 {
    match effect {
        Effect::Grow => 1.4,
        Effect::Wave => 1.6,
        Effect::Wipe => 1.2,
        Effect::Fade => 1.2,
        Effect::None => 0.0,
    }
}

/// Slow at both ends, like the window preview.
pub fn ease(k: f32) -> f32 {
    let k = k.clamp(0.0, 1.0);
    if k < 0.5 {
        4.0 * k * k * k
    } else {
        1.0 - (-2.0 * k + 2.0).powi(3) / 2.0
    }
}

/// Writes the effect at progress `t` (0 to 1, eased) into `out`. `scale` is pixels per point, so
/// the waves keep their size on dense screens.
pub fn mix(out: &mut [u8], from: &Frame, to: &Frame, effect: Effect, t: f32, scale: f32) {
    let (w, h) = (to.width as usize, to.height as usize);
    if t >= 1.0 || effect == Effect::None || from.width != to.width || from.height != to.height {
        out.copy_from_slice(&to.pixels);
        return;
    }
    if effect == Effect::Fade {
        fade(out, &from.pixels, &to.pixels, t);
        return;
    }
    let (wf, hf) = (w as f32, h as f32);
    let lean = 30f32.to_radians().tan();
    let reach = (wf * wf + hf * hf).sqrt() / 2.0;
    let start = -hf * lean - 60.0 * scale;
    let span = wf + hf * lean + 120.0 * scale;
    for y in 0..h {
        let yf = y as f32 + 0.5;
        // The part of the row that shows the new image, as [a, b) in pixels.
        let (a, b) = match effect {
            Effect::Grow => {
                let r = t * reach;
                let dy = yf - hf / 2.0;
                if dy.abs() >= r {
                    (0.0, 0.0)
                } else {
                    let half = (r * r - dy * dy).sqrt();
                    (wf / 2.0 - half, wf / 2.0 + half)
                }
            }
            _ => {
                let mut edge = start + t * span + (hf - yf) * lean;
                if effect == Effect::Wave {
                    edge += 24.0 * scale * (yf / (40.0 * scale) * std::f32::consts::PI).sin();
                }
                (0.0, edge)
            }
        };
        let row = y * w * 4..(y + 1) * w * 4;
        row_mix(
            &mut out[row.clone()],
            &from.pixels[row.clone()],
            &to.pixels[row],
            a,
            b,
        );
    }
}

/// Copies `to` inside [a, b) and `from` outside, with one blended pixel at each edge.
fn row_mix(out: &mut [u8], from: &[u8], to: &[u8], a: f32, b: f32) {
    let w = out.len() / 4;
    let clamp = |v: f32| (v.max(0.0) as usize).min(w);
    let (ai, bi) = (clamp(a.ceil()), clamp(b.floor()));
    if bi <= ai {
        out.copy_from_slice(from);
    } else {
        out[..ai * 4].copy_from_slice(&from[..ai * 4]);
        out[ai * 4..bi * 4].copy_from_slice(&to[ai * 4..bi * 4]);
        out[bi * 4..].copy_from_slice(&from[bi * 4..]);
    }
    // Partial cover at the edges keeps the line smooth.
    for (x, cover) in [(a.floor(), a.ceil() - a), (b.floor(), b - b.floor())] {
        if x >= 0.0 && (x as usize) < w && cover > 0.0 && b > a {
            let i = x as usize * 4;
            for c in 0..3 {
                let (f, t) = (from[i + c] as f32, to[i + c] as f32);
                out[i + c] = (f + (t - f) * cover).round() as u8;
            }
        }
    }
}

/// Blends the whole picture on all cores. It is the only effect that touches every pixel.
fn fade(out: &mut [u8], from: &[u8], to: &[u8], t: f32) {
    let k = (t * 256.0) as u32;
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .min(8);
    let chunk = out.len().div_ceil(threads).div_ceil(4) * 4;
    std::thread::scope(|s| {
        for ((o, f), n) in out
            .chunks_mut(chunk)
            .zip(from.chunks(chunk))
            .zip(to.chunks(chunk))
        {
            s.spawn(move || {
                for ((o, f), n) in o.iter_mut().zip(f).zip(n) {
                    *o = ((*f as u32 * (256 - k) + *n as u32 * k) >> 8) as u8;
                }
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(v: u8, w: u32, h: u32) -> Frame {
        Frame {
            width: w,
            height: h,
            pixels: vec![v; (w * h * 4) as usize],
        }
    }

    #[test]
    fn effects_start_old_and_end_new() {
        let (a, b) = (flat(0, 64, 36), flat(200, 64, 36));
        let mut out = vec![0u8; a.pixels.len()];
        for e in Effect::ALL {
            mix(&mut out, &a, &b, e, 1.0, 1.0);
            assert!(out.iter().all(|v| *v == 200), "{e:?} end");
            if e != Effect::None {
                mix(&mut out, &a, &b, e, 0.0, 1.0);
                assert!(out.iter().all(|v| *v == 0), "{e:?} start");
            }
        }
    }

    #[test]
    fn grow_fills_the_middle_first() {
        let (a, b) = (flat(0, 64, 36), flat(200, 64, 36));
        let mut out = vec![0u8; a.pixels.len()];
        mix(&mut out, &a, &b, Effect::Grow, 0.3, 1.0);
        let px = |x: usize, y: usize| out[(y * 64 + x) * 4];
        assert_eq!(px(32, 18), 200);
        assert_eq!(px(0, 0), 0);
    }

    #[test]
    fn wipe_moves_left_to_right() {
        let (a, b) = (flat(0, 64, 36), flat(200, 64, 36));
        let mut out = vec![0u8; a.pixels.len()];
        mix(&mut out, &a, &b, Effect::Wipe, 0.5, 1.0);
        let px = |x: usize, y: usize| out[(y * 64 + x) * 4];
        assert_eq!(px(1, 18), 200);
        assert_eq!(px(63, 18), 0);
    }
}
