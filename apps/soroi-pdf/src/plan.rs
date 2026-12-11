//! The changes to an open PDF before it is saved, with undo and redo. Like the web app's EditPlan.
//!
//! Positions are in the page's display space: points, origin at the top left, y going down, as the
//! page shows before the person turns it here. So a later turn keeps markups in place.

use std::collections::BTreeMap;

pub type Rgb = [u8; 3];
/// x, y, width, height.
pub type Rect = [f32; 4];
pub type Pt = [f32; 2];

pub const HIGHLIGHTS: [Rgb; 4] = [[0xff, 0xd4, 0x00], [0x7c, 0xe3, 0x8b], [0x7c, 0xc7, 0xff], [0xff, 0x8f, 0xb1]];
pub const INKS: [Rgb; 4] = [[0xd9, 0x30, 0x25], [0x1a, 0x73, 0xe8], [0x18, 0x80, 0x38], [0x20, 0x21, 0x24]];
pub const NOTE_SIZE: f32 = 20.0;
pub const TEXT_SIZE: f32 = 14.0;
pub const INK_WIDTH: f32 = 2.0;

/// A page of a source PDF. Source 0 is the open file; others were added with "Add pages".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PageKey {
    pub source: u32,
    pub index: u32,
}

/// One page of the result, in order. `rotate` (0, 90, 180, 270) turns it clockwise on top of its own rotation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageRef {
    pub key: PageKey,
    pub rotate: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Highlight { rects: Vec<Rect>, color: Rgb },
    Ink { points: Vec<Pt>, color: Rgb, width: f32 },
    /// `at` is the top left of the first line. `rotate` keeps the text upright on a page that was
    /// turned when it was added.
    Text { at: Pt, text: String, size: f32, color: Rgb, rotate: i32 },
    /// A sticky note: a /Text annotation with its icon's top left at `at`.
    Note { at: Pt, text: String },
}

impl Kind {
    /// Moves the markup by `d` points.
    pub fn shift(&mut self, d: Pt) {
        let mv = |p: &mut Pt| {
            p[0] += d[0];
            p[1] += d[1];
        };
        match self {
            Kind::Highlight { rects, .. } => rects.iter_mut().for_each(|r| {
                r[0] += d[0];
                r[1] += d[1];
            }),
            Kind::Ink { points, .. } => points.iter_mut().for_each(mv),
            Kind::Text { at, .. } | Kind::Note { at, .. } => mv(at),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Markup {
    pub id: u64,
    pub page: PageKey,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FieldValue {
    Text(String),
    Checked(bool),
    /// The export value of the radio button that is on.
    Choice(String),
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Plan {
    pub pages: Vec<PageRef>,
    pub markups: Vec<Markup>,
    /// Form values by field name. Only fields the person changed.
    pub fields: BTreeMap<String, FieldValue>,
}

pub fn normal_angle(a: i32) -> i32 {
    a.rem_euclid(360)
}

impl Plan {
    /// The plan that keeps every page of the open file as it is.
    pub fn empty(pages: u32) -> Plan {
        Plan { pages: (0..pages).map(|index| PageRef { key: PageKey { source: 0, index }, rotate: 0 }).collect(), ..Default::default() }
    }

    pub fn has_changes(&self) -> bool {
        !self.markups.is_empty()
            || !self.fields.is_empty()
            || self.pages.iter().enumerate().any(|(at, p)| p.key.source != 0 || p.key.index as usize != at || normal_angle(p.rotate) != 0)
    }

    pub fn markup(&self, id: u64) -> Option<&Markup> {
        self.markups.iter().find(|m| m.id == id)
    }

    pub fn markups_on(&self, key: PageKey) -> impl Iterator<Item = &Markup> {
        self.markups.iter().filter(move |m| m.page == key)
    }

    pub fn next_id(&self) -> u64 {
        self.markups.iter().map(|m| m.id).max().unwrap_or(0) + 1
    }

    pub fn rotate(&mut self, pages: &[usize], by: i32) {
        for &i in pages {
            if let Some(p) = self.pages.get_mut(i) {
                p.rotate = normal_angle(p.rotate + by);
            }
        }
    }

    /// Removes pages from the result. Their markups stay in the plan but are not written.
    pub fn delete(&mut self, pages: &[usize]) {
        let mut i = 0;
        self.pages.retain(|_| {
            let keep = !pages.contains(&i);
            i += 1;
            keep
        });
    }

    /// Moves `pages` (in their current order) so they start at `to`, an index in the list before the move.
    /// Returns the new indexes of the moved pages.
    pub fn move_pages(&mut self, pages: &[usize], to: usize) -> Vec<usize> {
        let mut sorted: Vec<usize> = pages.iter().copied().filter(|&i| i < self.pages.len()).collect();
        sorted.sort_unstable();
        sorted.dedup();
        let moved: Vec<PageRef> = sorted.iter().map(|&i| self.pages[i]).collect();
        let before = sorted.iter().filter(|&&i| i < to).count();
        let mut rest: Vec<PageRef> = self.pages.iter().enumerate().filter(|(i, _)| !sorted.contains(i)).map(|(_, p)| *p).collect();
        let at = to.saturating_sub(before).min(rest.len());
        rest.splice(at..at, moved.iter().copied());
        self.pages = rest;
        (at..at + moved.len()).collect()
    }

    pub fn append_source(&mut self, source: u32, pages: u32) {
        self.pages.extend((0..pages).map(|index| PageRef { key: PageKey { source, index }, rotate: 0 }));
    }
}

/// Undo and redo over whole plans. A plan is small, so snapshots are simpler than diffs.
#[derive(Debug, Default)]
pub struct History {
    pub plan: Plan,
    undo: Vec<Plan>,
    redo: Vec<Plan>,
}

impl History {
    pub fn new(plan: Plan) -> History {
        History { plan, undo: Vec::new(), redo: Vec::new() }
    }

    /// Changes the plan as one undo step. A change that changes nothing adds no step.
    pub fn change(&mut self, f: impl FnOnce(&mut Plan)) {
        let before = self.plan.clone();
        f(&mut self.plan);
        if self.plan != before {
            self.undo.push(before);
            self.redo.clear();
        }
    }

    /// Changes the plan without an undo step, for typing into a note or a field that already has one.
    pub fn amend(&mut self, f: impl FnOnce(&mut Plan)) {
        f(&mut self.plan);
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        let Some(p) = self.undo.pop() else { return false };
        self.redo.push(std::mem::replace(&mut self.plan, p));
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(p) = self.redo.pop() else { return false };
        self.undo.push(std::mem::replace(&mut self.plan, p));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(p: &Plan) -> Vec<u32> {
        p.pages.iter().map(|r| r.key.index).collect()
    }

    #[test]
    fn moves_pages_like_a_drag() {
        let mut p = Plan::empty(5);
        assert_eq!(p.move_pages(&[3], 1), vec![1]);
        assert_eq!(order(&p), vec![0, 3, 1, 2, 4]);
        let mut p = Plan::empty(5);
        assert_eq!(p.move_pages(&[0, 1], 4), vec![2, 3]);
        assert_eq!(order(&p), vec![2, 3, 0, 1, 4]);
        let mut p = Plan::empty(3);
        assert_eq!(p.move_pages(&[0], 3), vec![2]);
        assert_eq!(order(&p), vec![1, 2, 0]);
    }

    #[test]
    fn knows_when_it_changed() {
        let mut p = Plan::empty(2);
        assert!(!p.has_changes());
        p.rotate(&[1], 90);
        assert!(p.has_changes());
        p.rotate(&[1], 270);
        assert!(!p.has_changes());
        p.delete(&[0]);
        assert!(p.has_changes());
    }

    #[test]
    fn undo_and_redo() {
        let mut h = History::new(Plan::empty(2));
        h.change(|p| p.rotate(&[0], 90));
        h.change(|_| {});
        assert!(h.undo());
        assert!(!h.plan.has_changes());
        assert!(!h.undo());
        assert!(h.redo());
        assert_eq!(h.plan.pages[0].rotate, 90);
    }
}
