//! Selection helpers: Ctrl+arrow jumps, fill down and right, and paste. The web app has the same rules
//! (features/grid/selection.ts).

use crate::formula::Cell;
use crate::formula::address::{Area, MAX_COLS, MAX_ROWS, cell_name};
use crate::formula::refs::shift_formula;
use crate::model::Change;

pub type Pos = (u32, u32);

/// The anchor is the active cell. Shift with arrows or a click moves only the focus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: Pos,
    pub focus: Pos,
}

impl Selection {
    pub fn at(pos: Pos) -> Selection {
        Selection { anchor: pos, focus: pos }
    }

    pub fn area(&self) -> Area {
        Area {
            top: self.anchor.0.min(self.focus.0),
            bottom: self.anchor.0.max(self.focus.0),
            left: self.anchor.1.min(self.focus.1),
            right: self.anchor.1.max(self.focus.1),
        }
    }
}

pub fn clamp(row: i64, col: i64) -> Pos {
    (row.clamp(0, i64::from(MAX_ROWS) - 1) as u32, col.clamp(0, i64::from(MAX_COLS) - 1) as u32)
}

pub fn cells_in(a: Area) -> impl Iterator<Item = Pos> {
    (a.top..=a.bottom).flat_map(move |r| (a.left..=a.right).map(move |c| (r, c)))
}

/// Ctrl+arrow, like other spreadsheets: inside a block of filled cells it goes to the block's end,
/// from an empty cell or a block's end it goes to the next filled cell, else to the edge.
pub fn jump(from: Pos, dr: i64, dc: i64, has: impl Fn(Pos) -> bool, last: Pos) -> Pos {
    let step = |p: Pos| clamp(i64::from(p.0) + dr, i64::from(p.1) + dc);
    let at_edge = |p: Pos| {
        (dr < 0 && p.0 == 0) || (dc < 0 && p.1 == 0) || (dr > 0 && p.0 >= last.0) || (dc > 0 && p.1 >= last.1)
    };
    let mut pos = from;
    if at_edge(pos) {
        return pos;
    }
    let next = step(pos);
    if has(pos) && has(next) {
        pos = next;
        while !at_edge(pos) && has(step(pos)) {
            pos = step(pos);
        }
        return pos;
    }
    pos = next;
    while !at_edge(pos) && !has(pos) {
        pos = step(pos);
    }
    pos
}

/// Ctrl+D and Ctrl+R: copy the first row (or column) of the area into the rest, with references moved.
/// A one-line area copies the line before it.
pub fn fill(a: Area, down: bool, get: impl Fn(Pos) -> Option<Cell>) -> Vec<Change> {
    let single = if down { a.top == a.bottom } else { a.left == a.right };
    let first = if down { a.top } else { a.left };
    let source = if single { i64::from(first) - 1 } else { i64::from(first) };
    if source < 0 {
        return Vec::new();
    }
    let source = source as u32;
    cells_in(a)
        .filter(|&(r, c)| (if down { r } else { c }) != source)
        .map(|(r, c)| {
            let from = if down { (source, c) } else { (r, source) };
            let cell = get(from).unwrap_or_default();
            let input = shift_formula(&cell.input, i64::from(r) - i64::from(from.0), i64::from(c) - i64::from(from.1));
            Change { row: r, col: c, cell: Cell { input, bold: cell.bold } }
        })
        .collect()
}

/// The changes of a paste at the target area. A block copied here keeps its formulas, moved by the
/// distance; text from elsewhere is typed in as is. A single cell fills the whole target area.
pub fn paste(target: Area, rows: &[Vec<Option<Cell>>], origin: Option<Pos>) -> Vec<Change> {
    let height = rows.len() as u32;
    let width = rows.iter().map(Vec::len).max().unwrap_or(0) as u32;
    if height == 0 || width == 0 {
        return Vec::new();
    }
    let tile = height == 1 && width == 1;
    let bottom = if tile { target.bottom } else { target.top + height - 1 }.min(MAX_ROWS - 1);
    let right = if tile { target.right } else { target.left + width - 1 }.min(MAX_COLS - 1);
    let mut out = Vec::new();
    for row in target.top..=bottom {
        for col in target.left..=right {
            let (r, c) = if tile { (0, 0) } else { (row - target.top, col - target.left) };
            let cell = rows.get(r as usize).and_then(|l| l.get(c as usize)).cloned().flatten().unwrap_or_default();
            let input = match origin {
                Some(o) => shift_formula(
                    &cell.input,
                    i64::from(row) - i64::from(o.0 + r),
                    i64::from(col) - i64::from(o.1 + c),
                ),
                None => cell.input,
            };
            out.push(Change { row, col, cell: Cell { input, bold: cell.bold } });
        }
    }
    out
}

/// A reference added to the formula by a click, a drag or an arrow key. It starts at byte `at`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picked {
    pub at: usize,
    pub anchor: Pos,
    pub focus: Pos,
}

/// "B2", or "B2:D8" with the top left cell first, whatever way the drag went.
pub fn ref_text(anchor: Pos, focus: Pos) -> String {
    let a = Selection { anchor, focus }.area();
    let start = cell_name(a.top, a.left);
    if a.top == a.bottom && a.left == a.right { start } else { format!("{start}:{}", cell_name(a.bottom, a.right)) }
}

/// The picked reference while it is still the end of the text.
pub fn live_pick(text: &str, picked: Option<Picked>) -> Option<Picked> {
    picked.filter(|p| text.get(p.at..) == Some(ref_text(p.anchor, p.focus).as_str()))
}

/// Where a picked address goes in the formula being typed, or None when a click ends the edit.
/// Like other spreadsheets, it goes after an operator, or over a just-picked reference.
pub fn pick_at(text: &str, picked: Option<Picked>) -> Option<usize> {
    if !text.starts_with('=') {
        return None;
    }
    if let Some(p) = live_pick(text, picked) {
        return Some(p.at);
    }
    text.trim_end().ends_with(['=', '(', ',', ';', ':', '+', '-', '*', '/', '^', '&', '<', '>']).then_some(text.len())
}

/// Puts a cell into the formula. With `extend`, the just-picked reference grows into a range that
/// reaches the cell (a drag or Shift). None when the text has no place for a reference.
pub fn pick_cell(text: &str, picked: Option<Picked>, pos: Pos, extend: bool) -> Option<(String, Picked)> {
    let next = match live_pick(text, picked) {
        Some(live) if extend => Picked { focus: pos, ..live },
        _ => Picked { at: pick_at(text, picked)?, anchor: pos, focus: pos },
    };
    Some((format!("{}{}", &text[..next.at], ref_text(next.anchor, next.focus)), next))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(s: &str) -> Option<Cell> {
        Some(Cell { input: s.into(), bold: false })
    }

    #[test]
    fn jumps_like_other_spreadsheets() {
        let filled = [(0, 0), (1, 0), (2, 0), (6, 0)];
        let has = |p: Pos| filled.contains(&p);
        assert_eq!(jump((0, 0), 1, 0, has, (6, 0)), (2, 0));
        assert_eq!(jump((2, 0), 1, 0, has, (6, 0)), (6, 0));
        assert_eq!(jump((6, 0), -1, 0, has, (6, 0)), (2, 0));
    }

    #[test]
    fn fills_down_with_moved_references() {
        let a = Area { top: 0, bottom: 2, left: 1, right: 1 };
        let out = fill(a, true, |p| (p == (0, 1)).then(|| Cell { input: "=A1*2".into(), bold: true }).or(None));
        assert_eq!(out.iter().map(|c| c.cell.input.as_str()).collect::<Vec<_>>(), ["=A2*2", "=A3*2"]);
        assert!(out.iter().all(|c| c.cell.bold));
    }

    #[test]
    fn pastes_blocks_and_tiles_one_cell() {
        let block = vec![vec![cell("1"), cell("=A1+1")]];
        let out = paste(Area::cell(4, 0), &block, Some((0, 0)));
        assert_eq!(out[1].cell.input, "=A5+1");
        let one = vec![vec![cell("x")]];
        assert_eq!(paste(Area { top: 0, bottom: 1, left: 0, right: 1 }, &one, None).len(), 4);
    }

    #[test]
    fn picks_after_operators_and_grows_ranges() {
        assert_eq!(pick_at("=", None), Some(1));
        assert_eq!(pick_at("=A1+ ", None), Some(5));
        assert_eq!(pick_at("=B2", None), None);
        assert_eq!(pick_at("12+", None), None);
        let (text, p) = pick_cell("=SUM(", None, (7, 3), false).unwrap();
        assert_eq!(text, "=SUM(D8");
        assert_eq!(pick_at(&text, Some(p)), Some(5));
        let (text, p) = pick_cell(&text, Some(p), (1, 1), true).unwrap();
        assert_eq!(text, "=SUM(B2:D8");
        let (text, _) = pick_cell(&text, Some(p), (0, 0), false).unwrap();
        assert_eq!(text, "=SUM(A1");
        assert_eq!(pick_at("=SUM(B2:D8*2", Some(p)), None);
        assert!(pick_cell("=A1", None, (0, 1), true).is_none());
    }
}
