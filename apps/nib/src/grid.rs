//! The screen as a grid of cells, and the writer that sends only the changed cells to the terminal.

use std::io::Write;

use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use crate::color::{BOLD, ITALIC, Rgb, STRIKE, Style, UNDERCURL, UNDERLINE};

#[derive(Clone, PartialEq, Debug)]
pub struct Cell {
    pub ch: char,
    /// The rest of a character that needs more than one code point.
    pub extra: Option<Box<str>>,
    pub style: Style,
}

/// Marks the second half of a wide character.
const TAIL: char = '\0';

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
    pub fn inner(&self) -> Rect {
        Rect::new(self.x + 1, self.y + 1, self.w.saturating_sub(2), self.h.saturating_sub(2))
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

/// The end of `s` that fits in `max` columns, with `…` in front when it is cut.
pub fn fit_end(s: &str, max: usize) -> String {
    if text_width(s) <= max {
        return s.to_string();
    }
    let mut parts: Vec<&str> = Vec::new();
    let mut w = 0;
    for g in s.graphemes(true).rev() {
        if w + width(g) + 1 > max {
            break;
        }
        w += width(g);
        parts.push(g);
    }
    parts.push(if max > 0 { "…" } else { "" });
    parts.reverse();
    parts.concat()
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

    pub fn fill(&mut self, r: Rect, style: Style) {
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                self.set(x, y, ' ', style);
            }
        }
    }

    /// A rounded frame around `r`, with a title in the top edge.
    pub fn frame(&mut self, r: Rect, title: &str, border: Style, title_style: Style) {
        if r.w < 2 || r.h < 2 {
            return;
        }
        let (x2, y2) = (r.right() - 1, r.bottom() - 1);
        for x in r.x + 1..x2 {
            self.set(x, r.y, '─', border);
            self.set(x, y2, '─', border);
        }
        for y in r.y + 1..y2 {
            self.set(r.x, y, '│', border);
            self.set(x2, y, '│', border);
        }
        self.set(r.x, r.y, '╭', border);
        self.set(x2, r.y, '╮', border);
        self.set(r.x, y2, '╰', border);
        self.set(x2, y2, '╯', border);
        if !title.is_empty() && r.w > 6 {
            let t = format!(" {} ", fit(title, r.w - 6));
            let x = r.x + (r.w - text_width(&t)) / 2;
            self.put(x, r.y, &t, title_style, x2);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    Block,
    Bar,
    Underline,
}

/// Remembers what the terminal shows and writes the difference.
#[derive(Default)]
pub struct Screen {
    last: Option<Grid>,
    cursor: Option<(usize, usize, Shape)>,
    out: Vec<u8>,
}

impl Screen {
    /// Forgets the terminal's content, so the next draw writes everything.
    pub fn reset(&mut self) {
        self.last = None;
        self.cursor = None;
    }

    /// Writes what changed since the last draw.
    pub fn draw(
        &mut self,
        grid: Grid,
        cursor: Option<(usize, usize, Shape)>,
        to: &mut impl Write,
    ) -> std::io::Result<()> {
        self.out.clear();
        let same = self.last.as_ref().is_some_and(|l| l.w == grid.w && l.h == grid.h);
        if !same {
            self.out.extend_from_slice(b"\x1b[0m\x1b[2J");
            self.last = Some(Grid::new(grid.w, grid.h));
        }
        let last = self.last.as_ref().map(|l| l.cells.as_slice()).unwrap_or_default();
        let mut at: Option<(usize, usize)> = None;
        let mut style = Style::default();
        for y in 0..grid.h {
            for x in 0..grid.w {
                let i = y * grid.w + x;
                let c = &grid.cells[i];
                if last[i] == *c || c.ch == TAIL {
                    continue;
                }
                if at != Some((x, y)) {
                    let _ = write!(self.out, "\x1b[{};{}H", y + 1, x + 1);
                }
                if c.style != style {
                    sgr(&mut self.out, c.style);
                    style = c.style;
                }
                let mut b = [0; 4];
                self.out.extend_from_slice(c.ch.encode_utf8(&mut b).as_bytes());
                if let Some(e) = &c.extra {
                    self.out.extend_from_slice(e.as_bytes());
                }
                let wide = x + 1 < grid.w && grid.cells[i + 1].ch == TAIL;
                // The terminal can disagree about the width of a cluster, so the next cell gets its own position.
                at = (!wide && c.extra.is_none()).then_some((x + 1, y));
            }
        }
        if self.out.is_empty() && cursor == self.cursor {
            self.last = Some(grid);
            return Ok(());
        }
        if style != Style::default() {
            self.out.extend_from_slice(b"\x1b[0m");
        }
        to.write_all(b"\x1b[?2026h\x1b[?25l")?;
        to.write_all(&self.out)?;
        if let Some((x, y, shape)) = cursor {
            let n = match shape {
                Shape::Block => 2,
                Shape::Underline => 4,
                Shape::Bar => 6,
            };
            write!(to, "\x1b[{};{}H\x1b[{n} q\x1b[?25h", y + 1, x + 1)?;
        }
        to.write_all(b"\x1b[?2026l")?;
        to.flush()?;
        self.last = Some(grid);
        self.cursor = cursor;
        Ok(())
    }
}

fn sgr(out: &mut Vec<u8>, s: Style) {
    out.extend_from_slice(b"\x1b[0");
    for (bit, code) in [(BOLD, "1"), (ITALIC, "3"), (UNDERLINE, "4"), (UNDERCURL, "4:3"), (STRIKE, "9")] {
        if s.attrs & bit != 0 {
            let _ = write!(out, ";{code}");
        }
    }
    let mut color = |n: u8, c: Option<Rgb>| {
        if let Some(Rgb(r, g, b)) = c {
            let _ = if n == 58 { write!(out, ";58:2::{r}:{g}:{b}") } else { write!(out, ";{n};2;{r};{g};{b}") };
        }
    };
    color(38, s.fg);
    color(48, s.bg);
    color(58, s.sp);
    out.push(b'm');
}
