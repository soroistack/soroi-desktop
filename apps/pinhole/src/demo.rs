//! Sample images for `--demo` and screenshots: painted landscapes and one animation.

use std::path::PathBuf;

use image::{Delay, Frame, Rgb, RgbImage, Rgba, RgbaImage};

struct Scene {
    name: &'static str,
    size: (u32, u32),
    sky: [u32; 2],
    sun: (f32, f32, f32, u32),
    hills: [u32; 3],
}

const SCENES: [Scene; 8] = [
    Scene {
        name: "01-dawn.png",
        size: (1800, 1200),
        sky: [0x2a2750, 0xf2a97e],
        sun: (0.62, 0.42, 0.07, 0xffe0a8),
        hills: [0x6b4a72, 0x3f2f55, 0x1f1a33],
    },
    Scene {
        name: "02-noon-lake.png",
        size: (1800, 1200),
        sky: [0x5aa0d8, 0xcfe8f4],
        sun: (0.25, 0.22, 0.05, 0xfffbe8),
        hills: [0x6fa37a, 0x3f7a5a, 0x24503f],
    },
    Scene {
        name: "03-dusk.png",
        size: (1800, 1200),
        sky: [0x3b1d4a, 0xf0806a],
        sun: (0.45, 0.70, 0.09, 0xffc46b),
        hills: [0x8a4a63, 0x522a4a, 0x2a1630],
    },
    Scene {
        name: "04-night.png",
        size: (1800, 1200),
        sky: [0x0b0d1f, 0x2a3260],
        sun: (0.78, 0.2, 0.035, 0xf3f0e0),
        hills: [0x25304d, 0x182038, 0x0d1222],
    },
    Scene {
        name: "05-tower.png",
        size: (1000, 1500),
        sky: [0x26304f, 0xe7b48a],
        sun: (0.5, 0.48, 0.1, 0xffd9a0),
        hills: [0x55506e, 0x37334f, 0x1c1a2c],
    },
    Scene {
        name: "06-fog.png",
        size: (1800, 1200),
        sky: [0x9aa6b2, 0xe3e6e8],
        sun: (0.7, 0.35, 0.06, 0xf6f6f2),
        hills: [0xb3bcc4, 0x8a96a2, 0x5d6a78],
    },
    Scene {
        name: "07-desert.png",
        size: (1800, 1200),
        sky: [0x4f86c6, 0xf6d7a7],
        sun: (0.3, 0.3, 0.06, 0xfff3d6),
        hills: [0xe0a86a, 0xc47f45, 0x8f5530],
    },
    Scene {
        name: "08-aurora.png",
        size: (1800, 1200),
        sky: [0x071a24, 0x1f6f6a],
        sun: (0.2, 0.15, 0.02, 0xe8fff6),
        hills: [0x1d3a45, 0x12262e, 0x08141a],
    },
];

/// Writes the images to a temp folder once and returns the folder.
pub fn write() -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir().join("pinhole-demo");
    std::fs::create_dir_all(&dir)?;
    for s in &SCENES {
        let p = dir.join(s.name);
        if !p.exists() {
            paint(s).save(&p).map_err(std::io::Error::other)?;
        }
    }
    let gif = dir.join("09-orbit.gif");
    if !gif.exists() {
        orbit(&gif)?;
    }
    Ok(dir)
}

fn rgb(v: u32) -> [f32; 3] {
    [
        (v >> 16) as f32,
        ((v >> 8) & 0xff) as f32,
        (v & 0xff) as f32,
    ]
}

fn mix(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * k,
        a[1] + (b[1] - a[1]) * k,
        a[2] + (b[2] - a[2]) * k,
    ]
}

fn paint(s: &Scene) -> RgbImage {
    let (w, h) = s.size;
    let (top, bottom) = (rgb(s.sky[0]), rgb(s.sky[1]));
    let sun = rgb(s.sun.3);
    let (sx, sy, sr) = (
        s.sun.0 * w as f32,
        s.sun.1 * h as f32,
        s.sun.2 * w.max(h) as f32,
    );
    let hills: Vec<[f32; 3]> = s.hills.iter().map(|c| rgb(*c)).collect();
    let seed = s.name.bytes().map(f32::from).sum::<f32>();
    // The ridge height of each layer per column.
    let ridges: Vec<Vec<f32>> = (0..3)
        .map(|l| {
            let base = 0.55 + 0.13 * l as f32;
            (0..w)
                .map(|x| {
                    let u = x as f32 / w as f32;
                    let a = (u * (3.0 + l as f32 * 1.7) + seed * 0.13 + l as f32).sin() * 0.06;
                    let b = (u * (9.0 + l as f32 * 2.3) + seed * 0.07).sin() * 0.025;
                    (base + a + b) * h as f32
                })
                .collect()
        })
        .collect();
    RgbImage::from_fn(w, h, |x, y| {
        let (fx, fy) = (x as f32, y as f32);
        let mut c = mix(top, bottom, (fy / h as f32 / 0.7).min(1.0));
        let d = ((fx - sx).powi(2) + (fy - sy).powi(2)).sqrt();
        if d < sr {
            c = sun;
        } else {
            let glow = (1.0 - (d - sr) / (sr * 4.0)).max(0.0).powi(2) * 0.45;
            c = mix(c, sun, glow);
        }
        for (l, ridge) in ridges.iter().enumerate() {
            if fy > ridge[x as usize] {
                // Haze: farther layers lean towards the sky color.
                let depth = (fy - ridge[x as usize]) / h as f32;
                c = mix(hills[l], bottom, (0.25 - depth).max(0.0) * 0.6);
            }
        }
        Rgb([c[0] as u8, c[1] as u8, c[2] as u8])
    })
}

fn orbit(path: &std::path::Path) -> std::io::Result<()> {
    let file = std::fs::File::create(path)?;
    let mut enc = image::codecs::gif::GifEncoder::new(file);
    enc.set_repeat(image::codecs::gif::Repeat::Infinite)
        .map_err(std::io::Error::other)?;
    let n = 36;
    let side = 480u32;
    let frames = (0..n).map(|i| {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        let c = side as f32 / 2.0;
        let (px, py) = (c + a.cos() * 150.0, c + a.sin() * 150.0);
        let img = RgbaImage::from_fn(side, side, |x, y| {
            let (fx, fy) = (x as f32, y as f32);
            let core = ((fx - c).powi(2) + (fy - c).powi(2)).sqrt();
            let moon = ((fx - px).powi(2) + (fy - py).powi(2)).sqrt();
            if moon < 26.0 {
                Rgba([0x9c, 0xcf, 0xd8, 255])
            } else if core < 64.0 {
                Rgba([0xf6, 0xc1, 0x77, 255])
            } else if (core - 150.0).abs() < 1.2 {
                Rgba([0x40, 0x3d, 0x52, 255])
            } else {
                Rgba([0x19, 0x17, 0x24, 255])
            }
        });
        Frame::from_parts(img, 0, 0, Delay::from_numer_denom_ms(50, 1))
    });
    enc.encode_frames(frames).map_err(std::io::Error::other)
}
