//! Tabs and splits. A tab is a tree: leaves are panes, inner nodes split their space in two.

use eframe::egui::{Rect, pos2};

use crate::actions::SplitDir;

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Leaf(u64),
    Split {
        dir: SplitDir,
        ratio: f32,
        a: Box<Node>,
        b: Box<Node>,
    },
}

pub struct Tab {
    pub root: Node,
    pub focus: u64,
    pub zoom: bool,
}

/// A gap between two panes that can be dragged. `path` leads from the root to the split.
#[derive(Clone, Debug)]
pub struct Divider {
    pub rect: Rect,
    pub dir: SplitDir,
    pub path: Vec<bool>,
    /// The space both sides share, to turn a drag into a ratio.
    pub span: Rect,
}

impl Node {
    pub fn panes(&self, out: &mut Vec<u64>) {
        match self {
            Node::Leaf(id) => out.push(*id),
            Node::Split { a, b, .. } => {
                a.panes(out);
                b.panes(out);
            }
        }
    }

    /// Places every pane. `gap` is the space between panes.
    pub fn layout(
        &self,
        r: Rect,
        gap: f32,
        path: &mut Vec<bool>,
        out: &mut Vec<(u64, Rect)>,
        divs: &mut Vec<Divider>,
    ) {
        match self {
            Node::Leaf(id) => out.push((*id, r)),
            Node::Split { dir, ratio, a, b } => {
                let (ra, rb, d) = split_rect(r, *dir, *ratio, gap);
                path.push(false);
                a.layout(ra, gap, path, out, divs);
                path.pop();
                divs.push(Divider {
                    rect: d,
                    dir: *dir,
                    path: path.clone(),
                    span: r,
                });
                path.push(true);
                b.layout(rb, gap, path, out, divs);
                path.pop();
            }
        }
    }

    /// Replaces the leaf `id` with a split of it and `new`.
    pub fn split(&mut self, id: u64, new: u64, dir: SplitDir) -> bool {
        match self {
            Node::Leaf(x) if *x == id => {
                *self = Node::Split {
                    dir,
                    ratio: 0.5,
                    a: Box::new(Node::Leaf(id)),
                    b: Box::new(Node::Leaf(new)),
                };
                true
            }
            Node::Leaf(_) => false,
            Node::Split { a, b, .. } => a.split(id, new, dir) || b.split(id, new, dir),
        }
    }

    /// Removes a pane; its sibling takes the space. Returns false when it was the last one.
    pub fn remove(&mut self, id: u64) -> bool {
        match self {
            Node::Leaf(x) => *x != id,
            Node::Split { a, b, .. } => {
                if **a == Node::Leaf(id) {
                    *self = (**b).clone();
                    return true;
                }
                if **b == Node::Leaf(id) {
                    *self = (**a).clone();
                    return true;
                }
                a.remove(id);
                b.remove(id);
                true
            }
        }
    }

    pub fn set_ratio(&mut self, path: &[bool], ratio: f32) {
        if let Node::Split { ratio: r, a, b, .. } = self {
            match path.split_first() {
                None => *r = ratio.clamp(0.1, 0.9),
                Some((false, rest)) => a.set_ratio(rest, ratio),
                Some((true, rest)) => b.set_ratio(rest, ratio),
            }
        }
    }
}

fn split_rect(r: Rect, dir: SplitDir, ratio: f32, gap: f32) -> (Rect, Rect, Rect) {
    match dir {
        SplitDir::Right => {
            let x = (r.min.x + (r.width() - gap) * ratio).round();
            (
                Rect::from_min_max(r.min, pos2(x, r.max.y)),
                Rect::from_min_max(pos2(x + gap, r.min.y), r.max),
                Rect::from_min_max(pos2(x, r.min.y), pos2(x + gap, r.max.y)),
            )
        }
        SplitDir::Down => {
            let y = (r.min.y + (r.height() - gap) * ratio).round();
            (
                Rect::from_min_max(r.min, pos2(r.max.x, y)),
                Rect::from_min_max(pos2(r.min.x, y + gap), r.max),
                Rect::from_min_max(pos2(r.min.x, y), pos2(r.max.x, y + gap)),
            )
        }
    }
}

impl Tab {
    pub fn new(id: u64) -> Tab {
        Tab {
            root: Node::Leaf(id),
            focus: id,
            zoom: false,
        }
    }

    pub fn panes(&self) -> Vec<u64> {
        let mut v = Vec::new();
        self.root.panes(&mut v);
        v
    }

    pub fn layout(&self, r: Rect, gap: f32) -> (Vec<(u64, Rect)>, Vec<Divider>) {
        if self.zoom {
            return (vec![(self.focus, r)], Vec::new());
        }
        let mut out = Vec::new();
        let mut divs = Vec::new();
        self.root
            .layout(r, gap, &mut Vec::new(), &mut out, &mut divs);
        (out, divs)
    }

    /// The next or previous pane in reading order.
    pub fn cycle(&mut self, step: i32) {
        let v = self.panes();
        if let Some(i) = v.iter().position(|p| *p == self.focus) {
            let n = v.len() as i32;
            self.focus = v[((i as i32 + step).rem_euclid(n)) as usize];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_and_remove() {
        let mut t = Tab::new(1);
        assert!(t.root.split(1, 2, SplitDir::Right));
        assert!(t.root.split(2, 3, SplitDir::Down));
        assert_eq!(t.panes(), vec![1, 2, 3]);
        let (rects, divs) = t.layout(Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 50.0)), 2.0);
        assert_eq!(rects.len(), 3);
        assert_eq!(divs.len(), 2);
        // No overlap and the gap between the first two.
        assert_eq!(rects[0].1.max.x, 49.0);
        assert_eq!(rects[1].1.min.x, 51.0);
        t.root.remove(2);
        assert_eq!(t.panes(), vec![1, 3]);
        assert!(!Node::Leaf(1).remove(1));
    }

    #[test]
    fn ratio_follows_path() {
        let mut t = Tab::new(1);
        t.root.split(1, 2, SplitDir::Right);
        t.root.split(2, 3, SplitDir::Down);
        t.root.set_ratio(&[true], 0.25);
        let Node::Split { b, .. } = &t.root else {
            panic!()
        };
        let Node::Split { ratio, .. } = **b else {
            panic!()
        };
        assert_eq!(ratio, 0.25);
    }
}
