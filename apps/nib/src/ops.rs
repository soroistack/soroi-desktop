//! Operators: what `d`, `c`, `y`, `>`, `gc`, `sa` and the others do with a range of text.

use std::time::{Duration, Instant};

use crate::editor::{Editor, Mode};
use crate::insert::Block;
use crate::keymap::{Move, Op, Target};
use crate::motion::{self, Reach};
use crate::object::{self, Object};
use crate::register::{Reg, Shape};
use crate::text::{
    Class, Pos, Text, char_at, class, first_nonblank, from_vis, indent_of, next_col, pos, prev_col, to_vis,
};

/// The text an operator works on.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Span {
    pub a: Pos,
    /// The end. For characters it is not part of the range.
    pub b: Pos,
    pub kind: Shape,
    /// The screen columns of a block, the last one not included.
    pub cols: (usize, usize),
    /// Where the cursor goes when the text stays.
    pub from: Pos,
    /// The lines come from a motion like `d}`. The cursor goes to the first character of the line after a delete.
    adjusted: bool,
}

impl Span {
    pub fn chars(a: Pos, b: Pos) -> Span {
        Span { a, b, kind: Shape::Chars, cols: (0, 0), from: a, adjusted: false }
    }
    pub fn lines(a: usize, b: usize) -> Span {
        Span { a: pos(a, 0), b: pos(b, 0), kind: Shape::Lines, cols: (0, 0), from: pos(a, 0), adjusted: false }
    }
    fn at(self, from: Pos) -> Span {
        Span { from, ..self }
    }
}

fn in_indent(t: &Text, p: Pos) -> bool {
    t.line(p.line)[..p.col.min(t.line(p.line).len())].trim().is_empty()
}

impl Editor {
    /// The range between the cursor and the target of an operator, or the selection.
    pub fn op_span(
        &mut self,
        op: Op,
        target: Option<Target>,
        force: Option<char>,
        count: Option<usize>,
    ) -> Option<Span> {
        let Some(target) = target else { return self.visual_span() };
        let cur = self.cur();
        let last = self.buf().text.last();
        let (to, reach) = match target {
            Target::Lines => {
                let s = Span::lines(cur.line, (cur.line + count.unwrap_or(1) - 1).min(last));
                let first = pos(cur.line, first_nonblank(self.line()));
                return Some(s.at(if op == Op::Yank { cur } else { cur.min(first) }));
            }
            Target::Object(o) => {
                let s = self.object_span(o, count.unwrap_or(1))?;
                // An empty object is a place for new text only.
                if s.a == s.b && s.kind == Shape::Chars && !matches!(op, Op::Change | Op::Delete) {
                    return None;
                }
                return Some(s);
            }
            Target::Search(fwd) => {
                let (p, r) = self.resolve(Move::Typed(fwd), count, Some(op))?;
                (p, r)
            }
            Target::Move(m) => {
                let blank = class(char_at(self.line(), cur.col), false) == Class::Blank;
                // `cw` on a word is `ce`.
                let m = match m {
                    Move::Word(big) if op == Op::Change && !blank => Move::WordEnd(big),
                    m => m,
                };
                let (p, r) = self.resolve(m, count, Some(op))?;
                match m {
                    Move::End | Move::LastChar => self.win_mut().want = usize::MAX,
                    Move::Column => self.win_mut().want = count.unwrap_or(1) - 1,
                    _ => {}
                }
                (p, r)
            }
        };
        let t = &self.buf().text;
        let (a, mut b) = (cur.min(to), cur.max(to));
        let mut reach = reach;
        match force {
            Some('V') => reach = Reach::Line,
            Some('v') => {
                reach = if reach == Reach::Exclusive { Reach::Inclusive } else { Reach::Exclusive };
            }
            Some(_) => {
                let tab = self.buf().width_of_tab();
                let (x, y) = (to_vis(t.line(a.line), a.col, tab), to_vis(t.line(b.line), b.col, tab));
                return Some(Span { a, b, kind: Shape::Block, cols: (x.min(y), x.max(y) + 1), ..Span::chars(a, b) });
            }
            None => {}
        }
        if reach == Reach::Line {
            return Some(Span::lines(a.line, b.line).at(a));
        }
        if reach == Reach::Inclusive {
            b.col = next_col(t.line(b.line), b.col);
        } else if b.col == 0 && b.line > a.line && force.is_none() {
            // An end at the start of a line moves back to the end of the line before.
            b = pos(b.line - 1, t.line(b.line - 1).len());
            if in_indent(t, a) {
                return Some(Span { adjusted: true, ..Span::lines(a.line, b.line).at(a) });
            }
        }
        if op == Op::Delete
            && a.line < b.line
            && force.is_none()
            && in_indent(t, a)
            && t.line(b.line)[b.col..].trim().is_empty()
        {
            return Some(Span::lines(a.line, b.line));
        }
        Some(Span::chars(a, b))
    }

    fn object_span(&self, o: Object, count: usize) -> Option<Span> {
        let t = &self.buf().text;
        let f = object::find(t, self.cur(), o, count)?;
        // A sentence that fills its lines takes them whole.
        let whole = o.kind == 's' && in_indent(t, f.a) && f.b.line < t.last() && f.b.col == t.line(f.b.line).len();
        Some(if f.line || whole { Span::lines(f.a.line, f.b.line) } else { Span::chars(f.a, f.b) })
    }

    pub fn visual_span(&self) -> Option<Span> {
        let Mode::Visual(k) = self.mode else { return None };
        let (a, b) = (self.anchor.min(self.cur()), self.anchor.max(self.cur()));
        let t = &self.buf().text;
        Some(match k {
            'V' => Span::lines(a.line, b.line),
            'b' => {
                let tab = self.buf().width_of_tab();
                let ends = |p: Pos| {
                    let s = t.line(p.line);
                    (to_vis(s, p.col, tab), to_vis(s, next_col(s, p.col), tab))
                };
                let (x, y) = (ends(a), ends(b));
                let start = x.0.min(y.0);
                let end = match self.block_width {
                    _ if self.block_end => usize::MAX,
                    Some(w) => start + w,
                    None => x.1.max(y.1),
                };
                Span { kind: Shape::Block, cols: (start, end), ..Span::chars(a, b) }
            }
            _ => {
                let s = t.line(b.line);
                // Past the end of a line the selection holds its newline.
                let end = if b.col >= s.len() && b.line < t.last() {
                    pos(b.line + 1, 0)
                } else {
                    pos(b.line, next_col(s, b.col))
                };
                Span::chars(a, end)
            }
        })
    }

    /// The byte columns of a block on one line.
    pub fn block_cols(&self, s: Span, line: usize) -> (usize, usize) {
        let tab = self.buf().width_of_tab();
        let l = self.buf().text.line(line);
        let a = from_vis(l, s.cols.0, tab);
        let b = if s.cols.1 == usize::MAX { l.len() } else { from_vis(l, s.cols.1, tab) };
        (a, b.max(a))
    }

    pub fn apply(&mut self, op: Op, mut s: Span, reg: Option<char>, count: usize, extra: Option<char>) {
        let id = self.buf_id();
        let cur = self.cur();
        let visual = matches!(self.mode, Mode::Visual(_));
        let want = self.win().want;
        self.leave_visual();
        let start = match s.kind {
            Shape::Chars => s.a,
            Shape::Lines if visual || op == Op::Change || cur.line != s.a.line => s.from,
            Shape::Lines => cur,
            Shape::Block => pos(s.a.line, self.block_cols(s, s.a.line).0),
        };
        self.buf_mut().undo.cursor(start);
        let on_lines = matches!(op, Op::Indent | Op::Dedent | Op::Reindent | Op::Format | Op::FormatStay | Op::Comment);
        if on_lines && s.kind == Shape::Chars && s.b.col == 0 && s.b.line > s.a.line {
            s.b.line -= 1;
        }
        match op {
            Op::Yank => {
                let r = self.reg_of(s);
                let lines = r.text.matches('\n').count() + 1;
                self.regs.yank(reg, r);
                self.flash_span(s);
                let end = match s.kind {
                    Shape::Chars if s.b > s.a => pos(s.b.line, prev_col(self.buf().text.line(s.b.line), s.b.col)),
                    _ => s.b,
                };
                let m = &mut self.buf_mut().marks;
                m.insert('[', s.a);
                m.insert(']', end);
                if lines > 2 && self.replaying == 0 {
                    self.say(format!("{lines} lines yanked"));
                }
                match s.kind {
                    Shape::Lines => self.set_cur(self.buf().text.clamp(s.from)),
                    Shape::Block => {
                        let c = self.block_cols(s, s.a.line).0;
                        self.set_cur(pos(s.a.line, c));
                    }
                    Shape::Chars => self.set_cur(s.a),
                }
            }
            Op::Delete => {
                self.delete(s, reg);
                if s.adjusted {
                    self.set_cur(motion::line_start(&self.buf().text, self.cur().line));
                }
                if s.kind == Shape::Lines && self.replaying == 0 && s.b.line - s.a.line > 1 {
                    self.say(format!("{} fewer lines", s.b.line - s.a.line + 1));
                }
            }
            Op::Change => self.change(s, reg),
            Op::Indent | Op::Dedent => {
                if s.kind == Shape::Block {
                    self.shift_block(s, op == Op::Indent, count);
                    self.set_cur(pos(s.a.line, cur.col));
                    return;
                }
                self.shift(s.a.line, s.b.line, op == Op::Indent, count);
                self.win_mut().want = want;
                let id = self.win_id();
                self.go_line(id, s.a.line);
            }
            Op::Reindent => {
                for l in s.a.line..=s.b.line {
                    self.reindent(l);
                }
                self.win_mut().want = want;
                let id = self.win_id();
                self.go_line(id, s.a.line);
            }
            Op::Lower | Op::Upper | Op::ToggleCase | Op::Replace => {
                let change = |t: &str| -> String {
                    match op {
                        Op::Lower => t.to_lowercase(),
                        Op::Upper => t.to_uppercase(),
                        Op::Replace => t.chars().map(|c| if c == '\n' { c } else { extra.unwrap_or(c) }).collect(),
                        _ => t
                            .chars()
                            .flat_map(|c| -> Vec<char> {
                                if c.is_uppercase() { c.to_lowercase().collect() } else { c.to_uppercase().collect() }
                            })
                            .collect(),
                    }
                };
                self.each_part(s, change);
                match s.kind {
                    Shape::Lines if visual => self.set_cur(pos(s.a.line, 0)),
                    Shape::Lines => self.set_cur(self.buf().text.clamp(s.from)),
                    Shape::Block => {
                        let c = self.block_cols(s, s.a.line).0;
                        self.set_cur(pos(s.a.line, c));
                    }
                    Shape::Chars => self.set_cur(s.a),
                }
            }
            Op::Format | Op::FormatStay => {
                // The cursor stays on its character: the same number of letters is before it.
                let solid = |s: &str| s.chars().filter(|c| !c.is_whitespace()).count();
                let at = self.buf().text.clamp(cur.max(pos(s.a.line, 0)));
                let mut left = solid(&self.buf().text.slice(pos(s.a.line, 0), at));
                self.wrap_lines(s.a.line, s.b.line);
                if op == Op::FormatStay {
                    let t = &self.buf().text;
                    let mut p = pos(s.a.line, 0);
                    while p.line < t.last() && left >= solid(t.line(p.line)) {
                        left -= solid(t.line(p.line));
                        p.line += 1;
                    }
                    let line = t.line(p.line);
                    p.col = line.char_indices().filter(|c| !c.1.is_whitespace()).nth(left).map_or(0, |c| c.0);
                    self.set_cur(p);
                }
            }
            Op::Filter => {
                let start =
                    if s.a.line == s.b.line { ".!".to_string() } else { format!(".,.+{}!", s.b.line - s.a.line) };
                self.set_cur(pos(s.a.line, 0));
                self.start_command(':', &start);
            }
            Op::Comment => {
                self.comment(s.a.line, s.b.line);
                let same = s.kind == Shape::Lines && !visual;
                self.set_cur(if same {
                    self.buf().text.clamp(cur)
                } else {
                    pos(s.a.line, cur.col.min(self.buf().text.line(s.a.line).len()))
                });
            }
            Op::Surround => {
                let (mut a, mut b) = (s.a, s.b);
                let t = &self.buf().text;
                if s.kind != Shape::Chars {
                    a = pos(a.line, t.line(a.line).len() - t.line(a.line).trim_start().len());
                    b = pos(b.line, t.line(b.line).trim_end().len());
                } else if b.col == 0 && b.line > a.line {
                    b = pos(b.line - 1, t.line(b.line - 1).len());
                }
                self.ask_surround(extra.unwrap_or(')'), move |ed, (l, r)| {
                    ed.edit(id, b, b, &r);
                    ed.edit(id, a, a, &l);
                    ed.set_cur(pos(a.line, a.col + l.len()));
                });
            }
        }
    }

    fn flash_span(&mut self, s: Span) {
        let t = &self.buf().text;
        let parts = match s.kind {
            Shape::Chars => vec![(s.a, s.b)],
            Shape::Lines => vec![(pos(s.a.line, 0), pos(s.b.line, t.line(s.b.line).len()))],
            Shape::Block => (s.a.line..=s.b.line)
                .map(|l| {
                    let (a, b) = self.block_cols(s, l);
                    (pos(l, a), pos(l, b))
                })
                .collect(),
        };
        self.flash = Some((self.buf_id(), parts, Instant::now() + Duration::from_millis(150)));
    }

    /// Changes each piece of the range on its own.
    fn each_part(&mut self, s: Span, f: impl Fn(&str) -> String) {
        let id = self.buf_id();
        for l in s.a.line..=s.b.line {
            let len = self.buf().text.line(l).len();
            let (a, b) = match s.kind {
                Shape::Lines => (0, len),
                Shape::Block => self.block_cols(s, l),
                Shape::Chars => (if l == s.a.line { s.a.col } else { 0 }, if l == s.b.line { s.b.col } else { len }),
            };
            let old = &self.buf().text.line(l)[a..b];
            let new = f(old);
            if new != old {
                self.edit(id, pos(l, a), pos(l, b), &new);
            }
        }
    }

    pub fn delete(&mut self, s: Span, reg: Option<char>) {
        let id = self.buf_id();
        let r = self.reg_of(s);
        let big = s.kind == Shape::Lines || r.text.contains('\n');
        self.regs.delete(reg, r, big);
        self.buf_mut().marks.insert('[', s.a);
        self.buf_mut().marks.insert(']', s.a);
        match s.kind {
            Shape::Chars => {
                self.edit(id, s.a, s.b, "");
                self.set_cur(s.a);
            }
            Shape::Lines => {
                self.delete_lines(s.a.line, s.b.line);
                self.set_cur(self.keep_column(s.a.line, false));
            }
            Shape::Block => {
                for l in s.a.line..=s.b.line {
                    let (a, b) = self.block_cols(s, l);
                    self.edit(id, pos(l, a), pos(l, b), "");
                }
                let tab = self.buf().width_of_tab();
                let c = from_vis(self.buf().text.line(s.a.line), s.cols.0, tab);
                self.set_cur(pos(s.a.line, c));
            }
        }
    }

    pub fn delete_lines(&mut self, a: usize, b: usize) {
        let id = self.buf_id();
        if let Some(buf) = self.bufs.get_mut(&id) {
            let e = buf.replace_lines(a, b + 1, &[]);
            self.moved(id, &e);
        }
    }

    fn change(&mut self, s: Span, reg: Option<char>) {
        let id = self.buf_id();
        match s.kind {
            Shape::Chars => {
                self.delete(s, reg);
                self.start_insert(1, false);
            }
            Shape::Lines => {
                let r = self.reg_of(s);
                self.regs.delete(reg, r, true);
                let t = &self.buf().text;
                let indent = indent_of(t.line(s.a.line)).to_string();
                let end = pos(s.b.line, t.line(s.b.line).len());
                let e = self.edit(id, pos(s.a.line, 0), end, &indent);
                self.set_cur(e);
                self.start_insert(1, false);
                self.own_indent();
            }
            Shape::Block => {
                self.delete(s, reg);
                let c = self.block_cols(s, s.a.line).0;
                self.set_cur(pos(s.a.line, c));
                self.start_insert(1, false);
                self.insert_block(Block {
                    lines: (s.a.line + 1, s.b.line),
                    col: s.cols.0,
                    end: false,
                    pad: false,
                    home: None,
                });
            }
        }
    }

    /// `I` and `A` on a selection.
    pub fn block_insert(&mut self, after: bool) {
        let Mode::Visual(k) = self.mode else { return };
        let Some(s) = self.visual_span() else { return };
        let end = self.block_end;
        let last = self.anchor.max(self.cur());
        self.leave_visual();
        if k != 'b' {
            // On other selections they go to its start or end.
            let t = &self.buf().text;
            let line = t.line(last.line);
            let p = match (k, after) {
                (_, false) => pos(s.a.line, 0),
                ('V', true) => pos(last.line, line.len()),
                (_, true) => pos(last.line, next_col(line, last.col)),
            };
            self.set_cur(self.buf().text.clamp(p));
            return self.start_insert(1, false);
        }
        let id = self.buf_id();
        let col = if after { s.cols.1 } else { s.cols.0 };
        let tab = self.buf().width_of_tab();
        let line = self.buf().text.line(s.a.line).to_string();
        let len = to_vis(&line, line.len(), tab);
        if after && !end && len < col {
            let e = pos(s.a.line, line.len());
            self.edit(id, e, e, &" ".repeat(col - len));
        }
        let c = if end && after { line.len() } else { from_vis(self.buf().text.line(s.a.line), col, tab) };
        self.set_cur(pos(s.a.line, c));
        self.start_insert(1, false);
        let home = from_vis(self.line(), s.cols.0, tab);
        self.insert_block(Block {
            lines: (s.a.line + 1, s.b.line),
            col,
            end: end && after,
            pad: after,
            home: Some(home),
        });
    }

    // ---- indent

    pub fn indent_text(&self, cols: usize) -> String {
        let b = self.buf();
        if b.tabs { "\t".repeat(cols / b.width) + &" ".repeat(cols % b.width) } else { " ".repeat(cols) }
    }

    pub fn indent_cols(&self, line: usize) -> usize {
        let s = indent_of(self.buf().text.line(line));
        to_vis(s, s.len(), self.buf().width_of_tab())
    }

    pub fn set_indent(&mut self, line: usize, cols: usize) {
        let old = indent_of(self.buf().text.line(line)).len();
        let new = self.indent_text(cols);
        if self.buf().text.line(line)[..old] != new {
            let id = self.buf_id();
            self.edit(id, pos(line, 0), pos(line, old), &new);
        }
    }

    pub fn shift(&mut self, a: usize, b: usize, right: bool, count: usize) {
        let by = self.buf().width * count;
        for l in a..=b.min(self.buf().text.last()) {
            if self.buf().text.line(l).is_empty() {
                continue;
            }
            let c = self.indent_cols(l);
            self.set_indent(l, if right { c + by } else { c.saturating_sub(by) });
        }
    }

    /// Moves only the text from the left edge of the block on.
    fn shift_block(&mut self, s: Span, right: bool, count: usize) {
        let id = self.buf_id();
        let by = self.buf().width * count;
        for l in s.a.line..=s.b.line {
            let line = self.buf().text.line(l);
            let c = pos(l, self.block_cols(s, l).0);
            if line.is_empty() || to_vis(line, c.col, self.buf().width_of_tab()) < s.cols.0 {
                continue;
            }
            if right {
                self.edit(id, c, c, &" ".repeat(by));
            } else {
                let n = line[c.col..].bytes().take(by).take_while(|b| *b == b' ').count();
                self.edit(id, c, pos(l, c.col + n), "");
            }
        }
    }

    fn reindent(&mut self, line: usize) {
        if self.buf().text.line(line).trim().is_empty() {
            self.set_indent(line, 0);
        } else if let Some(c) = self.indent_for(line) {
            self.set_indent(line, c);
        }
    }

    /// The indent of a line from the brackets and tags in the lines above it.
    pub fn indent_for(&self, line: usize) -> Option<usize> {
        let b = self.buf();
        let t = &b.text;
        let s = t.line(line).trim_start();
        let col = t.line(line).len() - s.len();
        if let Some(c) = s.chars().next().filter(|c| ")]}".contains(*c)) {
            let open = match c {
                ')' => '(',
                ']' => '[',
                _ => '{',
            };
            return motion::pair(t, pos(line, col), c, open, false).map(|p| self.indent_cols(p.line));
        }
        let above = (0..line).rev().find(|l| !t.line(*l).trim().is_empty())?;
        Some(
            self.indent_after(above, t.line(above).len())
                .saturating_sub(if s.starts_with("</") && markup(b.kind.name) { b.width } else { 0 }),
        )
    }

    /// The indent for new text after the first `upto` bytes of a line.
    pub fn indent_after(&self, line: usize, upto: usize) -> usize {
        let b = self.buf();
        let t = &b.text;
        let s = &t.line(line)[..upto];
        let base = self.indent_cols(line);
        let mut open = 0;
        let mut close: Option<(usize, char)> = None;
        let mut quote = None;
        let mut skip = false;
        for (i, c) in s.char_indices() {
            if skip {
                skip = false;
                continue;
            }
            match (quote, c) {
                (_, '\\') => skip = true,
                (Some(q), c) if c == q => quote = None,
                (Some(_), _) => {}
                (None, '"' | '`') => quote = Some(c),
                (None, '\'') if s[i + 1..].contains('\'') => quote = Some(c),
                (None, '/') if s[i..].starts_with("//") && !s[..i].ends_with(':') => break,
                (None, '(' | '[' | '{') => open += 1,
                (None, ')' | ']' | '}') if open > 0 => open -= 1,
                (None, ')' | ']' | '}') => close = Some((i, c)),
                _ => {}
            }
        }
        let trimmed = s.trim();
        if open > 0 || (b.kind.name == "python" && trimmed.ends_with(':')) {
            return base + b.width;
        }
        if let Some((i, c)) = close
            && !trimmed.starts_with([')', ']', '}'])
        {
            let o = match c {
                ')' => '(',
                ']' => '[',
                _ => '{',
            };
            if let Some(p) = motion::pair(t, pos(line, i), c, o, false) {
                return self.indent_cols(p.line);
            }
        }
        if markup(b.kind.name) && opens_tag(trimmed) { base + b.width } else { base }
    }

    // ---- lines as text

    fn comment(&mut self, a: usize, b: usize) {
        let id = self.buf_id();
        let (open, close) = self.comment_marks(a);
        let (open_t, close_t) = (open.trim_end(), close.trim_start());
        let t = &self.buf().text;
        let lines: Vec<usize> = (a..=b).filter(|l| !t.line(*l).trim().is_empty()).collect();
        let is = |l: usize| {
            let s = t.line(l).trim();
            s.starts_with(open_t) && s.ends_with(close_t) && s.len() >= open_t.len() + close_t.len()
        };
        let off = !lines.is_empty() && lines.iter().all(|l| is(*l));
        let col = lines.iter().map(|l| indent_of(t.line(*l)).len()).min().unwrap_or(0);
        for l in lines {
            let s = self.buf().text.line(l).to_string();
            if off {
                if !close_t.is_empty() {
                    let end = s.trim_end().len();
                    let from = end - close_t.len();
                    let from = if s[..from].ends_with(' ') { from - 1 } else { from };
                    self.edit(id, pos(l, from), pos(l, end), "");
                }
                let at = indent_of(&s).len();
                let end = at + if s[at..].starts_with(open) { open.len() } else { open_t.len() };
                self.edit(id, pos(l, at), pos(l, end), "");
            } else {
                let end = s.len();
                self.edit(id, pos(l, end), pos(l, end), close);
                self.edit(id, pos(l, col), pos(l, col), open);
            }
        }
    }

    /// The comment marks at a line. Inside JSX they are `{/* */}`.
    fn comment_marks(&self, line: usize) -> (&'static str, &'static str) {
        let b = self.buf();
        let Some(s) = b.syntax.as_ref() else { return b.kind.comment };
        let col = indent_of(b.text.line(line)).len();
        let at = tree_sitter::Point::new(line, col);
        let root = s.tree.root_node();
        if matches!(s.grammar(), "tsx" | "javascript") {
            let mut n = root.descendant_for_point_range(at, at);
            while let Some(x) = n {
                match x.kind() {
                    "jsx_element" | "jsx_fragment" => {
                        // The first line of the outermost element is still code.
                        let inside = x.start_position().row < line;
                        let parent = x.parent().is_some_and(|p| p.kind().starts_with("jsx_"));
                        return if inside || parent { ("{/* ", " */}") } else { b.kind.comment };
                    }
                    "jsx_expression" | "jsx_opening_element" | "jsx_self_closing_element"
                        if x.start_position().row < line =>
                    {
                        return b.kind.comment;
                    }
                    _ => n = x.parent(),
                }
            }
        }
        if s.grammar() == "html" || s.grammar() == "php" {
            let mut n = root.descendant_for_point_range(at, at);
            while let Some(x) = n {
                match x.kind() {
                    "script_element" if x.start_position().row < line => return ("// ", ""),
                    "style_element" if x.start_position().row < line => return ("/* ", " */"),
                    "text" if s.grammar() == "php" => return ("<!-- ", " -->"),
                    _ => n = x.parent(),
                }
            }
        }
        b.kind.comment
    }

    /// Wraps paragraphs at 79 columns, as Vim does. Keeps the indent and a comment mark at the start of the lines.
    fn wrap_lines(&mut self, a: usize, b: usize) {
        let t = &self.buf().text;
        let mut out: Vec<String> = Vec::new();
        // Each word with the blanks before it.
        let mut words: Vec<(String, String)> = Vec::new();
        let mut lead = String::new();
        let flush = |lead: &str, words: &mut Vec<(String, String)>, out: &mut Vec<String>| {
            let mut line = lead.to_string();
            let mut empty = true;
            for (gap, w) in words.drain(..) {
                if !empty && crate::grid::text_width(&line) + gap.len() + crate::grid::text_width(&w) > 79 {
                    out.push(std::mem::replace(&mut line, lead.to_string()));
                    empty = true;
                }
                if !empty {
                    line.push_str(&gap);
                }
                line.push_str(&w);
                empty = false;
            }
            if !empty {
                out.push(line);
            }
        };
        for l in a..=b {
            let s = t.line(l);
            let indent = indent_of(s);
            let rest = &s[indent.len()..];
            let mark = ["/// ", "//! ", "// ", "# ", "-- ", "* ", "> "]
                .into_iter()
                .find(|m| rest.starts_with(m))
                .unwrap_or("");
            let same = !words.is_empty() && lead.trim_start() == mark;
            let body = rest[mark.len()..].trim();
            if body.is_empty() {
                flush(&lead, &mut words, &mut out);
                out.push(s.trim_end().to_string());
                continue;
            }
            if words.is_empty() {
                lead = format!("{indent}{mark}");
            } else if !same {
                flush(&lead, &mut words, &mut out);
                lead = format!("{indent}{mark}");
            }
            let mut gap = String::from(" ");
            for part in body.split_inclusive([' ', '\t']) {
                let word = part.trim_end();
                if !word.is_empty() {
                    words.push((std::mem::take(&mut gap), word.into()));
                }
                gap.push_str(&part[word.len()..]);
            }
        }
        flush(&lead, &mut words, &mut out);
        let id = self.buf_id();
        let n = out.len();
        if let Some(buf) = self.bufs.get_mut(&id) {
            let e = buf.replace_lines(a, b + 1, &out);
            self.moved(id, &e);
        }
        self.set_cur(motion::line_start(&self.buf().text, (a + n).saturating_sub(1)));
    }

    // ---- put

    pub fn put(&mut self, reg: Option<char>, n: usize, before: bool, end: bool, indent: bool) {
        let Some(r) = self.regs.get(reg) else {
            return self.error(format!("Nothing in register {}", reg.unwrap_or('"')));
        };
        self.put_reg(r, n, before, end, indent);
    }

    pub fn put_reg(&mut self, r: Reg, n: usize, before: bool, end: bool, indent: bool) {
        let id = self.buf_id();
        let p = self.cur();
        let s = self.line().to_string();
        match r.shape {
            Shape::Lines => {
                let mut lines: Vec<String> = r.text.split('\n').map(String::from).collect();
                if indent {
                    let from = lines.iter().find(|l| !l.trim().is_empty()).map_or(0, |l| indent_of(l).len());
                    let here = indent_of(&s).to_string();
                    for l in lines.iter_mut().filter(|l| !l.trim().is_empty()) {
                        let cut = from.min(indent_of(l).len());
                        *l = format!("{here}{}", &l[cut..]);
                    }
                }
                let one = lines.clone();
                for _ in 1..n {
                    lines.extend(one.clone());
                }
                let at = if before { p.line } else { p.line + 1 };
                if let Some(b) = self.bufs.get_mut(&id) {
                    let e = b.replace_lines(at, at, &lines);
                    self.moved(id, &e);
                }
                let last = self.buf().text.last();
                let to =
                    if end { pos((at + lines.len()).min(last), 0) } else { motion::line_start(&self.buf().text, at) };
                self.set_cur(to);
            }
            Shape::Chars => {
                let at = if before || s.is_empty() { p } else { pos(p.line, next_col(&s, p.col)) };
                let new = r.text.repeat(n);
                if new.is_empty() {
                    return;
                }
                let e = self.edit(id, at, at, &new);
                self.buf_mut().marks.insert('[', at);
                let last = pos(e.line, prev_col(self.buf().text.line(e.line), e.col));
                self.buf_mut().marks.insert(']', last);
                if end {
                    self.set_cur(e);
                } else if new.contains('\n') {
                    self.set_cur(at);
                } else {
                    self.set_cur(pos(e.line, prev_col(self.buf().text.line(e.line), e.col)));
                }
            }
            Shape::Block => {
                let tab = self.buf().width_of_tab();
                let at = if before || s.is_empty() { p.col } else { next_col(&s, p.col) };
                let vis = to_vis(&s, at, tab);
                let rows: Vec<&str> = r.text.split('\n').collect();
                let w = rows.iter().map(|r| crate::grid::text_width(r)).max().unwrap_or(0);
                for (i, row) in rows.iter().enumerate() {
                    let l = p.line + i;
                    if l > self.buf().text.last() {
                        let e = self.buf().text.end();
                        self.edit(id, e, e, "\n");
                    }
                    let line = self.buf().text.line(l).to_string();
                    let c = from_vis(&line, vis, tab);
                    let short = vis.saturating_sub(to_vis(&line, line.len(), tab));
                    let fill = w - crate::grid::text_width(row);
                    let mut new = " ".repeat(short) + &(row.to_string() + &" ".repeat(fill)).repeat(n);
                    if c >= line.len() {
                        new.truncate(new.trim_end().len().max(short));
                    }
                    self.edit(id, pos(l, c), pos(l, c), &new);
                }
                self.set_cur(pos(p.line, at));
            }
        }
    }

    pub fn visual_put(&mut self, reg: Option<char>, n: usize) {
        let Some(r) = self.regs.get(reg) else { return self.leave_visual() };
        let Some(s) = self.visual_span() else { return };
        self.leave_visual();
        let id = self.buf_id();
        match (s.kind, r.shape) {
            (Shape::Lines, _) => {
                let old = self.reg_of(s);
                self.regs.delete(None, old, true);
                let mut lines: Vec<String> = Vec::new();
                for _ in 0..n {
                    lines.extend(r.text.split('\n').map(String::from));
                }
                if let Some(b) = self.bufs.get_mut(&id) {
                    let e = b.replace_lines(s.a.line, s.b.line + 1, &lines);
                    self.moved(id, &e);
                }
                let first = s.a.line;
                self.set_cur(motion::line_start(&self.buf().text, first));
            }
            (Shape::Chars, Shape::Lines) => {
                self.delete(s, None);
                let new = format!("\n{}\n", vec![r.text.as_str(); n].join("\n"));
                self.edit(id, s.a, s.a, &new);
                self.set_cur(motion::line_start(&self.buf().text, s.a.line + 1));
            }
            _ => {
                self.delete(s, None);
                let c = self.buf().text.clamp(s.a);
                self.set_cur(c);
                self.put_reg(r, n, true, false, false);
            }
        }
    }

    // ---- surround

    /// Finds the two texts for a surround character. Tags and functions ask for a name first.
    fn ask_surround(&mut self, c: char, then: impl FnOnce(&mut Editor, (String, String)) + 'static) {
        let two = |a: &str, b: &str| (a.to_string(), b.to_string());
        let pair = match c {
            '(' => two("( ", " )"),
            ')' | 'b' => two("(", ")"),
            '[' => two("[ ", " ]"),
            ']' => two("[", "]"),
            '{' => two("{ ", " }"),
            '}' | 'B' => two("{", "}"),
            '<' => two("< ", " >"),
            '>' => two("<", ">"),
            'q' => two("\"", "\""),
            't' => {
                return self.prompt("Tag", "", move |ed, name| {
                    let word = name.split_whitespace().next().unwrap_or("").to_string();
                    then(ed, (format!("<{name}>"), format!("</{word}>")));
                });
            }
            'f' => return self.prompt("Function name", "", move |ed, name| then(ed, (format!("{name}("), ")".into()))),
            c => two(&c.to_string(), &c.to_string()),
        };
        then(self, pair);
    }

    pub fn surround_change(&mut self, from: char, to: Option<char>) {
        let Some((o, i)) = object::surround(&self.buf().text, self.cur(), from) else {
            self.drop_capture();
            return self.error(format!("No {from} around the cursor"));
        };
        let id = self.buf_id();
        let swap = move |ed: &mut Editor, (l, r): (String, String)| {
            ed.edit(id, i.b, o.b, &r);
            ed.edit(id, o.a, i.a, &l);
            ed.set_cur(pos(o.a.line, o.a.col + l.len()));
        };
        match to {
            Some(c) => self.ask_surround(c, swap),
            None => swap(self, (String::new(), String::new())),
        }
    }

    /// Opens a line above or below and starts to insert.
    pub fn open_line(&mut self, below: bool, n: usize) {
        let id = self.buf_id();
        let p = self.cur();
        let t = &self.buf().text;
        let len = t.line(p.line).len();
        let blank = t.line(p.line).trim().is_empty();
        let cols = if below {
            if blank { self.indent_cols(p.line) } else { self.indent_after(p.line, len) }
        } else {
            self.indent_cols(p.line)
        };
        let indent = self.indent_text(cols);
        let line = if below {
            let e = pos(p.line, len);
            self.edit(id, e, e, &format!("\n{indent}"));
            p.line + 1
        } else {
            self.edit(id, pos(p.line, 0), pos(p.line, 0), &format!("{indent}\n"));
            p.line
        };
        self.set_cur(pos(line, indent.len()));
        self.start_insert(n, true);
        self.own_indent();
    }
}

pub fn markup(kind: &str) -> bool {
    matches!(
        kind,
        "html" | "blade" | "vue" | "svelte" | "xml" | "typescriptreact" | "javascriptreact" | "php" | "markdown"
    )
}

/// The line ends inside a tag that it opened itself.
fn opens_tag(s: &str) -> bool {
    let Some(i) = s.rfind('<') else { return false };
    let tag = &s[i..];
    let named = tag[1..].starts_with(|c: char| c.is_alphabetic() || c == '>');
    if !named || i > 0 && s[..i].ends_with(|c: char| c.is_alphanumeric()) {
        return false;
    }
    let name = tag[1..].split(|c: char| !(c.is_alphanumeric() || "-_.:".contains(c))).next().unwrap_or("");
    const VOID: [&str; 8] = ["br", "img", "input", "hr", "meta", "link", "source", "wbr"];
    !VOID.contains(&name) && !tag.contains("/>") && (tag.ends_with('>') || !tag.contains('>')) && !tag.ends_with("=>")
}
