//! Paints the built-in wallpapers from code, so the packages ship no image files.

use image::RgbImage;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb(f32, f32, f32);

const fn hex(v: u32) -> Rgb {
    Rgb(
        ((v >> 16) & 0xff) as f32 / 255.0,
        ((v >> 8) & 0xff) as f32 / 255.0,
        (v & 0xff) as f32 / 255.0,
    )
}

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    Rgb(
        a.0 + (b.0 - a.0) * t,
        a.1 + (b.1 - a.1) * t,
        a.2 + (b.2 - a.2) * t,
    )
}

fn add(a: Rgb, b: Rgb, k: f32) -> Rgb {
    Rgb(a.0 + b.0 * k, a.1 + b.1 * k, a.2 + b.2 * k)
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn hash(x: i64, y: i64, seed: u32) -> f32 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F)
        ^ (seed as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^= h >> 31;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 29;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Smooth value noise in 0..1.
fn noise1(x: f32, seed: u32) -> f32 {
    let i = x.floor();
    let f = fade(x - i);
    let i = i as i64;
    let a = hash(i, 0, seed);
    a + (hash(i + 1, 0, seed) - a) * f
}

fn noise2(x: f32, y: f32, seed: u32) -> f32 {
    let (ix, iy) = (x.floor(), y.floor());
    let (fx, fy) = (fade(x - ix), fade(y - iy));
    let (ix, iy) = (ix as i64, iy as i64);
    let a = hash(ix, iy, seed);
    let b = hash(ix + 1, iy, seed);
    let c = hash(ix, iy + 1, seed);
    let d = hash(ix + 1, iy + 1, seed);
    let top = a + (b - a) * fx;
    let bottom = c + (d - c) * fx;
    top + (bottom - top) * fy
}

fn fbm1(x: f32, seed: u32, octaves: u32) -> f32 {
    let (mut sum, mut amp, mut freq, mut norm) = (0.0, 1.0, 1.0, 0.0);
    for o in 0..octaves {
        sum += noise1(x * freq, seed + o) * amp;
        norm += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    sum / norm
}

fn fbm2(x: f32, y: f32, seed: u32, octaves: u32) -> f32 {
    let (mut sum, mut amp, mut freq, mut norm) = (0.0, 1.0, 1.0, 0.0);
    for o in 0..octaves {
        sum += noise2(x * freq, y * freq, seed + o) * amp;
        norm += amp;
        amp *= 0.5;
        freq *= 2.03;
    }
    sum / norm
}

/// A sun or a moon. `x` and `y` are fractions of the picture.
#[derive(Clone, Copy, Debug)]
pub struct Light {
    x: f32,
    y: f32,
    radius: f32,
    color: Rgb,
    glow: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Sky {
    top: Rgb,
    mid: Rgb,
    horizon: Rgb,
    /// The color far mountains fade into.
    haze: Rgb,
    /// The color of the nearest mountains.
    near: Rgb,
    light: Option<Light>,
    stars: f32,
}

/// The hours the timed sets have a picture for.
pub const HOURS: [u32; 8] = [0, 5, 7, 9, 12, 16, 19, 21];

/// The sky at one of `HOURS`. Other hours get the latest one before them.
pub fn sky_at(hour: u32) -> Sky {
    let key = HOURS
        .iter()
        .rev()
        .find(|h| **h <= hour)
        .copied()
        .unwrap_or(0);
    let sun = |x, y, radius, color, glow| {
        Some(Light {
            x,
            y,
            radius,
            color: hex(color),
            glow,
        })
    };
    match key {
        5 => Sky {
            top: hex(0x1b2550),
            mid: hex(0x45508a),
            horizon: hex(0x9a8fb8),
            haze: hex(0x5d6496),
            near: hex(0x121731),
            light: None,
            stars: 0.35,
        },
        7 => Sky {
            top: hex(0x37528a),
            mid: hex(0xb98aa6),
            horizon: hex(0xffc48e),
            haze: hex(0xc497a8),
            near: hex(0x2a2340),
            light: sun(0.28, 0.56, 0.028, 0xfff0d0, 0.9),
            stars: 0.0,
        },
        9 => Sky {
            top: hex(0x4f86cc),
            mid: hex(0x8fb6e0),
            horizon: hex(0xdcebf3),
            haze: hex(0xa6c1da),
            near: hex(0x2c4159),
            light: sun(0.32, 0.30, 0.022, 0xfffaf0, 0.55),
            stars: 0.0,
        },
        12 => Sky {
            top: hex(0x3a78cc),
            mid: hex(0x7fb0e4),
            horizon: hex(0xe2f0f8),
            haze: hex(0xb2cde4),
            near: hex(0x29445c),
            light: sun(0.56, 0.14, 0.02, 0xffffff, 0.45),
            stars: 0.0,
        },
        16 => Sky {
            top: hex(0x4673bd),
            mid: hex(0x9db5d6),
            horizon: hex(0xf2dcb2),
            haze: hex(0xc5bcae),
            near: hex(0x353a52),
            light: sun(0.70, 0.34, 0.022, 0xfff1d6, 0.6),
            stars: 0.0,
        },
        19 => Sky {
            top: hex(0x2b2c68),
            mid: hex(0xae4c6c),
            horizon: hex(0xff9c5c),
            haze: hex(0xa4566f),
            near: hex(0x221431),
            light: sun(0.70, 0.555, 0.032, 0xffd9a0, 1.0),
            stars: 0.0,
        },
        21 => Sky {
            top: hex(0x0f1538),
            mid: hex(0x352c66),
            horizon: hex(0x86578a),
            haze: hex(0x463866),
            near: hex(0x0d0c20),
            light: None,
            stars: 0.55,
        },
        _ => Sky {
            top: hex(0x070b1d),
            mid: hex(0x111839),
            horizon: hex(0x26305c),
            haze: hex(0x1c2449),
            near: hex(0x05070f),
            light: sun(0.74, 0.2, 0.016, 0xeceaf6, 0.35),
            stars: 1.0,
        },
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Blob {
    x: f32,
    y: f32,
    radius: f32,
    color: Rgb,
    alpha: f32,
}

const fn blob(x: f32, y: f32, radius: f32, color: u32, alpha: f32) -> Blob {
    Blob {
        x,
        y,
        radius,
        color: hex(color),
        alpha,
    }
}

const MIST: [Blob; 5] = [
    blob(0.18, 0.22, 0.45, 0xc4a7e7, 0.34),
    blob(0.88, 0.16, 0.38, 0xebbcba, 0.24),
    blob(0.72, 0.86, 0.55, 0x31748f, 0.55),
    blob(0.10, 0.94, 0.36, 0x9ccfd8, 0.18),
    blob(0.50, 0.52, 0.24, 0xeb6f92, 0.10),
];

const LINEN: [Blob; 4] = [
    blob(0.20, 0.28, 0.50, 0xd7827e, 0.30),
    blob(0.86, 0.22, 0.45, 0x907aa9, 0.24),
    blob(0.70, 0.92, 0.50, 0x56949f, 0.24),
    blob(0.12, 0.86, 0.35, 0xea9d34, 0.20),
];

const DEEP: [Blob; 3] = [
    blob(0.25, 0.20, 0.50, 0x31748f, 0.22),
    blob(0.80, 0.80, 0.55, 0x6e5a9a, 0.22),
    blob(0.85, 0.15, 0.30, 0x9ccfd8, 0.08),
];

#[derive(Clone, Copy, Debug)]
pub enum Scene {
    /// Layers of mountains in mist.
    Ridges(Sky),
    /// Mountains over still water that mirrors them.
    Fjord(Sky),
    /// Night mountains under northern lights.
    Aurora,
    /// Soft color clouds.
    Mist,
    Linen,
    /// Height lines of a map.
    Contours,
}

/// The mountain line of each layer, far to near, one value per column.
struct Ridges {
    lines: Vec<Vec<f32>>,
    /// Where the mist of each layer starts. It lies flat, so it has no streaks under sharp peaks.
    mist: Vec<f32>,
}

fn ridges(w: u32, h: u32, seed: u32, bases: (f32, f32), layers: usize) -> Ridges {
    let (w, hf) = (w as usize, h as f32);
    let mut mist = Vec::new();
    let lines = (0..layers)
        .map(|i| {
            let t = i as f32 / (layers - 1).max(1) as f32;
            // Far layers sit close together, like real ranges seen from afar.
            let base = hf * (bases.0 + (bases.1 - bases.0) * t.powf(1.4));
            let amp = hf * (0.20 - 0.11 * t);
            let freq = 1.3 + 1.6 * t;
            let s = seed + i as u32 * 17;
            mist.push(base - amp * 0.35);
            (0..w)
                .map(|x| {
                    let u = x as f32 / hf * freq + i as f32 * 3.7;
                    let swell = 0.45 + 0.9 * noise1(u * 0.35 + 5.0, s + 9);
                    // Far layers get sharp peaks, near ones roll.
                    let n = fbm1(u, s, 6);
                    let peak = (1.0 - (n * 2.0 - 1.0).abs()).powf(1.6);
                    let roll = ((fbm1(u * 0.8, s + 3, 5) - 0.5) * 1.8 + 0.5).clamp(0.0, 1.0);
                    let shape = peak * (1.0 - t) + roll * t;
                    base - amp * shape * swell
                })
                .collect()
        })
        .collect();
    Ridges { lines, mist }
}

struct Painter {
    scene: Scene,
    w: f32,
    h: f32,
    ridges: Ridges,
    /// The water line as a fraction of the height. 1.0 means no water.
    water: f32,
}

impl Painter {
    fn new(scene: Scene, w: u32, h: u32) -> Painter {
        let (ridges, water) = match scene {
            Scene::Ridges(_) => (ridges(w, h, 11, (0.50, 0.88), 6), 1.0),
            Scene::Aurora => (ridges(w, h, 23, (0.62, 0.92), 5), 1.0),
            Scene::Fjord(_) => (ridges(w, h, 5, (0.50, 0.70), 4), 0.70),
            _ => (
                Ridges {
                    lines: Vec::new(),
                    mist: Vec::new(),
                },
                1.0,
            ),
        };
        Painter {
            scene,
            w: w as f32,
            h: h as f32,
            ridges,
            water,
        }
    }

    fn pixel(&self, x: f32, y: f32) -> Rgb {
        match self.scene {
            Scene::Ridges(sky) => self.landscape(&sky, x, y),
            Scene::Aurora => self.landscape(&sky_at(0), x, y),
            Scene::Fjord(sky) => {
                let wl = self.h * self.water;
                if y < wl {
                    self.landscape(&sky, x, y)
                } else {
                    self.water(&sky, x, y, wl)
                }
            }
            Scene::Mist => self.mesh(hex(0x191724), &MIST, x, y, 1),
            Scene::Linen => self.mesh(hex(0xfaf4ed), &LINEN, x, y, 2),
            Scene::Contours => self.contours(x, y),
        }
    }

    fn sky(&self, s: &Sky, x: f32, y: f32) -> Rgb {
        let v = y / (self.h * 0.66);
        let mut c = if v < 0.55 {
            mix(s.top, s.mid, smoothstep(0.0, 0.55, v))
        } else {
            mix(s.mid, s.horizon, smoothstep(0.55, 1.0, v))
        };
        if s.stars > 0.0 {
            c = add(
                c,
                hex(0xf4f1ff),
                self.star(x, y) * s.stars * (1.0 - v).max(0.0),
            );
        }
        if let Some(l) = s.light {
            let (lx, ly) = (l.x * self.w, l.y * self.h);
            let r = l.radius * self.h;
            let d = ((x - lx).powi(2) + (y - ly).powi(2)).sqrt();
            // The horizon glows wider on the side of the sun.
            let side = (-((x - lx) / (self.w * 0.45)).powi(2)).exp();
            c = mix(c, s.horizon, side * smoothstep(0.3, 1.0, v) * 0.5 * l.glow);
            c = add(c, l.color, l.glow * 0.35 * (-d / (self.h * 0.22)).exp());
            c = add(c, l.color, l.glow * 0.5 * (-d / (r * 3.0)).exp());
            c = mix(c, l.color, smoothstep(r + 1.5, r - 1.5, d));
        }
        if matches!(self.scene, Scene::Aurora) {
            c = self.aurora(c, x, y);
        }
        c
    }

    /// One star per grid cell at most, so a pixel checks only its own cell.
    fn star(&self, x: f32, y: f32) -> f32 {
        let cell = self.h / 90.0;
        let (cx, cy) = ((x / cell).floor() as i64, (y / cell).floor() as i64);
        if hash(cx, cy, 91) > 0.32 {
            return 0.0;
        }
        let sx = (cx as f32 + 0.2 + 0.6 * hash(cx, cy, 92)) * cell;
        let sy = (cy as f32 + 0.2 + 0.6 * hash(cx, cy, 93)) * cell;
        let b = hash(cx, cy, 94);
        let size = self.h / 2160.0 * (0.6 + 1.1 * b * b);
        let d2 = (x - sx).powi(2) + (y - sy).powi(2);
        (0.25 + 0.75 * b) * (-d2 / (size * size)).exp()
    }

    fn aurora(&self, c: Rgb, x: f32, y: f32) -> Rgb {
        let (u, h) = (x / self.h, self.h);
        let band = h * (0.36 + 0.14 * (fbm1(u * 0.9, 41, 4) - 0.5) * 2.0);
        let dy = band - y;
        if dy < -h * 0.02 {
            return c;
        }
        let curtain = fbm1(u * 9.0 + y / h * 0.6, 43, 3);
        let curtain = smoothstep(0.25, 0.85, curtain);
        let fade_up = (-dy.max(0.0) / (h * 0.16)).exp();
        let edge = smoothstep(-h * 0.02, h * 0.004, dy);
        let k = curtain * fade_up * edge * (0.55 + 0.45 * fbm1(u * 1.7, 47, 3));
        let tone = mix(hex(0x4ff2b0), hex(0x8f6cff), smoothstep(0.0, h * 0.22, dy));
        add(c, tone, k * 0.75)
    }

    fn landscape(&self, s: &Sky, x: f32, y: f32) -> Rgb {
        let mut c = self.sky(s, x, y);
        let n = self.ridges.lines.len();
        let col = (x.max(0.0) as usize).min(self.w as usize - 1);
        for (i, line) in self.ridges.lines.iter().enumerate() {
            let top = line[col];
            let cover = (y - top + 0.5).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let t = (i + 1) as f32 / n as f32;
            let base = mix(s.haze, s.near, t.powf(1.25));
            // Mist settles in the valley below each ridge.
            let depth = (y - self.ridges.mist[i]) / self.h;
            let fog = smoothstep(0.0, 0.14, depth) * 0.5 * (1.0 - 0.6 * t);
            let lit = mix(base, s.haze, fog);
            c = mix(c, lit, cover);
        }
        c
    }

    fn water(&self, s: &Sky, x: f32, y: f32, wl: f32) -> Rgb {
        let dy = y - wl;
        let depth = dy / (self.h - wl);
        let wobble = (fbm2(x / self.h * 6.0, dy / self.h * 60.0, 61, 3) - 0.5) * 2.0;
        let sx = x + wobble * (1.0 + dy * 0.02);
        let sy = (wl - dy - wobble.abs() * dy * 0.01).max(0.0);
        let mut c = self.landscape(s, sx, sy);
        c = mix(c, s.near, 0.18 + 0.4 * depth);
        if let Some(l) = s.light {
            let lx = l.x * self.w;
            let column = (-((x - lx) / (self.h * (0.02 + 0.05 * depth))).powi(2)).exp();
            let glint = smoothstep(
                0.55,
                0.8,
                noise2(x / self.h * 40.0, dy / self.h * 260.0, 67),
            );
            c = add(c, l.color, column * glint * l.glow * 0.5);
        }
        add(c, s.horizon, 0.08 * (-dy / (self.h * 0.002)).exp())
    }

    fn mesh(&self, base: Rgb, blobs: &[Blob], x: f32, y: f32, seed: u32) -> Rgb {
        let (u, v) = (x / self.h, y / self.h);
        let aspect = self.w / self.h;
        let wu = u + 0.12 * (fbm2(u * 1.3, v * 1.3, seed * 7, 3) - 0.5);
        let wv = v + 0.12 * (fbm2(u * 1.3 + 9.0, v * 1.3, seed * 7 + 3, 3) - 0.5);
        let mut c = base;
        for b in blobs {
            let d2 = (wu - b.x * aspect).powi(2) + (wv - b.y).powi(2);
            c = mix(c, b.color, b.alpha * (-d2 / (b.radius * b.radius)).exp());
        }
        c
    }

    fn height(&self, x: f32, y: f32) -> f32 {
        let (u, v) = (x / self.h * 1.6, y / self.h * 1.6);
        let wu = u + 0.6 * fbm2(u * 0.5, v * 0.5, 77, 2);
        fbm2(wu, v, 71, 3) * 22.0
    }

    fn contours(&self, x: f32, y: f32) -> Rgb {
        let base = self.mesh(hex(0x16141f), &DEEP, x, y, 3);
        let v = self.height(x, y);
        let gx = self.height(x + 1.0, y) - v;
        let gy = self.height(x, y + 1.0) - v;
        let grad = (gx * gx + gy * gy).sqrt().max(1e-4);
        let dist = (v - v.round()).abs() / grad;
        let width = self.h / 2160.0 * 1.6;
        let line = 1.0 - smoothstep(width * 0.5, width * 0.5 + 1.0, dist);
        let major = (v.round() as i64).rem_euclid(5) == 0;
        let tone = mix(hex(0x9ccfd8), hex(0xc4a7e7), x / self.w);
        mix(base, tone, line * if major { 0.55 } else { 0.24 })
    }
}

/// Paints `scene` at `w` x `h` on all cores.
pub fn render(scene: Scene, w: u32, h: u32) -> RgbImage {
    let painter = Painter::new(scene, w, h);
    let mut img = RgbImage::new(w, h);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let rows = (h as usize).div_ceil(threads);
    let stride = w as usize * 3;
    std::thread::scope(|scope| {
        for (band, chunk) in img.chunks_mut(rows * stride).enumerate() {
            let painter = &painter;
            scope.spawn(move || {
                for (r, row) in chunk.chunks_mut(stride).enumerate() {
                    let y = (band * rows + r) as u32;
                    for x in 0..w {
                        let c = painter.pixel(x as f32 + 0.5, y as f32 + 0.5);
                        // Grain hides the bands that smooth gradients show in 8 bits.
                        let g = (hash(x as i64, y as i64, 5) - 0.5) * 2.4;
                        let px = &mut row[x as usize * 3..x as usize * 3 + 3];
                        for (o, v) in px.iter_mut().zip([c.0, c.1, c.2]) {
                            *o = (v * 255.0 + g).round().clamp(0.0, 255.0) as u8;
                        }
                    }
                }
            });
        }
    });
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scene_paints() {
        let scenes = [
            Scene::Ridges(sky_at(7)),
            Scene::Fjord(sky_at(19)),
            Scene::Aurora,
            Scene::Mist,
            Scene::Linen,
            Scene::Contours,
        ];
        for s in scenes {
            let img = render(s, 64, 36);
            assert_eq!(img.dimensions(), (64, 36));
            // Not one flat color.
            let first = img.get_pixel(0, 0);
            assert!(img.pixels().any(|p| p != first), "{s:?} is flat");
        }
    }

    #[test]
    fn sky_holds_until_the_next_hour() {
        assert_eq!(sky_at(8).top, sky_at(7).top);
        assert_eq!(sky_at(23).top, sky_at(21).top);
        assert_eq!(sky_at(3).top, sky_at(0).top);
    }
}
