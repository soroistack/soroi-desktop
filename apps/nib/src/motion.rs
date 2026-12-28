//! Cursor motions that need only the text.

use crate::text::{Class, Pos, Text, char_at, class, first_nonblank, last_col, next_col, pos, prev_col};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reach {
    /// The end is not part of the range.
    Exclusive,
    Inclusive,
    Line,
}

/// The next place in the text. It stops on the end of each line only when the line is empty.
fn step(t: &Text, p: Pos) -> Option<Pos> {
    let n = next_col(t.line(p.line), p.col);
    if n < t.line(p.line).len() {
        Some(pos(p.line, n))
    } else if p.line < t.last() {
        Some(pos(p.line + 1, 0))
    } else {
        None
    }
}

fn back(t: &Text, p: Pos) -> Option<Pos> {
    if p.col > 0 {
        Some(pos(p.line, prev_col(t.line(p.line), p.col)))
    } else if p.line > 0 {
        Some(pos(p.line - 1, last_col(t.line(p.line - 1))))
    } else {
        None
    }
}

fn at(t: &Text, p: Pos, big: bool) -> Class {
    class(char_at(t.line(p.line), p.col), big)
}

fn empty(t: &Text, p: Pos) -> bool {
    t.line(p.line).is_empty()
}

/// `stop`: an operator does not reach over the end of the line from the last word on it.
pub fn word_fwd(t: &Text, mut p: Pos, big: bool, stop: bool) -> Pos {
    let c = at(t, p, big);
    let line = p.line;
    // One past the last character of the file, so `dw` takes the last word.
    let over = |t: &Text, p: Pos| pos(p.line, t.line(p.line).len());
    if empty(t, p) {
        match step(t, p) {
            Some(n) if stop => return n,
            Some(n) => p = n,
            None => return p,
        }
    } else if c != Class::Blank {
        while p.line == line && at(t, p, big) == c {
            match step(t, p) {
                Some(n) => p = n,
                None => return over(t, p),
            }
        }
        if stop && p.line != line {
            return over(t, pos(line, 0));
        }
    } else if stop && next_col(t.line(line), p.col) >= t.line(line).len() {
        return over(t, p);
    }
    while at(t, p, big) == Class::Blank && !(empty(t, p) && p.line != line) {
        match step(t, p) {
            Some(n) if stop && n.line != line => return over(t, pos(line, 0)),
            Some(n) => p = n,
            None => return over(t, p),
        }
    }
    p
}

pub fn word_back(t: &Text, p: Pos, big: bool) -> Pos {
    let Some(mut p) = back(t, p) else { return p };
    while at(t, p, big) == Class::Blank && !empty(t, p) {
        match back(t, p) {
            Some(n) => p = n,
            None => return p,
        }
    }
    let c = at(t, p, big);
    while p.col > 0 {
        let n = pos(p.line, prev_col(t.line(p.line), p.col));
        if at(t, n, big) != c {
            break;
        }
        p = n;
    }
    p
}

/// `stay` keeps the cursor when it is on the end of a word already, for `cw`.
pub fn word_end(t: &Text, mut p: Pos, big: bool, stay: bool) -> Pos {
    if !stay {
        match step(t, p) {
            Some(n) => p = n,
            None => return p,
        }
    }
    while at(t, p, big) == Class::Blank {
        match step(t, p) {
            Some(n) => p = n,
            None => return p,
        }
    }
    let c = at(t, p, big);
    let s = t.line(p.line);
    loop {
        let n = next_col(s, p.col);
        if n >= s.len() || class(char_at(s, n), big) != c {
            return p;
        }
        p.col = n;
    }
}

/// The end of the word before the cursor.
pub fn word_end_back(t: &Text, mut p: Pos, big: bool) -> Pos {
    let c = at(t, p, big);
    let line = p.line;
    if c != Class::Blank {
        while at(t, p, big) == c && p.line == line {
            match back(t, p) {
                Some(n) => p = n,
                None => return p,
            }
        }
    } else if let Some(n) = back(t, p) {
        p = n;
    }
    while at(t, p, big) == Class::Blank && !empty(t, p) {
        match back(t, p) {
            Some(n) => p = n,
            None => return p,
        }
    }
    p
}

/// `None` when there are fewer paragraphs than `count`.
pub fn paragraph(t: &Text, line: usize, count: usize, down: bool) -> Option<Pos> {
    let mut l = line;
    for i in 0..count {
        if i > 0 && l == if down { t.last() } else { 0 } {
            return None;
        }
        let blank = |l: usize| t.line(l).is_empty();
        if down {
            while l < t.last() && blank(l) {
                l += 1;
            }
            while l < t.last() && !blank(l) {
                l += 1;
            }
            if l == t.last() && !blank(l) {
                return (i + 1 == count).then_some(pos(l, last_col(t.line(l))));
            }
        } else {
            while l > 0 && blank(l) {
                l -= 1;
            }
            while l > 0 && !blank(l) {
                l -= 1;
            }
        }
    }
    Some(pos(l, 0))
}

/// Starts of sentences, for `(` and `)`.
pub fn sentence(t: &Text, from: Pos, down: bool) -> Pos {
    let mut starts = Vec::new();
    let (a, b) = (from.line.saturating_sub(200), (from.line + 200).min(t.last()));
    let mut open = true;
    for l in a..=b {
        let s = t.line(l);
        if s.trim().is_empty() {
            if l == a || !t.line(l - 1).trim().is_empty() {
                starts.push(pos(l, 0));
            }
            open = true;
            continue;
        }
        let mut c = 0;
        while c < s.len() {
            let ch = char_at(s, c);
            if open && !ch.is_whitespace() {
                starts.push(pos(l, c));
                open = false;
            }
            if matches!(ch, '.' | '!' | '?') {
                let rest = s[c + 1..].trim_start_matches([')', ']', '"', '\'']);
                open = rest.is_empty() || rest.starts_with([' ', '\t']);
            }
            c = next_col(s, c);
        }
    }
    if down {
        starts.into_iter().find(|p| *p > from).unwrap_or(pos(b, last_col(t.line(b))))
    } else {
        starts.into_iter().rev().find(|p| *p < from).unwrap_or(pos(a, 0))
    }
}

/// `f F t T`. `till` stops one character before.
pub fn find(s: &str, col: usize, c: char, count: usize, fwd: bool, till: bool, again: bool) -> Option<usize> {
    let mut hits: Vec<usize> = s.char_indices().filter(|(_, x)| *x == c).map(|(i, _)| i).collect();
    if fwd {
        // `;` after `t` must not find the same character again.
        let from = if till && again { next_col(s, col) } else { col };
        hits.retain(|i| *i > from);
        hits.get(count - 1).map(|i| if till { prev_col(s, *i) } else { *i })
    } else {
        let to = if till && again { prev_col(s, col) } else { col };
        hits.retain(|i| *i < to);
        hits.iter().rev().nth(count - 1).map(|i| if till { next_col(s, *i) } else { *i })
    }
}

/// The bracket that matches the first bracket at or after the cursor on its line.
pub fn matching(t: &Text, p: Pos) -> Option<Pos> {
    let s = t.line(p.line);
    let (i, c) = s[p.col.min(s.len())..].char_indices().find(|(_, c)| "()[]{}".contains(*c))?;
    let from = pos(p.line, p.col + i);
    let k = "([{)]}".find(c)?;
    let other = b")]}([{"[k] as char;
    pair(t, from, c, other, k < 3)
}

/// Walks from the bracket `c` at `from` to its partner.
pub fn pair(t: &Text, from: Pos, c: char, other: char, fwd: bool) -> Option<Pos> {
    let (c, other) = (c as u8, other as u8);
    let mut depth = 0;
    if fwd {
        for l in from.line..t.len() {
            let start = if l == from.line { from.col } else { 0 };
            for (i, b) in t.line(l).bytes().enumerate().skip(start) {
                if b == c {
                    depth += 1;
                } else if b == other {
                    depth -= 1;
                    if depth == 0 {
                        return Some(pos(l, i));
                    }
                }
            }
        }
    } else {
        for l in (0..=from.line).rev() {
            let s = t.line(l).as_bytes();
            let end = if l == from.line { from.col + 1 } else { s.len() };
            for i in (0..end).rev() {
                if s[i] == c {
                    depth += 1;
                } else if s[i] == other {
                    depth -= 1;
                    if depth == 0 {
                        return Some(pos(l, i));
                    }
                }
            }
        }
    }
    None
}

/// The pair of brackets around a place. The brackets themselves count as inside.
pub fn around(t: &Text, p: Pos, open: char, close: char) -> Option<(Pos, Pos)> {
    let c = char_at(t.line(p.line), p.col);
    if c == open {
        return pair(t, p, open, close, true).map(|b| (p, b));
    }
    if c == close {
        return pair(t, p, close, open, false).map(|a| (a, p));
    }
    let mut depth = 0;
    let low = p.line.saturating_sub(5000);
    for l in (low..=p.line).rev() {
        let s = t.line(l).as_bytes();
        let end = if l == p.line { p.col.min(s.len()) } else { s.len() };
        for i in (0..end).rev() {
            if s[i] == close as u8 {
                depth += 1;
            } else if s[i] == open as u8 {
                if depth == 0 {
                    let a = pos(l, i);
                    return pair(t, a, open, close, true).filter(|b| *b >= p).map(|b| (a, b));
                }
                depth -= 1;
            }
        }
    }
    None
}

pub fn line_start(t: &Text, line: usize) -> Pos {
    let line = line.min(t.last());
    pos(line, first_nonblank(t.line(line)))
}
