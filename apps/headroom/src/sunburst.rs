//! Sunburst layout: one ring per folder level around the focused folder. Angles start at the top
//! and run clockwise, in radians from 0 to TAU.

use std::f32::consts::TAU;

use crate::tree::{Id, Tree};

pub const RINGS: usize = 5;

/// Children below this angle merge into one "small items" segment per folder.
const MIN_ANGLE: f32 = 0.6 * TAU / 360.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Seg {
    /// None for a merged group of small items.
    pub node: Option<Id>,
    /// The folder the segment sits in.
    pub parent: Id,
    /// 0 is the ring next to the center.
    pub ring: usize,
    pub a0: f32,
    pub a1: f32,
    /// Items and bytes in a merged group.
    pub small: (u64, u64),
}

impl Seg {
    pub fn mid(&self) -> f32 {
        (self.a0 + self.a1) / 2.0
    }

    pub fn span(&self) -> f32 {
        self.a1 - self.a0
    }
}

pub fn layout(tree: &Tree, focus: Id) -> Vec<Seg> {
    let mut out = Vec::new();
    place(tree, focus, 0, 0.0, TAU, &mut out);
    out
}

fn place(tree: &Tree, dir: Id, ring: usize, a0: f32, a1: f32, out: &mut Vec<Seg>) {
    let total = tree.get(dir).size;
    if total == 0 || ring >= RINGS {
        return;
    }
    let span = a1 - a0;
    let mut a = a0;
    let mut small = (0u64, 0u64);
    for &c in tree.children(dir) {
        let n = tree.get(c);
        let s = span * (n.size as f64 / total as f64) as f32;
        if s < MIN_ANGLE {
            small.0 += 1;
            small.1 += n.size;
            continue;
        }
        out.push(Seg { node: Some(c), parent: dir, ring, a0: a, a1: a + s, small: (0, 0) });
        if n.is_dir() {
            place(tree, c, ring + 1, a, a + s, out);
        }
        a += s;
    }
    let s = span * (small.1 as f64 / total as f64) as f32;
    if small.0 > 0 && s >= MIN_ANGLE / 2.0 {
        out.push(Seg { node: None, parent: dir, ring, a0: a, a1: a + s, small });
    }
}

/// Angle of a point around the center: 0 at the top, growing clockwise. Screen y points down.
pub fn angle(dx: f32, dy: f32) -> f32 {
    let a = dx.atan2(-dy);
    if a < 0.0 { a + TAU } else { a }
}

/// Ring radii: the center disc, then RINGS rings of the same width.
#[derive(Clone, Copy, Debug)]
pub struct Radii {
    pub center: f32,
    pub ring: f32,
}

impl Radii {
    pub fn new(outer: f32) -> Radii {
        let center = outer * 0.24;
        Radii { center, ring: (outer - center) / RINGS as f32 }
    }

    pub fn inner(&self, ring: usize) -> f32 {
        self.center + self.ring * ring as f32
    }

    pub fn outer(&self, ring: usize) -> f32 {
        self.inner(ring + 1)
    }

    /// The ring under a distance from the center, if any.
    pub fn ring_at(&self, r: f32) -> Option<usize> {
        if r < self.center {
            return None;
        }
        let i = ((r - self.center) / self.ring) as usize;
        (i < RINGS).then_some(i)
    }
}

pub fn hit(segs: &[Seg], radii: Radii, dx: f32, dy: f32) -> Option<usize> {
    let ring = radii.ring_at((dx * dx + dy * dy).sqrt())?;
    let a = angle(dx, dy);
    segs.iter().position(|s| s.ring == ring && a >= s.a0 && a < s.a1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::{Kind, ROOT};
    use std::path::PathBuf;

    #[test]
    fn angles_run_clockwise_from_the_top() {
        assert!(angle(0.0, -1.0).abs() < 1e-6);
        assert!((angle(1.0, 0.0) - TAU / 4.0).abs() < 1e-6);
        assert!((angle(0.0, 1.0) - TAU / 2.0).abs() < 1e-6);
        assert!((angle(-1.0, 0.0) - 3.0 * TAU / 4.0).abs() < 1e-6);
    }

    #[test]
    fn small_children_merge() {
        let mut t = Tree::new(PathBuf::from("/x"));
        t.nodes[0].size = 0;
        let big = t.add(ROOT, "big", Kind::Dir, 0, 0);
        t.add(big, "inner", Kind::File, 500_000, 0);
        for i in 0..100 {
            t.add(ROOT, &format!("tiny{i}"), Kind::File, 10, 0);
        }
        t.finish();
        let segs = layout(&t, ROOT);
        assert_eq!(segs[0].node, Some(big));
        assert_eq!(segs[1].ring, 1);
        let small = segs.iter().find(|s| s.node.is_none()).unwrap();
        assert_eq!(small.small, (100, 1000));
        let r = Radii::new(100.0);
        let (dx, dy) = (0.0, -(r.inner(0) + 1.0));
        assert_eq!(hit(&segs, r, dx, dy), Some(0));
        assert_eq!(hit(&segs, r, 0.0, 0.0), None);
    }
}
