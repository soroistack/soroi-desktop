/// Three box blur passes approximate a gaussian with sigma near `radius`.
pub fn gaussian(data: &mut [f32], w: usize, h: usize, channels: usize, radius: usize) {
    if radius == 0 || w == 0 || h == 0 {
        return;
    }
    let mut tmp = vec![0f32; data.len()];
    for _ in 0..3 {
        box_pass(data, &mut tmp, w, h, channels, radius, true);
        box_pass(&tmp, data, w, h, channels, radius, false);
    }
}

/// One separable pass with a running sum. Edges repeat the border pixel.
fn box_pass(src: &[f32], dst: &mut [f32], w: usize, h: usize, ch: usize, r: usize, horizontal: bool) {
    let (len, lines) = if horizontal { (w, h) } else { (h, w) };
    let at = |line: usize, i: usize| if horizontal { (line * w + i) * ch } else { (i * w + line) * ch };
    let norm = 1.0 / (2 * r + 1) as f32;
    for line in 0..lines {
        for c in 0..ch {
            let px = |i: isize| src[at(line, i.clamp(0, len as isize - 1) as usize) + c];
            let mut sum: f32 = (-(r as isize)..=r as isize).map(px).sum();
            for i in 0..len {
                dst[at(line, i) + c] = sum * norm;
                sum += px(i as isize + r as isize + 1) - px(i as isize - r as isize);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_flat_areas_and_spreads_points() {
        let mut flat = vec![0.5f32; 16 * 16];
        gaussian(&mut flat, 16, 16, 1, 2);
        assert!(flat.iter().all(|v| (v - 0.5).abs() < 1e-4));

        let mut dot = vec![0f32; 21 * 21];
        dot[10 * 21 + 10] = 1.0;
        gaussian(&mut dot, 21, 21, 1, 2);
        let total: f32 = dot.iter().sum();
        assert!((total - 1.0).abs() < 1e-3);
        assert!(dot[10 * 21 + 10] < 0.2 && dot[10 * 21 + 13] > 0.0);
    }
}
