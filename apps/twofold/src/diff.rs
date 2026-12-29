//! Finds the parts of two pictures that differ, for changes without a marked place.

/// Pixels in one step of the search. Small enough for one letter.
const CELL: usize = 8;
/// A difference in a color that the eye does not see, such as from another font smoothing.
const SAME: u8 = 20;
/// Parts closer than this many cells become one.
const REACH: usize = 3;
const MOST: usize = 24;

#[derive(Debug, PartialEq)]
pub enum Difference {
    None,
    /// Left, top, width and height, as parts of the picture from 0 to 1.
    Parts(Vec<[f32; 4]>),
    /// Boxes would only cover the picture.
    Everything,
}

/// The pictures have four bytes for each pixel. With different sizes, only the part that both have is compared.
pub fn find(a: (&[u8], [usize; 2]), b: (&[u8], [usize; 2])) -> Difference {
    let (width, height) = (a.1[0].min(b.1[0]), a.1[1].min(b.1[1]));
    let (columns, rows) = (width.div_ceil(CELL), height.div_ceil(CELL));
    let mut cells = vec![false; columns * rows];
    for y in 0..height {
        let row = |(data, size): (&[u8], [usize; 2])| data[y * size[0] * 4..][..width * 4].to_vec();
        let (one, two) = (row(a), row(b));
        if one == two {
            continue;
        }
        for (x, (p, q)) in one.as_chunks::<4>().0.iter().zip(two.as_chunks::<4>().0).enumerate() {
            cells[y / CELL * columns + x / CELL] |= (0..3).any(|i| p[i].abs_diff(q[i]) > SAME);
        }
    }
    let changed = cells.iter().filter(|c| **c).count();
    if changed == 0 {
        return Difference::None;
    }
    if changed * 10 > cells.len() * 6 {
        return Difference::Everything;
    }
    let mut parts = groups(&mut cells, columns, rows);
    parts.sort_by_key(|[x0, y0, x1, y1]| std::cmp::Reverse((x1 - x0) * (y1 - y0)));
    parts.truncate(MOST);
    let part = |[x0, y0, x1, y1]: [usize; 4]| {
        let (left, top) = ((x0 * CELL) as f32, (y0 * CELL) as f32);
        let (right, bottom) = (((x1 * CELL).min(width)) as f32, ((y1 * CELL).min(height)) as f32);
        let (w, h) = (width as f32, height as f32);
        [left / w, top / h, (right - left) / w, (bottom - top) / h]
    };
    Difference::Parts(parts.into_iter().map(part).collect())
}

/// The frames around cells that are close to each other, in cells.
fn groups(cells: &mut [bool], columns: usize, rows: usize) -> Vec<[usize; 4]> {
    let mut groups: Vec<[usize; 4]> = Vec::new();
    for start in 0..cells.len() {
        if !std::mem::take(&mut cells[start]) {
            continue;
        }
        let (x, y) = (start % columns, start / columns);
        let mut frame = [x, y, x + 1, y + 1];
        let mut open = vec![(x, y)];
        while let Some((x, y)) = open.pop() {
            frame = [frame[0].min(x), frame[1].min(y), frame[2].max(x + 1), frame[3].max(y + 1)];
            for y in y.saturating_sub(REACH)..(y + REACH + 1).min(rows) {
                for x in x.saturating_sub(REACH)..(x + REACH + 1).min(columns) {
                    if std::mem::take(&mut cells[y * columns + x]) {
                        open.push((x, y));
                    }
                }
            }
        }
        groups.push(frame);
    }
    // A part can lie in the empty middle of a larger one.
    let mut at = 0;
    while at < groups.len() {
        let [x0, y0, x1, y1] = groups[at];
        let touches = |g: &[usize; 4]| g[0] < x1 && x0 < g[2] && g[1] < y1 && y0 < g[3];
        match (0..groups.len()).find(|&other| other != at && touches(&groups[other])) {
            Some(other) => {
                let g = groups[other];
                groups[at] = [x0.min(g[0]), y0.min(g[1]), x1.max(g[2]), y1.max(g[3])];
                groups.swap_remove(other);
                at = 0;
            }
            None => at += 1,
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: [usize; 2] = [400, 200];

    fn picture(blocks: &[[usize; 4]]) -> Vec<u8> {
        let mut rgba = vec![255; SIZE[0] * SIZE[1] * 4];
        for &[x, y, w, h] in blocks {
            for y in y..y + h {
                rgba[(y * SIZE[0] + x) * 4..][..w * 4].fill(0);
            }
        }
        rgba
    }

    fn compare(a: &[[usize; 4]], b: &[[usize; 4]]) -> Difference {
        find((&picture(a), SIZE), (&picture(b), SIZE))
    }

    #[test]
    fn two_far_changes_are_two_parts_and_close_ones_are_one() {
        assert_eq!(compare(&[[8, 8, 16, 16]], &[[8, 8, 16, 16]]), Difference::None);
        let Difference::Parts(parts) = compare(&[], &[[8, 8, 16, 16], [304, 104, 40, 16]]) else { panic!() };
        assert_eq!(parts, [[0.76, 0.52, 0.1, 0.08], [0.02, 0.04, 0.04, 0.08]]);
        let Difference::Parts(parts) = compare(&[], &[[8, 8, 16, 16], [32, 8, 16, 16]]) else { panic!() };
        assert_eq!(parts, [[0.02, 0.04, 0.1, 0.08]]);
        assert_eq!(compare(&[], &[[0, 0, 400, 180]]), Difference::Everything);
    }

    #[test]
    fn pictures_with_other_sizes_are_compared_where_both_exist() {
        let small = vec![255; 100 * 50 * 4];
        assert_eq!(find((&small, [100, 50]), (&picture(&[[200, 8, 16, 16]]), SIZE)), Difference::None);
    }
}
