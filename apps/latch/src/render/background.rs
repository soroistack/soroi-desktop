use image::RgbImage;
use image::imageops;
use tiny_skia::Pixmap;

use super::blur;
use super::paint::Rgba;

/// Hyprland's blur defaults, which hyprlock uses for its background.
const BRIGHTNESS: f32 = 0.8172;
const CONTRAST: f32 = 0.8916;
const VIBRANCY: f32 = 0.1696;
const NOISE: f32 = 0.0117;

/// The blur runs at this fraction of the screen size. It is fast and matches hyprlock's 4 passes.
const DOWNSCALE: u32 = 8;
const RADIUS: usize = 2;

/// The wallpaper scaled to cover the screen, blurred and toned. Without a wallpaper, a flat color.
pub fn render(wallpaper: Option<&RgbImage>, fallback: Rgba, w: u32, h: u32) -> Pixmap {
    let mut out = Pixmap::new(w.max(1), h.max(1)).expect("screen size is not zero");
    let Some(img) = wallpaper else {
        out.fill(tiny_skia::Color::from_rgba(fallback.0, fallback.1, fallback.2, 1.0).unwrap());
        return out;
    };

    let (sw, sh) = ((w / DOWNSCALE).max(2), (h / DOWNSCALE).max(2));
    let small = cover(img, sw, sh);
    let mut px: Vec<f32> = small.pixels().flat_map(|p| p.0.map(|v| v as f32 / 255.0)).collect();
    blur::gaussian(&mut px, sw as usize, sh as usize, 3, RADIUS);
    for c in px.as_chunks_mut::<3>().0 {
        tone(c);
    }

    upscale(&px, sw as usize, sh as usize, &mut out);
    out
}

/// Crops the image to the screen's aspect ratio around its center, then scales it.
fn cover(img: &RgbImage, w: u32, h: u32) -> RgbImage {
    let (iw, ih) = img.dimensions();
    let screen = w as f32 / h as f32;
    let (cw, ch) = if iw as f32 / ih as f32 > screen {
        (((ih as f32) * screen).round() as u32, ih)
    } else {
        (iw, ((iw as f32) / screen).round() as u32)
    };
    let view = imageops::crop_imm(img, (iw - cw.min(iw)) / 2, (ih - ch.min(ih)) / 2, cw.min(iw), ch.min(ih));
    imageops::thumbnail(&*view, w, h)
}

/// Bilinear upscale of the small RGB image into the screen pixmap, with fine noise.
/// Noise breaks up the banding that a smooth blur shows on 8-bit screens.
fn upscale(src: &[f32], sw: usize, sh: usize, out: &mut Pixmap) {
    let (w, h) = (out.width() as usize, out.height() as usize);
    let fx = sw as f32 / w as f32;
    let fy = sh as f32 / h as f32;
    let data = out.data_mut();
    for y in 0..h {
        let sy = ((y as f32 + 0.5) * fy - 0.5).clamp(0.0, (sh - 1) as f32);
        let (y0, ty) = (sy as usize, sy.fract());
        let y1 = (y0 + 1).min(sh - 1);
        for x in 0..w {
            let sx = ((x as f32 + 0.5) * fx - 0.5).clamp(0.0, (sw - 1) as f32);
            let (x0, tx) = (sx as usize, sx.fract());
            let x1 = (x0 + 1).min(sw - 1);
            let n = (hash((y * w + x) as u32) - 0.5) * NOISE;
            let d = &mut data[(y * w + x) * 4..(y * w + x) * 4 + 4];
            for k in 0..3 {
                let p = |xx: usize, yy: usize| src[(yy * sw + xx) * 3 + k];
                let top = p(x0, y0) + (p(x1, y0) - p(x0, y0)) * tx;
                let bot = p(x0, y1) + (p(x1, y1) - p(x0, y1)) * tx;
                d[k] = ((top + (bot - top) * ty + n).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
            d[3] = 255;
        }
    }
}

fn tone(c: &mut [f32]) {
    for v in c.iter_mut() {
        *v = ((*v - 0.5) * CONTRAST + 0.5) * BRIGHTNESS;
    }
    // Vibrancy lifts the saturation of colors that already have some.
    let gray = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    let max = c.iter().cloned().fold(0.0, f32::max);
    let min = c.iter().cloned().fold(1.0, f32::min);
    let sat = if max > 0.0 { (max - min) / max } else { 0.0 };
    let boost = 1.0 + VIBRANCY * sat;
    for v in c.iter_mut() {
        *v = (gray + (*v - gray) * boost).clamp(0.0, 1.0);
    }
}

fn hash(mut x: u32) -> f32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    (x & 0xffff) as f32 / 65535.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cover_keeps_the_center_of_a_wide_image() {
        let mut img = RgbImage::new(400, 100);
        for (x, _, p) in img.enumerate_pixels_mut() {
            *p = if (150..250).contains(&x) { image::Rgb([255, 0, 0]) } else { image::Rgb([0, 0, 255]) };
        }
        let out = cover(&img, 10, 10);
        assert!(out.pixels().all(|p| p.0[0] > 200 && p.0[2] < 60));
    }

    #[test]
    fn renders_the_requested_size_without_a_wallpaper() {
        let p = render(None, Rgba(0.1, 0.1, 0.2, 1.0), 64, 40);
        assert_eq!((p.width(), p.height()), (64, 40));
        assert_eq!(p.data()[3], 255);
    }
}
