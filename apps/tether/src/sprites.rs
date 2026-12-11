//! Box drawing, block elements, Braille and Powerline separators, drawn to fill the cell exactly.
//! Font glyphs for these often leave gaps between lines or cells, which breaks TUI frames.

/// Line weights per side, `LRUD`: 0 none, 1 light, 2 heavy, 3 double. U+2500 to U+257F.
/// `D` marks dashed lines, `A` arcs and `X` diagonals, which have their own code.
const BOX: [&str; 128] = [
    "1100", "2200", "0011", "0022", "D", "D", "D", "D", "D", "D", "D", "D", "0101", "0201", "0102",
    "0202", //
    "1001", "2001", "1002", "2002", "0110", "0210", "0120", "0220", "1010", "2010", "1020", "2020",
    "0111", "0211", "0121", "0112", //
    "0122", "0221", "0212", "0222", "1011", "2011", "1021", "1012", "1022", "2021", "2012", "2022",
    "1101", "2101", "1201", "2201", //
    "1102", "2102", "1202", "2202", "1110", "2110", "1210", "2210", "1120", "2120", "1220", "2220",
    "1111", "2111", "1211", "2211", //
    "1121", "1112", "1122", "2121", "1221", "2112", "1212", "2221", "2212", "2122", "1222", "2222",
    "D", "D", "D", "D", //
    "3300", "0033", "0301", "0103", "0303", "3001", "1003", "3003", "0310", "0130", "0330", "3010",
    "1030", "3030", "0311", "0133", //
    "0333", "3011", "1033", "3033", "3301", "1103", "3303", "3310", "1130", "3330", "3311", "1133",
    "3333", "A", "A", "A", //
    "A", "X", "X", "X", "1000", "0010", "0100", "0001", "2000", "0020", "0200", "0002", "1200",
    "0012", "2100", "0021",
];

/// Whether Tether draws this character itself.
pub fn is_sprite(c: char) -> bool {
    matches!(c as u32, 0x2500..=0x259f | 0x2800..=0x28ff | 0xe0b0..=0xe0b7)
}

struct Canvas {
    w: usize,
    h: usize,
    px: Vec<u8>,
}

impl Canvas {
    fn new(w: usize, h: usize) -> Canvas {
        Canvas {
            w,
            h,
            px: vec![0; w * h],
        }
    }

    fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, a: u8) {
        let (x0, x1) = (
            x0.max(0.0).round() as usize,
            (x1.round() as usize).min(self.w),
        );
        let (y0, y1) = (
            y0.max(0.0).round() as usize,
            (y1.round() as usize).min(self.h),
        );
        for y in y0..y1 {
            for x in x0..x1 {
                let p = &mut self.px[y * self.w + x];
                *p = (*p).max(a);
            }
        }
    }

    /// Fills where `f(x, y)` gives coverage, sampled 4x4 per pixel for smooth edges.
    fn shade(&mut self, f: impl Fn(f32, f32) -> bool) {
        for y in 0..self.h {
            for x in 0..self.w {
                let mut n = 0;
                for sy in 0..4 {
                    for sx in 0..4 {
                        if f(
                            x as f32 + (sx as f32 + 0.5) / 4.0,
                            y as f32 + (sy as f32 + 0.5) / 4.0,
                        ) {
                            n += 1;
                        }
                    }
                }
                if n > 0 {
                    let p = &mut self.px[y * self.w + x];
                    *p = (*p).max((n * 255 / 16) as u8);
                }
            }
        }
    }
}

/// A cell-sized coverage mask, or `None` when the font should draw it.
/// `light` is the light line width in pixels.
pub fn draw(c: char, w: usize, h: usize, light: f32) -> Option<Vec<u8>> {
    if w == 0 || h == 0 {
        return None;
    }
    let mut cv = Canvas::new(w, h);
    let cp = c as u32;
    let light = light.max(1.0).round();
    let heavy = (light * 2.0).max(light + 1.0);
    match cp {
        0x2500..=0x257f => draw_box(&mut cv, cp, light, heavy),
        0x2580..=0x259f => draw_block(&mut cv, cp),
        0x2800..=0x28ff => draw_braille(&mut cv, cp - 0x2800),
        0xe0b0..=0xe0b7 => draw_powerline(&mut cv, cp, light),
        _ => return None,
    }
    Some(cv.px)
}

fn draw_box(cv: &mut Canvas, cp: u32, light: f32, heavy: f32) {
    let (w, h) = (cv.w as f32, cv.h as f32);
    // Lines sit on whole pixels so that neighbouring cells meet exactly.
    let cx = ((w - light) / 2.0).floor() + light / 2.0;
    let cy = ((h - light) / 2.0).floor() + light / 2.0;
    let code = BOX[(cp - 0x2500) as usize];
    match code {
        "D" => return dashed(cv, cp, light, heavy, cx, cy),
        "A" => return arc(cv, cp, light, cx, cy),
        "X" => return diagonal(cv, cp, light),
        _ => {}
    }
    let d: Vec<u8> = code.bytes().map(|b| b - b'0').collect();
    let width = |k: u8| if k == 2 { heavy } else { light };
    // How far a horizontal line reaches into the cell centre: past the widest vertical line.
    let vmax = d[2].max(d[3]);
    let hmax = d[0].max(d[1]);
    let vreach = if vmax == 3 {
        light * 1.5
    } else {
        width(vmax) / 2.0
    };
    let hreach = if hmax == 3 {
        light * 1.5
    } else {
        width(hmax) / 2.0
    };
    let gap = light;
    for (side, k) in d.iter().enumerate() {
        let k = *k;
        if k == 0 {
            continue;
        }
        let horizontal = side < 2;
        let offsets: Vec<f32> = if k == 3 { vec![-gap, gap] } else { vec![0.0] };
        let t = width(k);
        for off in offsets {
            if horizontal {
                let y0 = cy + off - t / 2.0;
                let (x0, x1) = if side == 0 {
                    (0.0, cx + vreach)
                } else {
                    (cx - vreach, w)
                };
                cv.rect(x0, y0, x1, y0 + t, 255);
            } else {
                let x0 = cx + off - t / 2.0;
                let (y0, y1) = if side == 2 {
                    (0.0, cy + hreach)
                } else {
                    (cy - hreach, h)
                };
                cv.rect(x0, y0, x0 + t, y1, 255);
            }
        }
    }
}

fn dashed(cv: &mut Canvas, cp: u32, light: f32, heavy: f32, cx: f32, cy: f32) {
    let (w, h) = (cv.w as f32, cv.h as f32);
    // (count, vertical, heavy)
    let (n, vertical, thick) = match cp {
        0x2504 => (3, false, false),
        0x2505 => (3, false, true),
        0x2506 => (3, true, false),
        0x2507 => (3, true, true),
        0x2508 => (4, false, false),
        0x2509 => (4, false, true),
        0x250a => (4, true, false),
        0x250b => (4, true, true),
        0x254c => (2, false, false),
        0x254d => (2, false, true),
        0x254e => (2, true, false),
        _ => (2, true, true),
    };
    let t = if thick { heavy } else { light };
    let len = if vertical { h } else { w };
    let step = len / n as f32;
    for i in 0..n {
        let a = i as f32 * step + step * 0.15;
        let b = (i + 1) as f32 * step - step * 0.15;
        if vertical {
            cv.rect(cx - t / 2.0, a, cx + t / 2.0, b, 255);
        } else {
            cv.rect(a, cy - t / 2.0, b, cy + t / 2.0, 255);
        }
    }
}

fn arc(cv: &mut Canvas, cp: u32, light: f32, cx: f32, cy: f32) {
    let (w, h) = (cv.w as f32, cv.h as f32);
    let r = (w / 2.0).min(h / 2.0);
    // The arc's circle centre sits diagonally off the cell centre, towards the open sides.
    let (sx, sy) = match cp {
        0x256d => (1.0, 1.0),
        0x256e => (-1.0, 1.0),
        0x256f => (-1.0, -1.0),
        _ => (1.0, -1.0),
    };
    let (ox, oy) = (cx + sx * r, cy + sy * r);
    let t = light;
    cv.shade(|x, y| {
        let (dx, dy) = (x - ox, y - oy);
        let in_quadrant = dx * sx <= 0.0 && dy * sy <= 0.0;
        in_quadrant && ((dx * dx + dy * dy).sqrt() - r).abs() <= t / 2.0
    });
    // Straight parts from the arc's ends to the cell edges.
    if sx > 0.0 {
        cv.rect(ox, cy - t / 2.0, w, cy + t / 2.0, 255);
    } else {
        cv.rect(0.0, cy - t / 2.0, ox, cy + t / 2.0, 255);
    }
    if sy > 0.0 {
        cv.rect(cx - t / 2.0, oy, cx + t / 2.0, h, 255);
    } else {
        cv.rect(cx - t / 2.0, 0.0, cx + t / 2.0, oy, 255);
    }
}

fn diagonal(cv: &mut Canvas, cp: u32, light: f32) {
    let (w, h) = (cv.w as f32, cv.h as f32);
    let len = (w * w + h * h).sqrt();
    let t = light / 2.0 + 0.25;
    let rising = |x: f32, y: f32| ((h - y) * w - x * h).abs() / len <= t;
    let falling = |x: f32, y: f32| (y * w - x * h).abs() / len <= t;
    match cp {
        0x2571 => cv.shade(rising),
        0x2572 => cv.shade(falling),
        _ => cv.shade(|x, y| rising(x, y) || falling(x, y)),
    }
}

fn draw_block(cv: &mut Canvas, cp: u32) {
    let (w, h) = (cv.w as f32, cv.h as f32);
    let (hw, hh) = ((w / 2.0).round(), (h / 2.0).round());
    match cp {
        0x2580 => cv.rect(0.0, 0.0, w, hh, 255),
        0x2581..=0x2588 => {
            let n = (cp - 0x2580) as f32;
            cv.rect(0.0, h - (h * n / 8.0).round(), w, h, 255);
        }
        0x2589..=0x258f => {
            let n = (0x2590 - cp) as f32;
            cv.rect(0.0, 0.0, (w * n / 8.0).round(), h, 255);
        }
        0x2590 => cv.rect(hw, 0.0, w, h, 255),
        0x2591 => cv.rect(0.0, 0.0, w, h, 64),
        0x2592 => cv.rect(0.0, 0.0, w, h, 128),
        0x2593 => cv.rect(0.0, 0.0, w, h, 191),
        0x2594 => cv.rect(0.0, 0.0, w, (h / 8.0).round().max(1.0), 255),
        0x2595 => cv.rect(w - (w / 8.0).round().max(1.0), 0.0, w, h, 255),
        _ => {
            // Quadrants: upper left, upper right, lower left, lower right.
            let q: [bool; 4] = match cp {
                0x2596 => [false, false, true, false],
                0x2597 => [false, false, false, true],
                0x2598 => [true, false, false, false],
                0x2599 => [true, false, true, true],
                0x259a => [true, false, false, true],
                0x259b => [true, true, true, false],
                0x259c => [true, true, false, true],
                0x259d => [false, true, false, false],
                0x259e => [false, true, true, false],
                _ => [false, true, true, true],
            };
            let boxes = [
                (0.0, 0.0, hw, hh),
                (hw, 0.0, w, hh),
                (0.0, hh, hw, h),
                (hw, hh, w, h),
            ];
            for (on, (x0, y0, x1, y1)) in q.iter().zip(boxes) {
                if *on {
                    cv.rect(x0, y0, x1, y1, 255);
                }
            }
        }
    }
}

fn draw_braille(cv: &mut Canvas, bits: u32) {
    let (w, h) = (cv.w as f32, cv.h as f32);
    // Dot order: 1 2 3 down the left, 4 5 6 down the right, then 7 and 8 at the bottom.
    let pos = [
        (0, 0),
        (0, 1),
        (0, 2),
        (1, 0),
        (1, 1),
        (1, 2),
        (0, 3),
        (1, 3),
    ];
    let r = (w / 4.0).min(h / 8.0) * 0.8;
    for (i, (col, row)) in pos.iter().enumerate() {
        if bits & (1 << i) == 0 {
            continue;
        }
        let x = w * (*col as f32 * 2.0 + 1.0) / 4.0;
        let y = h * (*row as f32 * 2.0 + 1.0) / 8.0;
        cv.shade(|px, py| (px - x).powi(2) + (py - y).powi(2) <= r * r);
    }
}

fn draw_powerline(cv: &mut Canvas, cp: u32, light: f32) {
    let (w, h) = (cv.w as f32, cv.h as f32);
    let hh = h / 2.0;
    match cp {
        0xe0b0 => cv.shade(|x, y| x <= w * (1.0 - (y - hh).abs() / hh)),
        0xe0b2 => cv.shade(|x, y| w - x <= w * (1.0 - (y - hh).abs() / hh)),
        0xe0b1 | 0xe0b3 => {
            let t = light / 2.0 + 0.25;
            let len = (w * w + hh * hh).sqrt();
            cv.shade(|x, y| {
                let x = if cp == 0xe0b3 { w - x } else { x };
                let dy = (y - hh).abs();
                ((hh - dy) * w - x * hh).abs() / len <= t
            });
        }
        0xe0b4 | 0xe0b5 => {
            let filled = cp == 0xe0b4;
            cv.shade(|x, y| {
                let d = (x / w).powi(2) + ((y - hh) / hh).powi(2);
                if filled {
                    d <= 1.0
                } else {
                    (d.sqrt() - 1.0).abs() * w <= light / 2.0 + 0.25
                }
            });
        }
        _ => {
            let filled = cp == 0xe0b6;
            cv.shade(|x, y| {
                let d = ((w - x) / w).powi(2) + ((y - hh) / hh).powi(2);
                if filled {
                    d <= 1.0
                } else {
                    (d.sqrt() - 1.0).abs() * w <= light / 2.0 + 0.25
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_meet_cell_edges() {
        let m = draw('─', 10, 20, 1.0).unwrap();
        let row: Vec<usize> = (0..20).filter(|y| m[y * 10] > 0).collect();
        assert_eq!(row.len(), 1);
        assert!(m[row[0] * 10 + 9] > 0);
        let m = draw('│', 10, 20, 1.0).unwrap();
        let col: Vec<usize> = (0..10).filter(|x| m[*x] > 0).collect();
        assert_eq!(col.len(), 1);
        assert!(m[19 * 10 + col[0]] > 0);
    }

    #[test]
    fn corners_join() {
        let m = draw('┌', 10, 20, 1.0).unwrap();
        // Right edge and bottom edge are drawn, left and top are not.
        assert!((0..20).any(|y| m[y * 10 + 9] > 0));
        assert!((0..10).any(|x| m[19 * 10 + x] > 0));
        assert!((0..20).all(|y| m[y * 10] == 0));
        assert!((0..10).all(|x| m[x] == 0));
    }

    #[test]
    fn every_sprite_draws() {
        for cp in (0x2500..=0x259f)
            .chain(0x2800..=0x28ff)
            .chain(0xe0b0..=0xe0b7)
        {
            let c = char::from_u32(cp).unwrap();
            let m = draw(c, 9, 19, 1.0).unwrap();
            if cp != 0x2800 {
                assert!(m.iter().any(|v| *v > 0), "{cp:x} is empty");
            }
        }
    }

    #[test]
    fn full_block_fills() {
        assert!(draw('█', 8, 16, 1.0).unwrap().iter().all(|v| *v == 255));
    }
}
