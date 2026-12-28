//! Runs normal and visual mode commands: motions, jumps and the actions that need no text range.

use std::path::PathBuf;

use crate::buffer::{Buffer, Role};
use crate::editor::{Editor, Mode};
use crate::key::{Input, Key};
use crate::keymap::{Act, Cmd, Move, Op, Target, What};
use crate::motion::{self, Reach};
use crate::object::{self, Object};
use crate::ops::Span;
use crate::register::{Reg, Shape};
use crate::search::Offset;
use crate::text::{Pos, first_nonblank, indent_of, last_col, next_col, pos, prev_col, to_vis, word_at};

impl Editor {
    pub fn execute(&mut self, c: Cmd, keys: &[Key]) {
        let visual = matches!(self.mode, Mode::Visual(_));
        if self.repeats(&c, visual) {
            let shape = visual.then(|| self.visual_shape());
            self.capture_dot(keys, shape);
        }
        let cur = self.cur();
        let id = self.buf_id();
        if let Some(b) = self.bufs.get_mut(&id) {
            b.undo.begin(cur);
        }
        match c.what {
            What::Move(m) => self.do_move(m, c.count),
            What::Select(o) => self.select(o, c.count.unwrap_or(1)),
            What::Op(op, target, force) => {
                if op != Op::Yank && !self.editable() {
                    self.drop_capture();
                    self.leave_visual();
                    return;
                }
                if let Some(Target::Search(fwd)) = target {
                    self.start_command(if fwd { '/' } else { '?' }, "");
                    if let Some(l) = &mut self.cmdline {
                        l.op = Some((c, force));
                    }
                    return;
                }
                match self.op_span(op, target, force, c.count) {
                    Some(s) => self.apply(op, s, c.reg, if visual { c.count.unwrap_or(1) } else { 1 }, c.extra),
                    // Like in Vim with mini.ai: `ci(` without brackets inserts at the cursor.
                    None if op == Op::Change && matches!(target, Some(Target::Object(_))) => {
                        self.start_insert(1, false)
                    }
                    None => {
                        self.drop_capture();
                        self.leave_visual();
                    }
                }
            }
            What::Do(a) => self.act(a, c.count, c.reg),
        }
    }

    fn repeats(&self, c: &Cmd, visual: bool) -> bool {
        match c.what {
            What::Op(op, ..) => op != Op::Yank,
            What::Do(a) => match a {
                Act::Insert
                | Act::InsertLineStart
                | Act::Append
                | Act::AppendLineEnd
                | Act::OpenBelow
                | Act::OpenAbove
                | Act::InsertLast
                | Act::ReplaceMode
                | Act::DeleteChar
                | Act::DeleteCharBack
                | Act::DeleteToEnd
                | Act::ChangeToEnd
                | Act::SubstituteLine
                | Act::ReplaceChar(_)
                | Act::ToggleChar
                | Act::Join
                | Act::JoinRaw
                | Act::Put { .. }
                | Act::Add(_)
                | Act::SurroundDelete(_)
                | Act::SurroundReplace(..)
                | Act::RepeatSubstitute
                | Act::AddLine(_)
                | Act::StageHunk
                | Act::ResetHunk
                | Act::Take(_)
                | Act::BlockInsert(_) => true,
                Act::VisualPut => visual,
                _ => false,
            },
            _ => false,
        }
    }

    // ---- motions

    fn is_jump(m: Move) -> bool {
        use Move::*;
        matches!(
            m,
            GotoLine
                | Top
                | Match
                | Paragraph(_)
                | Sentence(_)
                | Unmatched(_)
                | ViewTop
                | ViewMiddle
                | ViewBottom
                | SearchNext(_)
                | Star(..)
                | Typed(_)
                | Mark(..)
                | Diag(_)
                | Conflict(_)
                | Changed(_)
        )
    }

    pub fn do_move(&mut self, m: Move, count: Option<usize>) {
        // A mark in another file.
        if let Move::Mark(c, line) = m
            && c.is_ascii_uppercase()
            && let Some((id, p)) = self.bufs.values().find_map(|b| Some((b.id, *b.marks.get(&c)?)))
            && id != self.buf_id()
        {
            self.push_jump();
            self.go(id, if line { motion::line_start(&self.bufs[&id].text, p.line) } else { p });
            return;
        }
        let before = self.cur();
        let Some((p, _)) = self.resolve(m, count, None) else { return };
        if Self::is_jump(m) {
            if p.line == before.line {
                self.buf_mut().marks.insert('\'', before);
            } else {
                self.push_jump();
            }
        }
        self.arrive(m, p);
        if matches!(m, Move::Diag(_)) {
            self.show_line_diagnostics();
        }
    }

    /// Puts the cursor where a motion ends and keeps the wanted column for the ones that go up and down.
    fn arrive(&mut self, m: Move, p: Pos) {
        use Move::*;
        match m {
            Up | Down | GotoLine | Top | ViewTop | ViewMiddle | ViewBottom | ScreenUp | ScreenDown => {
                self.win_mut().cur = p;
            }
            End => {
                self.set_cur(p);
                self.win_mut().want = usize::MAX;
                self.block_end = true;
            }
            _ => {
                self.set_cur(p);
                self.block_end = false;
            }
        }
        if matches!(self.mode, Mode::Normal) {
            let c = self.cur();
            let s = self.line();
            if c.col >= s.len() {
                let col = last_col(s);
                self.win_mut().cur.col = col;
            }
        }
    }

    /// Where the wanted column is on another line.
    pub fn keep_column(&self, line: usize, past: bool) -> Pos {
        let w = self.win();
        let t = &self.buf().text;
        let line = line.min(t.last());
        let s = t.line(line);
        let col = match w.want {
            usize::MAX => s.len(),
            v => crate::text::from_vis(s, v, self.buf().width_of_tab()),
        };
        pos(line, if past && !s.is_empty() { col } else { col.min(last_col(s)) })
    }

    /// Finds the place a motion goes to. `None` when it cannot move.
    pub fn resolve(&mut self, m: Move, count: Option<usize>, op: Option<Op>) -> Option<(Pos, Reach)> {
        use Move::*;
        use Reach::*;
        let n = count.unwrap_or(1);
        let p = self.cur();
        let past = matches!(self.mode, Mode::Visual(_)) || op.is_some();
        let t = &self.buf().text;
        let s = t.line(p.line);
        Some(match m {
            Left | LeftWrap => {
                let mut q = p;
                for _ in 0..n {
                    if q.col > 0 {
                        q.col = prev_col(t.line(q.line), q.col);
                    } else if m == LeftWrap && q.line > 0 {
                        q = pos(q.line - 1, last_col(t.line(q.line - 1)));
                    }
                }
                if q == p && op.is_some() {
                    return None;
                }
                (q, Exclusive)
            }
            Right | RightWrap => {
                let mut q = p;
                for _ in 0..n {
                    let c = next_col(t.line(q.line), q.col);
                    let end = t.line(q.line).len();
                    if c < end || (past && q.col < end) {
                        q.col = c;
                    } else if m == RightWrap && q.line < t.last() {
                        q = pos(q.line + 1, 0);
                    }
                }
                (q, Exclusive)
            }
            Up | Down => {
                let line = self.line_step(p.line, m == Down, n)?;
                (self.keep_column(line, past && op.is_none()), Line)
            }
            ScreenUp | ScreenDown => (self.screen_step(m == ScreenDown, n)?, Exclusive),
            Start => (pos(p.line, 0), Exclusive),
            FirstChar => (pos(p.line, first_nonblank(s)), Exclusive),
            LineHere | LineDown => {
                let by = if m == LineHere { n - 1 } else { n };
                if by > 0 && p.line == t.last() {
                    return None;
                }
                let line = (p.line + by).min(t.last());
                (motion::line_start(t, line), Line)
            }
            LineUp if p.line == 0 => return None,
            LineUp => (motion::line_start(t, p.line.saturating_sub(n)), Line),
            End => {
                let line = (p.line + n - 1).min(t.last());
                let s = t.line(line);
                (pos(line, if past && op.is_none() { s.len() } else { last_col(s) }), Inclusive)
            }
            LastChar => {
                let line = (p.line + n - 1).min(t.last());
                (pos(line, last_col(t.line(line).trim_end())), Inclusive)
            }
            Middle(text) => {
                let len = to_vis(s, s.len(), self.buf().width_of_tab());
                let to = if text { len * count.unwrap_or(50).min(100) / 100 } else { self.text_width(self.win()) / 2 };
                (pos(p.line, crate::text::from_vis(s, to, self.buf().width_of_tab()).min(last_col(s))), Exclusive)
            }
            Column => (pos(p.line, crate::text::from_vis(s, n - 1, self.buf().width_of_tab())), Exclusive),
            Word(big) => {
                let mut q = p;
                for i in 0..n {
                    q = motion::word_fwd(t, q, big, op.is_some() && i + 1 == n);
                }
                (q, Exclusive)
            }
            WordBack(big) => {
                if p == Pos::default() && op.is_some() {
                    return None;
                }
                ((0..n).fold(p, |q, _| motion::word_back(t, q, big)), Exclusive)
            }
            WordEnd(big) => {
                // `cw` on the last character of a word stays there.
                let stay = op == Some(Op::Change);
                ((0..n).fold(p, |q, i| motion::word_end(t, q, big, stay && i == 0)), Inclusive)
            }
            WordEndBack(big) => ((0..n).fold(p, |q, _| motion::word_end_back(t, q, big)), Inclusive),
            GotoLine => (self.keep_column(count.map_or(t.last(), |c| c - 1), past && op.is_none()), Line),
            Top => (self.keep_column(n - 1, past && op.is_none()), Line),
            Find { c, fwd, till } => {
                self.last_find = Some((c, fwd, till));
                let col = motion::find(self.line(), p.col, c, n, fwd, till, false)?;
                (pos(p.line, col), if fwd { Inclusive } else { Exclusive })
            }
            FindAgain { same } => {
                let (c, fwd, till) = self.last_find?;
                let fwd = fwd == same;
                let col = motion::find(s, p.col, c, n, fwd, till, true)?;
                (pos(p.line, col), if fwd { Inclusive } else { Exclusive })
            }
            Match => match count {
                Some(c) if c > 100 => return None,
                Some(c) => (self.keep_column((c * t.len()).div_ceil(100).max(1) - 1, past && op.is_none()), Line),
                None => (motion::matching(t, p)?, Inclusive),
            },
            Paragraph(down) => {
                let q = motion::paragraph(t, p.line, n, down)?;
                if down && q.line == t.last() && !t.line(q.line).is_empty() && op.is_some() {
                    (pos(q.line, t.line(q.line).len()), Exclusive)
                } else {
                    (q, Exclusive)
                }
            }
            Sentence(down) => {
                let mut q = p;
                for _ in 0..n {
                    let to = motion::sentence(t, q, down);
                    if to == q {
                        return None;
                    }
                    q = to;
                }
                (q, Exclusive)
            }
            Unmatched(c) => {
                let (open, close) = if "()".contains(c) { ('(', ')') } else { ('{', '}') };
                let mut from = p;
                let mut hit = p;
                for _ in 0..n {
                    let (a, b) = motion::around(t, from, open, close)?;
                    hit = if c == open { a } else { b };
                    if hit == p {
                        // On the bracket itself: takes the pair outside of it.
                        from = if a.col > 0 { pos(a.line, prev_col(t.line(a.line), a.col)) } else { return None };
                        let (a, b) = motion::around(t, from, open, close)?;
                        hit = if c == open { a } else { b };
                    }
                    from = hit;
                }
                (hit, Exclusive)
            }
            ViewTop | ViewMiddle | ViewBottom => {
                let w = self.win();
                let (last, _) = self.last_line(w, w.top);
                let so = self.settings.scroll_off.min(w.rect.h.saturating_sub(1) / 2);
                let line = match m {
                    ViewTop => (w.top + (n - 1).max(if w.top == 0 { 0 } else { so })).min(last),
                    ViewMiddle => (w.top + last) / 2,
                    _ => last.saturating_sub((n - 1).max(if last == t.last() { 0 } else { so })).max(w.top),
                };
                (self.keep_column(line, false), Line)
            }
            SearchNext(same) => {
                let fwd = self.search_fwd == same;
                (self.search_from(p, fwd, n)?, self.search_reach())
            }
            Typed(fwd) => (self.search_from(p, fwd, n)?, self.search_reach()),
            Star(fwd, whole) => {
                let (a, b) = word_at(s, p.col)?;
                let word = crate::search::literal(&s[a..b]);
                let pat = if whole { format!("\\<{word}\\>") } else { word };
                self.remember('/', &pat);
                self.search = crate::search::compile(&pat, false).ok();
                (self.search_fwd, self.highlight, self.search_offset) = (fwd, true, None);
                (self.search_from(pos(p.line, a), fwd, n)?, Exclusive)
            }
            Mark(c, line) => {
                let b = self.buf();
                let q = match c {
                    '<' | '>' => b.last_visual.map(|v| if c == '<' { v.0.min(v.1) } else { v.0.max(v.1) }),
                    '`' => b.marks.get(&'\'').copied(),
                    c => b.marks.get(&c).copied(),
                };
                let Some(q) = q else {
                    self.error(format!("Mark {c} is not set"));
                    return None;
                };
                let q = t.clamp(q);
                if line { (motion::line_start(t, q.line), Line) } else { (q, Exclusive) }
            }
            Hunk(fwd) => (self.next_hunk(fwd, n)?, Line),
            Conflict(fwd) => {
                let v = self.buf().conflicts();
                let hit = if fwd {
                    v.iter().find(|c| c.start > p.line).or(v.first())
                } else {
                    v.iter().rev().find(|c| c.start < p.line).or(v.last())
                };
                let Some(line) = hit.map(|c| c.start) else {
                    self.say("No merge conflicts in this file");
                    return None;
                };
                (pos(line, 0), Line)
            }
            Diag(fwd) => {
                let mut v: Vec<Pos> = self.buf().diagnostics().map(|d| d.start).collect();
                v.sort();
                v.dedup();
                let hit = if fwd {
                    v.iter().find(|q| **q > p).or(v.first())
                } else {
                    v.iter().rev().find(|q| **q < p).or(v.last())
                };
                let Some(q) = hit else {
                    self.say("No diagnostics in this file");
                    return None;
                };
                (t.clamp(*q), Exclusive)
            }
            Changed(fwd) => {
                // Sections: lines that start a block at the left edge.
                let opens = |l: usize| {
                    let s = t.line(l);
                    s.starts_with('#')
                        || (s.starts_with(|c: char| c.is_alphabetic() || c == '{') && !s.ends_with([',', ';']))
                };
                let hit = if fwd {
                    (p.line + 1..t.len()).filter(|l| opens(*l)).nth(n - 1).unwrap_or(t.last())
                } else {
                    (0..p.line).rev().filter(|l| opens(*l)).nth(n - 1).unwrap_or(0)
                };
                (pos(hit, 0), Exclusive)
            }
        })
    }

    /// The line `n` steps away. In a diff, folded lines count as one step.
    fn line_step(&self, line: usize, down: bool, n: usize) -> Option<usize> {
        if self.win().side.is_some() {
            return self.diff_step(line, down, n);
        }
        let last = self.buf().text.last();
        if (down && line >= last) || (!down && line == 0) {
            return None;
        }
        Some(if down { (line + n).min(last) } else { line.saturating_sub(n) })
    }

    fn screen_step(&self, down: bool, n: usize) -> Option<Pos> {
        let w = self.win();
        if !w.wrap || w.side.is_some() {
            return Some(self.keep_column(self.line_step(w.cur.line, down, n)?, false));
        }
        let t = &self.buf().text;
        let tab = self.buf().width_of_tab();
        let tw = self.text_width(w);
        let mut line = w.cur.line;
        let mut vis = to_vis(t.line(line), w.cur.col, tab);
        let rows = |l: usize| to_vis(t.line(l), t.line(l).len(), tab).max(1).div_ceil(tw);
        for _ in 0..n {
            if down {
                if vis / tw + 1 < rows(line) {
                    vis += tw;
                } else if line < t.last() {
                    line += 1;
                    vis %= tw;
                }
            } else if vis >= tw {
                vis -= tw;
            } else if line > 0 {
                line -= 1;
                vis += (rows(line) - 1) * tw;
            }
        }
        Some(pos(line, crate::text::from_vis(t.line(line), vis, tab).min(last_col(t.line(line)))))
    }

    fn search_reach(&self) -> Reach {
        match self.search_offset {
            Some(Offset::Lines(_)) => Reach::Line,
            Some(Offset::End(_)) => Reach::Inclusive,
            _ => Reach::Exclusive,
        }
    }

    /// The place of the search offset in a match.
    fn in_match(&self, a: Pos, b: Pos) -> Pos {
        let t = &self.buf().text;
        let (mut p, by) = match self.search_offset {
            None => return a,
            Some(Offset::Lines(n)) => return pos(a.line.saturating_add_signed(n as isize).min(t.last()), 0),
            Some(Offset::Start(n)) => (a, n),
            Some(Offset::End(n)) if b.col == 0 && b.line > a.line => (pos(b.line - 1, last_col(t.line(b.line - 1))), n),
            Some(Offset::End(n)) => (pos(b.line, prev_col(t.line(b.line), b.col)), n),
        };
        let s = t.line(p.line);
        for _ in 0..by.unsigned_abs().min(s.len() as u64) {
            p.col = if by > 0 { next_col(s, p.col).min(last_col(s)) } else { prev_col(s, p.col) };
        }
        p
    }

    pub fn search_from(&mut self, p: Pos, fwd: bool, n: usize) -> Option<Pos> {
        let Some(pat) = self.search.clone() else {
            self.error("No search yet".into());
            return None;
        };
        self.highlight = true;
        let mut at = p;
        let mut around = false;
        for _ in 0..n {
            let mut from = at;
            if matches!(self.search_offset, Some(Offset::Start(_) | Offset::End(_))) {
                // The cursor can stand before the place in a match that starts left of it.
                let hits = pat.all(&self.buf().text, at.line, at.line + 1).into_iter().map(|h| self.in_match(h.0, h.1));
                let near = if fwd { hits.into_iter().find(|q| *q > at) } else { hits.rev().find(|q| *q < at) };
                if let Some(q) = near {
                    at = q;
                    continue;
                }
            }
            loop {
                let Some((a, b, w)) = pat.next(&self.buf().text, from, fwd) else {
                    self.error(format!("Not found: {}", pat.source));
                    return None;
                };
                around |= w;
                let to = self.in_match(a, b);
                let gone = match self.search_offset {
                    Some(Offset::Lines(_)) => to.line.cmp(&at.line),
                    _ => to.cmp(&at),
                };
                // With an offset the cursor can stand on the place of this match already.
                if w || self.search_offset.is_none() || gone.is_gt() == fwd && gone.is_ne() {
                    at = to;
                    break;
                }
                from = a;
            }
        }
        if around {
            self.warn(if fwd { "Search went on at the top" } else { "Search went on at the bottom" }.into());
        }
        Some(at)
    }

    // ---- visual mode

    pub fn start_visual(&mut self, kind: char) {
        self.anchor = self.cur();
        self.block_end = false;
        self.mode = Mode::Visual(kind);
    }

    pub fn leave_visual(&mut self) {
        if let Mode::Visual(k) = self.mode {
            let v = (self.anchor, self.cur(), k);
            self.buf_mut().last_visual = Some(v);
            self.mode = Mode::Normal;
        }
    }

    /// The kind, the lines below the first one and the columns, for `.`.
    fn visual_shape(&self) -> (char, usize, usize) {
        let (a, b) = (self.anchor.min(self.cur()), self.anchor.max(self.cur()));
        let Mode::Visual(k) = self.mode else { return ('v', 0, 0) };
        let t = &self.buf().text;
        let tab = self.buf().width_of_tab();
        let cols = match k {
            'b' if self.block_end => usize::MAX,
            'b' => to_vis(t.line(a.line), a.col, tab).abs_diff(to_vis(t.line(b.line), b.col, tab)),
            _ if a.line == b.line => t.line(a.line)[a.col..b.col].chars().count(),
            _ => b.col,
        };
        (k, b.line - a.line, cols)
    }

    fn select(&mut self, o: Object, count: usize) {
        let Mode::Visual(k) = self.mode else { return };
        let t = &self.buf().text;
        let (a, b) = (self.anchor.min(self.cur()), self.anchor.max(self.cur()));
        let sel = object::Found { a, b: pos(b.line, next_col(t.line(b.line), b.col)), line: false };
        let hit = if self.anchor != self.cur() && !matches!(o.kind, 'w' | 'W' | 's' | 'p') {
            object::wider(t, sel, o)
        } else if self.anchor != self.cur() && self.anchor < self.cur() {
            // Words and paragraphs grow to the end.
            let from = if o.kind == 'p' {
                pos((b.line + 1).min(t.last()), 0)
            } else if sel.b.col < t.line(b.line).len() {
                sel.b
            } else {
                return;
            };
            object::find(t, from, o, count).map(|f| object::Found { a, ..f })
        } else {
            object::find(t, self.cur(), o, count)
        };
        let Some(f) = hit else { return };
        if f.a == f.b && !f.line {
            return;
        }
        let t = &self.buf().text;
        let end = if f.b.col == 0 && f.b.line > f.a.line && !f.line {
            pos(f.b.line - 1, t.line(f.b.line - 1).len())
        } else {
            pos(f.b.line, prev_col(t.line(f.b.line), f.b.col))
        };
        self.anchor = f.a;
        self.mode = Mode::Visual(if f.line {
            'V'
        } else if k == 'V' {
            'v'
        } else {
            k
        });
        self.set_cur(if f.line { pos(end.line, 0) } else { end });
    }

    pub fn repeat(&mut self, count: Option<usize>) {
        let mut dot = self.dot.clone();
        if dot.inputs.is_empty() {
            return;
        }
        if let Some(c) = count {
            let digits = dot
                .inputs
                .iter()
                .take_while(|i| matches!(i, Input::Key(k) if k.char().is_some_and(|c| c.is_ascii_digit())));
            let n = digits.count();
            let new = c.to_string();
            dot.inputs.splice(..n, new.chars().map(|c| Input::Key(Key::ch(c))));
        }
        // `"1p` and then `.` go through the older deletes.
        if let [Input::Key(a), Input::Key(b), ..] = dot.inputs[..]
            && a == Key::ch('"')
            && let Some(c) = b.char().filter(|c| ('1'..'9').contains(c))
        {
            dot.inputs[1] = Input::Key(Key::ch((c as u8 + 1) as char));
            self.dot.inputs = dot.inputs.clone();
        }
        if let Some((k, lines, cols)) = dot.visual {
            let want = self.win().want;
            self.start_visual(k);
            let t = &self.buf().text;
            let a = self.cur();
            let line = (a.line + lines).min(t.last());
            let s = t.line(line);
            let tab = self.buf().width_of_tab();
            let col = match k {
                'b' if cols == usize::MAX => last_col(s),
                'b' => crate::text::from_vis(s, to_vis(t.line(a.line), a.col, tab) + cols, tab),
                _ if lines == 0 => s[a.col..].char_indices().nth(cols).map_or(last_col(s), |(i, _)| a.col + i),
                _ => cols.min(s.len()),
            };
            self.set_cur(self.buf().text.clamp(pos(line, col)));
            match k {
                'V' => self.win_mut().want = want,
                'b' if cols == usize::MAX => self.block_end = true,
                'b' => self.block_width = Some(cols + 1),
                _ => {}
            }
        }
        self.feed(&dot.inputs);
        self.block_width = None;
    }

    // ---- actions

    pub fn act(&mut self, a: Act, count: Option<usize>, reg: Option<char>) {
        let n = count.unwrap_or(1);
        let p = self.cur();
        let visual = matches!(self.mode, Mode::Visual(_));
        let changes = matches!(
            a,
            Act::Insert
                | Act::InsertLineStart
                | Act::Append
                | Act::AppendLineEnd
                | Act::OpenBelow
                | Act::OpenAbove
                | Act::InsertLast
                | Act::ReplaceMode
                | Act::DeleteChar
                | Act::DeleteCharBack
                | Act::DeleteToEnd
                | Act::ChangeToEnd
                | Act::SubstituteLine
                | Act::ReplaceChar(_)
                | Act::ToggleChar
                | Act::Join
                | Act::JoinRaw
                | Act::Put { .. }
                | Act::Undo
                | Act::Redo
                | Act::Add(_)
                | Act::SurroundDelete(_)
                | Act::SurroundReplace(..)
                | Act::AddLine(_)
                | Act::BlockInsert(_)
                | Act::VisualPut
                | Act::ResetHunk
                | Act::Take(_)
        );
        if changes && !self.editable() {
            self.drop_capture();
            return;
        }
        let s = self.line().to_string();
        match a {
            Act::Insert => self.start_insert(n, false),
            Act::InsertLineStart => {
                self.set_cur(pos(p.line, s.len() - s.trim_start_matches([' ', '\t']).len()));
                self.start_insert(n, false);
            }
            Act::Append => {
                self.set_cur(pos(p.line, next_col(&s, p.col)));
                self.start_insert(n, false);
            }
            Act::AppendLineEnd => {
                self.set_cur(pos(p.line, s.len()));
                self.start_insert(n, false);
            }
            Act::InsertLast => {
                let q = self.buf().marks.get(&'^').copied().unwrap_or(p);
                self.set_cur(self.buf().text.clamp(q));
                self.start_insert(n, false);
            }
            Act::OpenBelow | Act::OpenAbove => self.open_line(a == Act::OpenBelow, n),
            Act::ReplaceMode => {
                self.start_insert(n, false);
                self.mode = Mode::Replace;
            }
            Act::DeleteChar
            | Act::DeleteCharBack
            | Act::DeleteToEnd
            | Act::ChangeToEnd
            | Act::SubstituteLine
            | Act::YankLine
                if visual =>
            {
                let block = self.mode == Mode::Visual('b');
                if block && matches!(a, Act::DeleteToEnd | Act::ChangeToEnd) {
                    self.block_end = true;
                } else {
                    self.mode = Mode::Visual('V');
                }
                let Some(span) = self.visual_span() else { return };
                let op = match a {
                    Act::DeleteToEnd => Op::Delete,
                    Act::YankLine => Op::Yank,
                    _ => Op::Change,
                };
                self.apply(op, span, reg, 1, None);
            }
            Act::DeleteChar => {
                if s.is_empty() {
                    return self.set_cur(p);
                }
                let end = (0..n).fold(p.col, |c, _| next_col(&s, c));
                self.apply(Op::Delete, Span::chars(p, pos(p.line, end)), reg, 1, None);
            }
            Act::DeleteCharBack => {
                let from = (0..n).fold(p.col, |c, _| prev_col(&s, c));
                if from < p.col {
                    self.apply(Op::Delete, Span::chars(pos(p.line, from), p), reg, 1, None);
                }
            }
            Act::DeleteToEnd | Act::ChangeToEnd | Act::YankLine => {
                let line = (p.line + n - 1).min(self.buf().text.last());
                let end = pos(line, self.buf().text.line(line).len());
                let op = match a {
                    Act::DeleteToEnd => Op::Delete,
                    Act::ChangeToEnd => Op::Change,
                    _ => Op::Yank,
                };
                self.apply(op, Span::chars(p, end), reg, 1, None);
            }
            Act::SubstituteLine => {
                let last = (p.line + n - 1).min(self.buf().text.last());
                self.apply(Op::Change, Span::lines(p.line, last), reg, 1, None);
            }
            Act::ReplaceChar(c) if visual => {
                if let Some(span) = self.visual_span() {
                    self.apply(Op::Replace, span, reg, 1, Some(c));
                }
            }
            Act::ReplaceChar(c) => self.replace_char(c, n),
            Act::ToggleChar => {
                let end = (0..n).fold(p.col, |c, _| next_col(&s, c));
                self.apply(Op::ToggleCase, Span::chars(p, pos(p.line, end)), None, 1, None);
                self.set_cur(pos(p.line, end));
            }
            Act::Join | Act::JoinRaw => {
                let (from, to) = match self.visual_span().filter(|_| visual) {
                    Some(v) => (v.a.line, self.anchor.max(p).line.max(v.a.line + 1)),
                    None => (p.line, p.line + n.max(2) - 1),
                };
                self.leave_visual();
                self.join(from, to, a == Act::Join);
            }
            Act::Put { before, end, indent } => self.put(reg, n, before, end, indent),
            Act::VisualPut => self.visual_put(reg, n),
            Act::Undo | Act::Redo => self.undo(a == Act::Redo, n),
            Act::Repeat => self.repeat(count),
            Act::RepeatSubstitute => self.command("s"),
            Act::Visual(k) => match self.mode {
                Mode::Visual(now) if now == k => self.leave_visual(),
                Mode::Visual(_) => self.mode = Mode::Visual(k),
                _ => {
                    self.start_visual(k);
                    if n > 1 {
                        match k {
                            'V' => self.do_move(Move::Down, Some(n - 1)),
                            _ => self.do_move(Move::Right, Some(n - 1)),
                        }
                    }
                }
            },
            Act::Reselect => {
                if let Some((a, b, k)) = self.buf().last_visual {
                    let t = &self.buf().text;
                    let (a, b) = (t.clamp(a), t.clamp(b));
                    self.mode = Mode::Visual(k);
                    self.anchor = a;
                    self.set_cur(b);
                }
            }
            Act::SwapEnds => {
                let c = self.cur();
                let a = std::mem::replace(&mut self.anchor, c);
                self.set_cur(a);
            }
            Act::BlockInsert(after) => self.block_insert(after),
            Act::Escape => self.leave_visual(),
            Act::ClearSearch => {
                self.highlight = false;
                self.float = None;
                self.win_mut().inline = None;
                self.lsp.marks.clear();
            }
            Act::Command => match (visual, count) {
                (true, _) => {
                    self.leave_visual();
                    self.start_lines("'<,'>".into(), "Selected lines");
                }
                (_, Some(c)) => self.start_lines(format!(".,.+{}", c - 1), &format!("{c} lines")),
                _ => self.start_command(':', ""),
            },
            Act::Search(fwd) => self.start_command(if fwd { '/' } else { '?' }, ""),
            Act::Record(c) if c.is_ascii_alphanumeric() => self.recording = Some((c, Vec::new())),
            Act::Record(_) => {}
            Act::Play(c) => self.play(c, n),
            Act::SetMark(c) => {
                let c = if c == '`' { '\'' } else { c };
                self.buf_mut().marks.insert(c, p);
            }
            Act::Add(by) => self.add(by * n as i64),
            Act::HalfPage(down) => {
                let by = count.unwrap_or(self.win().rect.h.max(2) / 2);
                self.scroll_page(down, by);
            }
            Act::Page(down) => {
                let by = self.win().rect.h.saturating_sub(2).max(1) * n;
                self.scroll_page(down, by);
            }
            Act::Scroll(down) => {
                let id = self.win_id();
                self.scroll_by(id, if down { n as isize } else { -(n as isize) });
            }
            Act::View(c) => {
                if let Some(l) = count {
                    let q = self.keep_column(l - 1, false);
                    self.win_mut().cur = q;
                }
                self.put_line(c);
            }
            Act::SideScroll(by) => {
                let w = self.win();
                let step = if by.abs() == 2 { self.text_width(w) / 2 } else { n };
                let left = w.left.saturating_add_signed(by.signum() as isize * step as isize);
                self.win_mut().left = left;
            }
            Act::JumpBack => self.jump(true, n),
            Act::JumpForward => self.jump(false, n),
            Act::OlderChange(older) => {
                let b = self.buf_mut();
                let to = if older { b.change_at.checked_sub(n) } else { Some(b.change_at + n) };
                let hit = to.and_then(|i| Some((i, *b.changes.get(i)?)));
                match hit {
                    Some((i, q)) => {
                        b.change_at = i;
                        let id = b.id;
                        self.go(id, q);
                    }
                    None => self.say(if older { "No older change" } else { "No newer change" }),
                }
            }
            Act::AltFile => match self.win().alt.filter(|a| self.bufs.contains_key(a)) {
                Some(b) => self.show(b),
                None => self.error("There is no file before this one".into()),
            },
            Act::FileUnderCursor if self.diff().is_some() => self.open_diff_file(),
            Act::FileUnderCursor => self.file_under_cursor(),
            Act::OpenLink => {
                let s = self.line();
                let url = s
                    .split(|c: char| c.is_whitespace() || "<>\"'`()[]".contains(c))
                    .scan(0, |at, w| {
                        let a = *at;
                        *at += w.len() + 1;
                        Some((a, w))
                    })
                    .find(|(a, w)| w.contains("://") && a + w.len() >= p.col)
                    .map(|(_, w)| w.trim_end_matches(['.', ',', ';', ':']).to_string());
                match url {
                    Some(u) => open_outside(&u),
                    None => self.say("No link under the cursor"),
                }
            }
            Act::FileInfo => {
                let b = self.buf();
                let name = b.path.as_deref().map_or(b.name(), |p| self.short_path(p));
                let total = b.text.len();
                let s = format!("\"{name}\" line {} of {total}, {}%", p.line + 1, (p.line + 1) * 100 / total);
                self.say(s);
            }
            Act::Quit { save } => self.command(if save { "x" } else { "q!" }),
            Act::Window(k) => self.window_key(k, count),
            Act::WindowEqual => self.window_even(),
            Act::WindowSize(by, across) => self.window_grow(across, by * n as i32),
            Act::NextTab(fwd) => {
                let len = self.tabs.len();
                let to = match (fwd, count) {
                    (true, Some(c)) => c - 1,
                    (true, None) => (self.tab + 1) % len,
                    (false, _) => (self.tab + len - n % len) % len,
                };
                self.go_tab(to);
            }
            Act::Pick(what) => self.pick(what),
            Act::Tree => self.toggle_tree(),
            Act::SurroundDelete(c) => self.surround_change(c, None),
            Act::SurroundReplace(a, b) => self.surround_change(a, Some(b)),
            Act::Take(side) => self.take_side(side),
            Act::AddLine(below) => {
                let id = self.buf_id();
                let new = "\n".repeat(n);
                if below {
                    let e = pos(p.line, s.len());
                    self.edit(id, e, e, &new);
                } else {
                    self.edit(id, pos(p.line, 0), pos(p.line, 0), &new);
                    self.set_cur(pos(p.line + n, p.col));
                }
            }
            Act::LineDiagnostics if self.focus_files() => {}
            Act::LineDiagnostics => self.show_line_diagnostics(),
            Act::DiagnosticList => self.diagnostic_list(),
            Act::Hover => self.lsp_hover(),
            Act::Definition => self.lsp_goto("textDocument/definition"),
            Act::Declaration => self.lsp_goto("textDocument/declaration"),
            Act::Implementation => self.lsp_goto("textDocument/implementation"),
            Act::TypeDefinition => self.lsp_goto("textDocument/typeDefinition"),
            Act::References => self.lsp_goto("textDocument/references"),
            Act::Rename => {
                let word = word_at(&s, p.col).map(|(a, b)| s[a..b].to_string()).unwrap_or_default();
                self.start_command('r', &word);
            }
            Act::CodeAction => self.lsp_code_action(),
            Act::Symbols => self.lsp_symbols(false),
            Act::WorkspaceSymbols => self.pick("workspace symbols"),
            Act::Terminal => self.toggle_terminal(),
            Act::InlayHints => {
                self.settings.inlay_hints = !self.settings.inlay_hints;
                self.lsp.hints.clear();
                self.ask_hints_soon();
                self.say(if self.settings.inlay_hints { "Inlay hints are on" } else { "Inlay hints are off" });
            }
            Act::FormatBuffer => {
                self.leave_visual();
                let id = self.buf_id();
                self.format(id, false);
            }
            Act::Blame => self.blame_popup(),
            Act::BlameFile => self.toggle_blame_file(),
            Act::InlineDiff => {
                let h = self.buf().hunks.iter().find(|h| hunk_at(h, p.line)).cloned();
                let w = self.win_mut();
                w.inline = if w.inline.is_some() { None } else { h };
            }
            Act::StageHunk | Act::ResetHunk => {
                let lines = self.visual_span().filter(|_| visual).map(|v| (v.a.line, v.b.line + 1));
                self.leave_visual();
                if a == Act::StageHunk { self.stage_hunk(lines) } else { self.reset_hunk(lines) }
            }
            Act::DiffFiles => self.toggle_files(),
            Act::DiffOpen => self.open_diff(""),
            Act::History => self.open_history(None, None),
            Act::FileHistory => {
                let path = self.buf().path.clone();
                self.open_history(path, None);
            }
            Act::LineHistory => {
                let lines = self.visual_span().map(|v| (v.a.line, v.b.line + 1));
                self.leave_visual();
                let path = self.buf().path.clone();
                self.open_history(path, lines);
            }
            Act::Graph => self.open_graph(),
            Act::Why => self.why_popup(),
            Act::WhyList => self.why_list(),
            Act::WhyPage => self.why_page(),
            Act::WhyToggle => self.why.hidden = !self.why.hidden,
            Act::Database => {
                let b = self.add_buffer(|id| Buffer::new(id, Role::File, "", ""));
                self.new_tab(b);
                self.open_terminal(Some("sqlit".into()), false);
            }
            Act::Projects => self.pick_project(),
            Act::Reviewed => self.toggle_reviewed(),
            Act::Remark => {
                let lines = self.visual_span().filter(|_| visual).map(|v| (v.a.line, v.b.line));
                self.leave_visual();
                self.edit_comment(lines);
            }
            Act::CopyRemarks => self.copy_comments(),
            Act::Fold(c) => self.fold_diff(c),
            Act::Ex(c) => self.command(c),
        }
    }

    fn scroll_page(&mut self, down: bool, by: usize) {
        let id = self.win_id();
        if self.win().side.is_some() {
            if let Some(line) = self.diff_step(self.cur().line, down, by) {
                self.go_line(id, line);
            }
            return;
        }
        let w = self.win();
        let last = self.buf().text.last();
        let line = if down { (w.cur.line + by).min(last) } else { w.cur.line.saturating_sub(by) };
        let (bottom, _) = self.last_line(w, w.top);
        let top =
            if down { if bottom >= last { w.top } else { (w.top + by).min(last) } } else { w.top.saturating_sub(by) };
        self.win_mut().top = top;
        self.go_line(id, line);
    }

    fn play(&mut self, c: char, n: usize) {
        let c = if c == '@' { self.last_macro.unwrap_or('@') } else { c };
        if c == ':' {
            if let Some(last) = self.history.get(&':').and_then(|h| h.last()).cloned() {
                self.command(&last);
            }
            return;
        }
        let keys = match self.macros.get(&c.to_ascii_lowercase()) {
            Some(k) => k.clone(),
            // A register with text plays too.
            None => match self.regs.get(Some(c)) {
                Some(r) => crate::key::parse_keys(&r.text).into_iter().map(Input::Key).collect(),
                None => return self.error(format!("Register {c} holds no macro")),
            },
        };
        self.last_macro = Some(c);
        for _ in 0..n {
            let before = self.message.clone();
            self.message = None;
            self.feed(&keys);
            // A failed motion or search ends the run, so `100@q` stops at the end of the file.
            if self.message.as_ref().is_some_and(|m| m.1 == crate::editor::Level::Error) {
                break;
            }
            self.message = self.message.take().or(before);
        }
    }

    fn file_under_cursor(&mut self) {
        let p = self.cur();
        let s = self.line().to_string();
        let is = |c: char| !c.is_whitespace() && !"\"'`<>()[]{},;|*?".contains(c);
        let mut a = p.col;
        while a > 0 && is(crate::text::char_at(&s, prev_col(&s, a))) {
            a = prev_col(&s, a);
        }
        let len: usize = s[a..].chars().take_while(|c| is(*c)).map(|c| c.len_utf8()).sum();
        let word = s[a..a + len].trim_end_matches(['.', ':']).to_string();
        if word.is_empty() {
            return self.error("No file name under the cursor".into());
        }
        let (name, line) = match word.split_once(':') {
            Some((n, l)) => (n.to_string(), l.split(':').next().and_then(|l| l.parse::<usize>().ok())),
            None => (word.clone(), None),
        };
        let here = self.buf().path.as_deref().and_then(|p| p.parent()).map(PathBuf::from);
        let mut bases: Vec<PathBuf> = here.into_iter().chain([self.cwd.clone()]).collect();
        let mut names = vec![name.clone()];
        if let Some(r) = name.strip_prefix("@/").or_else(|| name.strip_prefix("~/")) {
            names.extend([format!("src/{r}"), format!("app/{r}"), r.to_string()]);
            bases.extend(self.cwd.ancestors().skip(1).take(3).map(PathBuf::from));
        }
        let ends =
            ["", ".ts", ".tsx", ".js", ".jsx", ".php", ".rs", ".css", ".lua", "/index.ts", "/index.tsx", "/index.js"];
        for b in &bases {
            for n in &names {
                for e in ends {
                    let f = self.full_path(&b.join(crate::settings::home(&format!("{n}{e}"))));
                    if f.is_file() {
                        self.push_jump();
                        if self.open(&f)
                            && let Some(l) = line
                        {
                            let id = self.buf_id();
                            self.go(id, pos(l.saturating_sub(1), 0));
                        }
                        return;
                    }
                }
            }
        }
        self.error(format!("No file {word}"));
    }

    fn replace_char(&mut self, c: char, n: usize) {
        let p = self.cur();
        let s = self.line().to_string();
        let mut end = p.col;
        for _ in 0..n {
            if end >= s.len() {
                return;
            }
            end = next_col(&s, end);
        }
        let id = self.buf_id();
        if c == '\n' {
            let new = format!("\n{}", indent_of(&s));
            let e = self.edit(id, p, pos(p.line, end), &new);
            self.set_cur(e);
            return;
        }
        let new: String = std::iter::repeat_n(c, n).collect();
        self.edit(id, p, pos(p.line, end), &new);
        self.set_cur(pos(p.line, p.col + c.len_utf8() * (n - 1)));
    }

    /// Joins the lines `from` to `to`.
    pub fn join(&mut self, from: usize, to: usize, space: bool) {
        let id = self.buf_id();
        let to = to.min(self.buf().text.last());
        for _ in from..to {
            let t = &self.buf().text;
            let (a, b) = (t.line(from).to_string(), t.line(from + 1).to_string());
            let skip = if space { b.len() - b.trim_start().len() } else { 0 };
            let rest = &b[skip..];
            let gap = if !space || a.is_empty() || a.ends_with([' ', '\t']) || rest.starts_with(')') || rest.is_empty()
            {
                ""
            } else {
                " "
            };
            self.edit(id, pos(from, a.len()), pos(from + 1, skip), gap);
            let s = self.buf().text.line(from);
            self.set_cur(pos(from, if gap.is_empty() && rest.is_empty() { last_col(s) } else { a.len() }));
        }
    }

    fn undo(&mut self, redo: bool, n: usize) {
        let id = self.buf_id();
        for i in 0..n {
            let Some((edits, line, col)) = self.buf_mut().step(redo) else {
                if i == 0 {
                    self.say(if redo { "Already at the newest change" } else { "Already at the oldest change" });
                }
                break;
            };
            for e in &edits {
                self.moved(id, e);
            }
            match col {
                Some(c) => self.set_cur(self.buf().text.clamp(pos(line, c))),
                None => self.win_mut().cur = self.keep_column(line, false),
            }
        }
    }

    /// Adds to the number at or after the cursor, or to the first one in each selected line.
    fn add(&mut self, by: i64) {
        let id = self.buf_id();
        if let Some(v) = self.visual_span().filter(|_| matches!(self.mode, Mode::Visual(_))) {
            self.leave_visual();
            for l in v.a.line..=v.b.line {
                let from = if l == v.a.line && v.kind == Shape::Chars { v.a.col } else { 0 };
                if let Some((a, b, new, _)) = number_at(self.buf().text.line(l), from, by, true) {
                    self.edit(id, pos(l, a), pos(l, b), &new);
                }
            }
            self.set_cur(v.a);
            return;
        }
        let p = self.cur();
        let Some((a, b, new, len)) = number_at(self.line(), p.col, by, false) else { return };
        self.edit(id, pos(p.line, a), pos(p.line, b), &new);
        self.set_cur(pos(p.line, a + len - 1));
    }

    pub fn reg_of(&self, s: Span) -> Reg {
        let t = &self.buf().text;
        match s.kind {
            Shape::Lines => Reg { text: t.lines[s.a.line..=s.b.line].join("\n"), shape: Shape::Lines },
            Shape::Chars => Reg { text: t.slice(s.a, s.b), shape: Shape::Chars },
            Shape::Block => {
                let rows: Vec<String> = (s.a.line..=s.b.line)
                    .map(|l| {
                        let (a, b) = self.block_cols(s, l);
                        t.line(l)[a..b].to_string()
                    })
                    .collect();
                Reg { text: rows.join("\n"), shape: Shape::Block }
            }
        }
    }
}

pub fn hunk_at(h: &crate::git::Hunk, line: usize) -> bool {
    h.new.contains(&line) || (h.new.is_empty() && (h.new.start == line || h.new.start == line + 1))
}

/// The number to change: its range, the new text and the length up to the cursor's new place.
fn number_at(s: &str, col: usize, by: i64, from_here: bool) -> Option<(usize, usize, String, usize)> {
    let b = s.as_bytes();
    let digit = |i: usize| b.get(i).is_some_and(|c| c.is_ascii_digit());
    let hex = |i: usize| b.get(i).is_some_and(|c| c.is_ascii_hexdigit());
    // Hex numbers first: the cursor can be on any part of `0x1f`. A plain number before one wins.
    let plain = (col..b.len()).find(|i| digit(*i)).unwrap_or(b.len());
    let mut i = 0;
    while i + 2 < b.len() {
        if b[i] == b'0' && matches!(b[i + 1], b'x' | b'X') && hex(i + 2) {
            let mut e = i + 2;
            while hex(e) {
                e += 1;
            }
            if e > col && i > plain {
                break;
            }
            if e > col {
                let n = u64::from_str_radix(&s[i + 2..e], 16).ok()?.wrapping_add_signed(by);
                let new = format!("{}{:0w$x}", &s[i..i + 2], n, w = e - i - 2);
                let len = new.len();
                return Some((i, e, new, len));
            }
            i = e;
        } else {
            i += 1;
        }
    }
    let mut a = col.min(b.len());
    if digit(a) && !from_here {
        while a > 0 && digit(a - 1) {
            a -= 1;
        }
    }
    while a < b.len() && !digit(a) {
        a += 1;
    }
    let mut e = a;
    while digit(e) {
        e += 1;
    }
    if a == e {
        return None;
    }
    // A minus counts when no word stands before it.
    let minus = a > 0 && b[a - 1] == b'-' && !(a > 1 && (b[a - 2].is_ascii_alphanumeric()));
    let from = a - minus as usize;
    let n: i64 = s[from..e].parse().ok()?;
    let v = n.checked_add(by)?;
    let zeros = s[a..e].starts_with('0') && e - a > 1;
    let new = match zeros {
        true => format!("{}{:0w$}", if v < 0 { "-" } else { "" }, v.unsigned_abs(), w = e - a),
        false => v.to_string(),
    };
    let len = new.len();
    Some((from, e, new, len))
}

/// Opens a link or a file with the program the desktop uses for it.
pub fn open_outside(what: &str) {
    // A test must not open windows on the screen of the person who runs it.
    if cfg!(test) {
        return;
    }
    let cmd = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };
    let null = std::process::Stdio::null;
    if let Ok(mut c) = std::process::Command::new(cmd).arg(what).stdin(null()).stdout(null()).stderr(null()).spawn() {
        std::thread::spawn(move || c.wait());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_change_with_their_sign_and_zeros() {
        let f = |s: &str, c, by| number_at(s, c, by, false).map(|(a, b, n, _)| format!("{}{n}{}", &s[..a], &s[b..]));
        assert_eq!(f("a 9 b", 0, 1).unwrap(), "a 10 b");
        assert_eq!(f("x-3", 0, 1).unwrap(), "x-4");
        assert_eq!(f("x -3", 0, 5).unwrap(), "x 2");
        assert_eq!(f("007", 1, 1).unwrap(), "008");
        assert_eq!(f("0x0f", 3, 1).unwrap(), "0x10");
        assert_eq!(f("none", 0, 1), None);
    }
}
