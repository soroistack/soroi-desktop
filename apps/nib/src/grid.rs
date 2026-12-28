//! The text of a window as a grid of cells.

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::color::{Rgb, Style};

#[derive(Clone, PartialEq, Debug)]
pub struct Cell {
    pub ch: char,
    /// The rest of a character that needs more than one code point.
    pub extra: Option<Box<str>>,
    pub style: Style,
}

/// Marks the second half of a wide character.
pub const TAIL: char = '\0';

impl Default for Cell {
    fn default() -> Self {
        Cell { ch: ' ', extra: None, style: Style::default() }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

impl Rect {
    pub fn new(x: usize, y: usize, w: usize, h: usize) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn has(&self, x: usize, y: usize) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
    pub fn right(&self) -> usize {
        self.x + self.w
    }
    pub fn bottom(&self) -> usize {
        self.y + self.h
    }
}

/// The columns a character cluster takes. Control characters show as `^X`.
pub fn width(g: &str) -> usize {
    let b = g.as_bytes();
    if b.len() == 1 {
        return if b[0] < 32 || b[0] == 127 { 2 } else { 1 };
    }
    g.width().clamp(1, 2)
}

pub fn text_width(s: &str) -> usize {
    if s.is_ascii() { s.len() } else { s.graphemes(true).map(width).sum() }
}

/// The start of `s` that fits in `max` columns, with `…` when it is cut.
pub fn fit(s: &str, max: usize) -> String {
    if text_width(s) <= max {
        return s.to_string();
    }
    let mut out = String::new();
    let mut w = 0;
    for g in s.graphemes(true) {
        if w + width(g) + 1 > max {
            break;
        }
        w += width(g);
        out.push_str(g);
    }
    if max > 0 {
        out.push('…');
    }
    out
}

pub struct Grid {
    pub w: usize,
    pub h: usize,
    pub cells: Vec<Cell>,
}

impl Grid {
    pub fn new(w: usize, h: usize) -> Grid {
        Grid { w, h, cells: vec![Cell::default(); w * h] }
    }

    pub fn cell(&mut self, x: usize, y: usize) -> Option<&mut Cell> {
        if x < self.w && y < self.h { self.cells.get_mut(y * self.w + x) } else { None }
    }

    pub fn set(&mut self, x: usize, y: usize, ch: char, style: Style) {
        if let Some(c) = self.cell(x, y) {
            *c = Cell { ch, extra: None, style };
        }
    }

    /// Writes one character cluster and gives the column after it.
    pub fn put_one(&mut self, x: usize, y: usize, g: &str, style: Style) -> usize {
        let w = width(g);
        let b = g.as_bytes();
        if w == 2 && b.len() == 1 {
            self.set(x, y, '^', style);
            self.set(x + 1, y, if b[0] == 127 { '?' } else { (b[0] + 64) as char }, style);
            return x + 2;
        }
        let mut chars = g.chars();
        let ch = chars.next().unwrap_or(' ');
        let rest = chars.as_str();
        if let Some(c) = self.cell(x, y) {
            *c = Cell { ch, extra: (!rest.is_empty()).then(|| rest.into()), style };
        }
        if w == 2 {
            self.set(x + 1, y, TAIL, style);
        }
        x + w
    }

    /// Writes `s` up to the column `end` and gives the column after it.
    pub fn put(&mut self, mut x: usize, y: usize, s: &str, style: Style, end: usize) -> usize {
        for g in s.graphemes(true) {
            if x + width(g) > end {
                break;
            }
            x = self.put_one(x, y, g, style);
        }
        x
    }

    /// Colours the background of cells that have none.
    pub fn tint(&mut self, r: Rect, bg: Rgb) {
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                if let Some(c) = self.cell(x, y) {
                    c.style.bg = c.style.bg.or(Some(bg));
                }
            }
        }
    }

    pub fn fill(&mut self, r: Rect, style: Style) {
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                self.set(x, y, ' ', style);
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    Block,
    Bar,
    Underline,
}
