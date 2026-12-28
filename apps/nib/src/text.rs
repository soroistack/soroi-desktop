//! The lines of a file, positions in them, and the undo history.

use unicode_segmentation::{GraphemeCursor, UnicodeSegmentation};

use crate::grid::width;

/// A place in a file. `col` counts bytes and is always at the start of a character cluster.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default, Hash)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}

pub fn pos(line: usize, col: usize) -> Pos {
    Pos { line, col }
}

impl Pos {
    /// Where this place is after the text from `start` to `old_end` became text that ends at `new_end`.
    pub fn shift(self, start: Pos, old_end: Pos, new_end: Pos) -> Pos {
        if self < start {
            self
        } else if self < old_end {
            self.min(new_end)
        } else if self.line == old_end.line {
            pos(new_end.line, new_end.col + self.col - old_end.col)
        } else {
            pos(self.line + new_end.line - old_end.line, self.col)
        }
    }
}

/// The start of the next cluster in `s` after `col`.
pub fn next_col(s: &str, col: usize) -> usize {
    let b = s.as_bytes();
    if col + 1 < b.len() && b[col].is_ascii() && b[col + 1].is_ascii() {
        return col + 1;
    }
    if col >= s.len() {
        return s.len();
    }
    GraphemeCursor::new(col, s.len(), true).next_boundary(s, 0).ok().flatten().unwrap_or(s.len())
}

/// The start of the cluster in `s` before `col`.
pub fn prev_col(s: &str, col: usize) -> usize {
    let b = s.as_bytes();
    if col >= 2 && col <= b.len() && b[col - 1].is_ascii() && b[col - 2].is_ascii() {
        return col - 1;
    }
    if col == 0 {
        return 0;
    }
    GraphemeCursor::new(col.min(s.len()), s.len(), true).prev_boundary(s, 0).ok().flatten().unwrap_or(0)
}

/// The start of the last cluster, where the cursor stands at the end of a line in normal mode.
pub fn last_col(s: &str) -> usize {
    prev_col(s, s.len())
}

/// Only printable ASCII: each byte is one column.
fn plain(b: &[u8]) -> bool {
    b.chunks(64).all(|c| c.iter().fold(true, |ok, b| ok & (0x20..0x7f).contains(b)))
}

/// The screen column of a byte column.
pub fn to_vis(s: &str, col: usize, tab: usize) -> usize {
    let to = col.min(s.len());
    if plain(&s.as_bytes()[..to]) {
        return to;
    }
    let mut v = 0;
    for (i, g) in s.grapheme_indices(true) {
        if i >= col {
            break;
        }
        v += if g == "\t" { tab - v % tab } else { width(g) };
    }
    v
}

/// The byte column of the cluster that covers a screen column. Past the end it gives the line length.
pub fn from_vis(s: &str, vis: usize, tab: usize) -> usize {
    let to = vis.min(s.len());
    if plain(&s.as_bytes()[..(to + 1).min(s.len())]) {
        return to;
    }
    let mut v = 0;
    for (i, g) in s.grapheme_indices(true) {
        v += if g == "\t" { tab - v % tab } else { width(g) };
        if v > vis {
            return i;
        }
    }
    s.len()
}

pub fn first_nonblank(s: &str) -> usize {
    let i = s.len() - s.trim_start_matches([' ', '\t']).len();
    if i == s.len() { last_col(s) } else { i }
}

pub fn indent_of(s: &str) -> &str {
    &s[..s.len() - s.trim_start_matches([' ', '\t']).len()]
}

#[derive(Clone, Debug)]
pub struct Text {
    /// Never empty. An empty file is one empty line.
    pub lines: Vec<String>,
}

impl Text {
    pub fn new(s: &str) -> Text {
        let s = s.strip_suffix('\n').unwrap_or(s);
        Text { lines: s.split('\n').map(String::from).collect() }
    }

    /// Minified code and data. Colours and wrapping would make each key slow.
    pub fn has_long_lines(&self) -> bool {
        self.lines.iter().any(|l| l.len() > 10_000)
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn line(&self, i: usize) -> &str {
        self.lines.get(i).map_or("", |s| s)
    }

    pub fn last(&self) -> usize {
        self.lines.len() - 1
    }

    pub fn end(&self) -> Pos {
        pos(self.last(), self.line(self.last()).len())
    }

    /// The whole text with a newline after each line.
    pub fn text(&self) -> String {
        let mut s = String::with_capacity(self.lines.iter().map(|l| l.len() + 1).sum());
        for l in &self.lines {
            s.push_str(l);
            s.push('\n');
        }
        s
    }

    pub fn slice(&self, a: Pos, b: Pos) -> String {
        if a.line == b.line {
            return self.line(a.line)[a.col..b.col].to_string();
        }
        let mut s = self.line(a.line)[a.col..].to_string();
        for l in a.line + 1..b.line {
            s.push('\n');
            s.push_str(self.line(l));
        }
        s.push('\n');
        s.push_str(&self.line(b.line)[..b.col]);
        s
    }

    /// The nearest place that exists.
    pub fn clamp(&self, p: Pos) -> Pos {
        let line = p.line.min(self.last());
        let s = self.line(line);
        let mut col = p.col.min(s.len());
        while !s.is_char_boundary(col) {
            col -= 1;
        }
        pos(line, col)
    }

    /// Replaces the text from `a` to `b` and gives the end of the new text.
    fn splice(&mut self, a: Pos, b: Pos, new: &str) -> Pos {
        if a.line == b.line && !new.contains('\n') {
            self.lines[a.line].replace_range(a.col..b.col, new);
            return pos(a.line, a.col + new.len());
        }
        let tail = self.lines[b.line][b.col..].to_string();
        let mut parts: Vec<String> = new.split('\n').map(String::from).collect();
        parts[0].insert_str(0, &self.lines[a.line][..a.col]);
        let end = pos(a.line + parts.len() - 1, parts[parts.len() - 1].len());
        if let Some(l) = parts.last_mut() {
            l.push_str(&tail);
        }
        self.lines.splice(a.line..=b.line, parts);
        end
    }

    pub fn replace(&mut self, a: Pos, b: Pos, new: &str) -> Edit {
        let old = self.slice(a, b);
        let new_end = self.splice(a, b, new);
        Edit { start: a, old_end: b, new_end, old, new: new.to_string() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub start: Pos,
    pub old_end: Pos,
    pub new_end: Pos,
    pub old: String,
    pub new: String,
}

impl Edit {
    pub fn inverse(&self) -> Edit {
        Edit {
            start: self.start,
            old_end: self.new_end,
            new_end: self.old_end,
            old: self.new.clone(),
            new: self.old.clone(),
        }
    }
}

/// The edits that one `u` takes back.
#[derive(Clone, Debug, Default)]
pub struct Group {
    pub edits: Vec<Edit>,
    pub cursor: Pos,
}

#[derive(Default, Debug)]
pub struct Undo {
    pub groups: Vec<Group>,
    /// How many groups are applied.
    pub at: usize,
    /// Collects edits until `commit`.
    open: Option<Group>,
}

impl Undo {
    pub fn begin(&mut self, cursor: Pos) {
        if self.open.is_none() {
            self.open = Some(Group { edits: Vec::new(), cursor });
        }
    }

    /// Where `u` puts the cursor, as long as nothing changed yet.
    pub fn cursor(&mut self, p: Pos) {
        if let Some(g) = self.open.as_mut().filter(|g| g.edits.is_empty()) {
            g.cursor = p;
        }
    }

    pub fn push(&mut self, e: Edit) {
        let g = self.open.get_or_insert_with(|| Group { edits: Vec::new(), cursor: e.start });
        // Typing makes one edit per key. Joins them, so a long insert stays one edit.
        if let Some(p) = g.edits.last_mut()
            && e.old.is_empty()
            && p.new_end == e.start
            && !p.new.is_empty()
        {
            p.new.push_str(&e.new);
            p.new_end = e.new_end;
            return;
        }
        g.edits.push(e);
    }

    /// The line `n` before the open group. `None` when line breaks changed.
    pub fn line_before(&self, n: usize, now: &str) -> Option<String> {
        let mut s = now.to_string();
        for e in self.open.as_ref()?.edits.iter().rev() {
            if e.old.contains('\n') || e.new.contains('\n') {
                return None;
            }
            if e.start.line == n {
                s.replace_range(e.start.col..e.new_end.col, &e.old);
            }
        }
        Some(s)
    }

    /// True when changes wait for `commit`, like text that is still typed.
    pub fn pending(&self) -> bool {
        self.open.as_ref().is_some_and(|g| !g.edits.is_empty())
    }

    /// Closes the group. Gives true when it holds a change.
    pub fn commit(&mut self) -> bool {
        match self.open.take() {
            Some(g) if !g.edits.is_empty() => {
                self.groups.truncate(self.at);
                self.groups.push(g);
                self.at = self.groups.len();
                true
            }
            _ => false,
        }
    }
}

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
pub enum Class {
    Blank,
    Word,
    Punct,
    /// Scripts and emoji that Vim keeps apart from words.
    Other(u8),
}

pub fn class(c: char, big: bool) -> Class {
    if c.is_whitespace() || c == '\0' {
        Class::Blank
    } else if big || c == '_' || c.is_ascii_alphanumeric() {
        Class::Word
    } else if c.is_ascii() {
        Class::Punct
    } else {
        match c as u32 {
            0x3040..=0x309f => Class::Other(1),
            0x30a0..=0x30ff => Class::Other(2),
            0x4e00..=0x9fff => Class::Other(3),
            0xac00..=0xd7a3 => Class::Other(4),
            0x1f000..=0x1ffff | 0x2600..=0x27bf => Class::Other(5),
            0x2000..=0x206f | 0x3000..=0x303f => Class::Punct,
            _ if c.is_alphanumeric() => Class::Word,
            _ => Class::Punct,
        }
    }
}

pub fn char_at(s: &str, col: usize) -> char {
    s.get(col..).and_then(|t| t.chars().next()).unwrap_or('\0')
}

/// The word under the cursor, or the next one on the line, as byte columns.
pub fn word_at(s: &str, col: usize) -> Option<(usize, usize)> {
    let is = |c: char| class(c, false) == Class::Word;
    let mut a = col;
    while a < s.len() && !is(char_at(s, a)) {
        a = next_col(s, a);
    }
    if a >= s.len() {
        return None;
    }
    let mut b = a;
    while b < s.len() && is(char_at(s, b)) {
        b = next_col(s, b);
    }
    while a > 0 && is(char_at(s, prev_col(s, a))) {
        a = prev_col(s, a);
    }
    Some((a, b))
}

/// The UTF-16 column that language servers use.
pub fn to_utf16(s: &str, col: usize) -> usize {
    if s.is_ascii() { col } else { s[..col.min(s.len())].encode_utf16().count() }
}

pub fn from_utf16(s: &str, units: usize) -> usize {
    if s.is_ascii() {
        return units.min(s.len());
    }
    let mut n = 0;
    for (i, c) in s.char_indices() {
        if n >= units {
            return i;
        }
        n += c.len_utf16();
    }
    s.len()
}
