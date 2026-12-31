//! Insert and replace mode: typing, pairs, closing tags and indent.

use crate::editor::{Editor, Mode};
use crate::key::{Code, Input, Key};
use crate::motion;
use crate::object;
use crate::ops::markup;
use crate::register::Shape;
use crate::text::{Class, Pos, char_at, class, from_vis, indent_of, next_col, pos, prev_col, to_vis};

/// The other lines of a block that get the typed text.
#[derive(Clone, Debug)]
pub struct Block {
    pub lines: (usize, usize),
    /// The screen column.
    pub col: usize,
    /// At the end of each line.
    pub end: bool,
    /// Fills short lines with spaces.
    pub pad: bool,
    /// Where the cursor goes at the end, if not next to the text.
    pub home: Option<usize>,
}

#[derive(Clone, Debug, Default)]
pub struct Insert {
    /// How often the typed text goes in.
    count: usize,
    /// Every repeat gets its own line.
    open: bool,
    inputs: Vec<Input>,
    pub start: Pos,
    /// The length of the first line at the start.
    len: usize,
    block: Option<Block>,
    /// A line whose indent goes away again when nothing is typed.
    indent: Option<usize>,
    /// The characters that replace mode typed over.
    over: Vec<Option<String>>,
    /// `C-r` and `C-v` wait for a key.
    wait: Option<char>,
    /// The number of a character after `C-v`.
    code: String,
    /// `C-o`: one normal command, then back. Holds if the cursor was after the end of the line.
    pub once: Option<bool>,
}

const PAIRS: [(char, char); 3] = [('(', ')'), ('[', ']'), ('{', '}')];

impl Editor {
    pub fn start_insert(&mut self, n: usize, open: bool) {
        self.mode = Mode::Insert;
        self.message = None;
        let cur = self.cur();
        self.buf_mut().undo.cursor(cur);
        self.insert = Some(Insert { count: n, open, start: self.cur(), len: self.line().len(), ..Insert::default() });
    }

    pub fn insert_block(&mut self, b: Block) {
        if let Some(i) = &mut self.insert {
            i.block = Some(b);
        }
    }

    pub fn own_indent(&mut self) {
        let line = self.cur().line;
        if let Some(i) = &mut self.insert {
            i.indent = Some(line);
        }
    }

    /// Replaces what the last key put into the repeats, for an accepted completion.
    pub fn rewrite_typed(&mut self, with: &[Input]) {
        if let Some(i) = &mut self.insert {
            i.inputs.pop();
            i.inputs.extend_from_slice(with);
        }
    }

    pub fn insert_input(&mut self, i: Input) {
        let Some(ins) = &mut self.insert else { return };
        ins.inputs.push(i.clone());
        match i {
            Input::Key(k) => self.insert_key(k),
            Input::Text(t) => {
                self.forget_indent();
                self.paste_text(&t);
            }
            Input::Erase(n) => {
                let p = self.cur();
                let col = (0..n).fold(p.col, |c, _| prev_col(self.line(), c));
                let id = self.buf_id();
                let e = self.edit(id, pos(p.line, col), p, "");
                self.set_cur(e);
            }
        }
        self.snippet_follow();
    }

    fn insert_key(&mut self, k: Key) {
        let Some(ins) = &mut self.insert else { return };
        match (ins.wait.take(), k) {
            (_, Key::ESC) => self.put_code(),
            (Some('r'), k) => {
                if let Some(c) = k.char()
                    && let Some(r) = self.regs.get(Some(c))
                {
                    let end = if r.shape == Shape::Lines { "\n" } else { "" };
                    self.paste_text(&(r.text + end));
                }
                return;
            }
            (Some(_), k) if k.char().is_some_and(|c| takes_digit(&ins.code, c)) => {
                ins.code.extend(k.char());
                let long = if ins.code.starts_with('u') { 5 } else { 3 };
                if ins.code.len() < long {
                    ins.wait = Some('v');
                } else {
                    self.put_code();
                }
                return;
            }
            (Some(_), _) if !ins.code.is_empty() => self.put_code(),
            (Some(_), k) => {
                let c = match k.code {
                    Code::Tab => '\t',
                    Code::Char(c) if k.ctrl => ((c.to_ascii_uppercase() as u8) ^ 64) as char,
                    Code::Char(c) => c,
                    _ => return,
                };
                self.paste_text(&c.to_string());
                return;
            }
            _ => {}
        }
        if self.own_insert_map() || (k != Key::ESC && self.complete_key(k)) {
            return;
        }
        let p = self.cur();
        let id = self.buf_id();
        match k {
            Key::ESC => self.leave_insert(),
            k if k.is_ctrl('c') => self.leave_insert(),
            k if k.is_ctrl('o') => {
                let end = p.col >= self.line().len() && p.col > 0;
                if let Some(i) = &mut self.insert {
                    i.once = Some(end);
                }
                if let Some(c) = &mut self.capture {
                    c.inputs.pop();
                    c.inputs.push(Input::Key(Key::ESC));
                }
                self.mode = Mode::Normal;
            }
            k if k.is_ctrl('r') || k.is_ctrl('v') || k.is_ctrl('q') => {
                if let Some(i) = &mut self.insert {
                    i.wait = Some(if k.is_ctrl('r') { 'r' } else { 'v' });
                }
            }
            k if k.is_ctrl('w') || (k.code == Code::Backspace && (k.ctrl || k.alt)) => self.erase_to(true),
            k if k.is_ctrl('u') => self.erase_to(false),
            k if k.is_ctrl('t') || k.is_ctrl('d') => {
                self.completion = None;
                self.complete_token += 1;
                let right = k.is_ctrl('t');
                let width = self.buf().width;
                let old = self.line().len();
                let cols = self.indent_cols(p.line);
                let new = if right { (cols / width + 1) * width } else { cols.saturating_sub(1) / width * width };
                self.set_indent(p.line, new);
                let len = self.line().len();
                self.set_cur(pos(p.line, (p.col + len).saturating_sub(old)));
            }
            k if k.is_ctrl('s') || k.is_ctrl('k') => self.lsp_signature(),
            k if k.is_ctrl('e') || k.is_ctrl('y') => {
                let from = if k.is_ctrl('e') { p.line + 1 } else { p.line.wrapping_sub(1) };
                let tab = self.buf().width_of_tab();
                let vis = to_vis(self.line(), p.col, tab);
                let s = self.buf().text.line(from);
                let c = char_at(s, from_vis(s, vis, tab));
                if c != '\0' {
                    self.paste_text(&c.to_string());
                }
            }
            k if k.is_ctrl('h') => self.backspace(),
            k if k.is_ctrl('j') => self.new_line(),
            Key { code: Code::Backspace, .. } => self.backspace(),
            Key { code: Code::Delete, .. } => {
                let s = self.line();
                let to = if p.col < s.len() {
                    pos(p.line, next_col(s, p.col))
                } else if p.line < self.buf().text.last() {
                    pos(p.line + 1, 0)
                } else {
                    return;
                };
                self.edit(id, p, to, "");
            }
            Key { code: Code::Enter, .. } => self.new_line(),
            Key { code: Code::Tab, .. } => {
                self.forget_indent();
                let b = self.buf();
                let vis = to_vis(self.line(), p.col, b.width_of_tab());
                let new = if b.tabs { "\t".into() } else { " ".repeat(b.width - vis % b.width) };
                self.paste_text(&new);
            }
            Key { code: Code::Left | Code::Right | Code::Up | Code::Down | Code::Home | Code::End, .. } => self.walk(k),
            k => {
                if let Some(c) = k.char() {
                    self.type_char(c);
                }
            }
        }
    }

    /// Types the character that has the number after `C-v`.
    fn put_code(&mut self) {
        let code = self.insert.as_mut().map(|i| std::mem::take(&mut i.code)).unwrap_or_default();
        let n = match code.strip_prefix('u') {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => code.parse(),
        };
        if let Some(c) = n.ok().and_then(char::from_u32).filter(|c| *c != '\n') {
            self.paste_text(&c.to_string());
        }
    }

    /// Runs an own key like `imap jk = <Esc>`. The first keys are in the text already and go out again.
    fn own_insert_map(&mut self) -> bool {
        let Some(ins) = &self.insert else { return false };
        let tail = |keys: &[Key]| {
            ins.inputs.len() >= keys.len()
                && ins.inputs[ins.inputs.len() - keys.len()..].iter().zip(keys).all(|(i, k)| *i == Input::Key(*k))
        };
        let hit = self.settings.maps.iter().find(|m| m.0 == 'i' && !m.1.is_empty() && tail(&m.1));
        let Some((n, to)) = hit.map(|m| (m.1.len(), m.2.clone())) else { return false };
        let mut with = vec![Input::Erase(n - 1)];
        with.extend(to.into_iter().map(Input::Key));
        let maps = std::mem::take(&mut self.settings.maps);
        self.rewrite_input(vec![]);
        for i in with {
            self.input(i);
        }
        self.settings.maps = maps;
        true
    }

    fn forget_indent(&mut self) {
        if let Some(i) = &mut self.insert {
            i.indent = None;
        }
    }

    /// Takes back an indent that got no text.
    fn drop_indent(&mut self) {
        let p = self.cur();
        let own = self.insert.as_mut().and_then(|i| i.indent.take());
        if own == Some(p.line) && self.line().trim().is_empty() {
            let end = pos(p.line, self.line().len());
            let id = self.buf_id();
            self.edit(id, pos(p.line, 0), end, "");
            self.set_cur(pos(p.line, 0));
        }
    }

    fn leave_insert(&mut self) {
        self.completion = None;
        self.complete_token += 1;
        self.float = None;
        let Some(mut ins) = self.insert.take() else { return };
        let mode = self.mode;
        let id = self.buf_id();
        if ins.count > 1 {
            ins.inputs.pop();
            let inputs = std::mem::take(&mut ins.inputs);
            self.replaying += 1;
            for _ in 1..ins.count {
                if ins.open {
                    self.insert = Some(Insert { indent: ins.indent, ..Insert::default() });
                    self.drop_indent();
                    self.open_line(true, 1);
                } else {
                    self.insert = Some(Insert { start: self.cur(), len: self.line().len(), ..Insert::default() });
                }
                self.mode = mode;
                for i in &inputs {
                    self.insert_input(i.clone());
                }
            }
            self.replaying -= 1;
            ins.indent = self.insert.take().and_then(|i| i.indent);
        }
        self.insert = Some(ins.clone());
        self.drop_indent();
        self.insert = None;
        let p = self.cur();
        if let Some(b) = &ins.block
            && p.line == ins.start.line
        {
            let s = self.line();
            let new = s.get(ins.start.col..(ins.start.col + s.len()).saturating_sub(ins.len)).unwrap_or("").to_string();
            self.fill_block(b, &new);
        }
        let p = self.cur();
        self.buf_mut().marks.insert('^', p);
        let block = ins.block.filter(|_| p.line == ins.start.line).and_then(|b| b.home);
        let col = block.unwrap_or(prev_col(self.line(), p.col));
        self.set_cur(pos(p.line, col));
        self.mode = Mode::Normal;
        self.snippet = None;
        self.rename_tag();
        self.commit();
        if self.replaying == 0 {
            self.autosave(id);
        }
    }

    /// Gives the other tag of a pair the same name, when the insert changed only the name of one.
    fn rename_tag(&mut self) {
        let p = self.cur();
        let b = self.buf();
        let new = self.line();
        let Some(at) = new[..next_col(new, p.col)].rfind('<').filter(|_| markup(b.kind.name)) else { return };
        let Some(old) = b.undo.line_before(p.line, new).filter(|o| o != new && o.len() > at) else { return };
        let name = |s: &str| -> (usize, String) {
            let from = at + 1 + s[at + 1..].starts_with('/') as usize;
            (from, s[from..].chars().take_while(|c| c.is_alphanumeric() || "-_.:".contains(*c)).collect())
        };
        if !old.is_char_boundary(at) || !old[at..].starts_with('<') {
            return;
        }
        let ((from, was), (to, now)) = (name(&old), name(new));
        let only = old[..from] == new[..to] && old[from + was.len()..] == new[to + now.len()..];
        if was == now || !only || (now.is_empty() && !new[to..].starts_with('>')) {
            return;
        }
        let (id, a, now_line) = (b.id, pos(p.line, at), new.to_string());
        // The pair fits only in the text before the change.
        self.buf_mut().text.lines[p.line] = old;
        let other = object::other_tag(&self.buf().text, a);
        self.buf_mut().text.lines[p.line] = now_line;
        let Some(mut q) = other else { return };
        if q.line == p.line && q.col > at {
            q.col = q.col + now.len() - was.len();
        }
        q.col += 1 + self.buf().text.line(q.line)[q.col + 1..].starts_with('/') as usize;
        let end = pos(q.line, q.col + was.len());
        let e = self.edit(id, q, end, &now);
        self.set_cur(p.shift(q, end, e));
    }

    fn fill_block(&mut self, b: &Block, new: &str) {
        if new.is_empty() {
            return;
        }
        let id = self.buf_id();
        let tab = self.buf().width_of_tab();
        for l in b.lines.0..=b.lines.1.min(self.buf().text.last()) {
            let s = self.buf().text.line(l);
            let len = to_vis(s, s.len(), tab);
            if b.end {
                self.edit(id, pos(l, s.len()), pos(l, s.len()), new);
            } else if len >= b.col {
                let c = from_vis(s, b.col, tab);
                self.edit(id, pos(l, c), pos(l, c), new);
            } else if b.pad {
                let e = pos(l, s.len());
                self.edit(id, e, e, &format!("{}{new}", " ".repeat(b.col - len)));
            }
        }
    }

    // ---- typing

    fn type_char(&mut self, c: char) {
        let p = self.cur();
        let id = self.buf_id();
        self.forget_indent();
        if self.mode == Mode::Replace {
            let s = self.line();
            let old = (p.col < s.len()).then(|| s[p.col..next_col(s, p.col)].to_string());
            let end = pos(p.line, p.col + old.as_ref().map_or(0, |o| o.len()));
            if let Some(i) = &mut self.insert {
                i.over.push(old);
            }
            let e = self.edit(id, p, end, &c.to_string());
            self.set_cur(e);
            return;
        }
        let s = self.line().to_string();
        let next = char_at(&s, p.col);
        let before = &s[..p.col];
        let prev = before.chars().next_back().unwrap_or(' ');
        let kind = self.buf().kind.name;
        let word = |c: char| class(c, false) == Class::Word;
        let free = next == '\0' || !(word(next) || "%'[\".`$".contains(next));
        let quote = matches!(c, '"' | '\'' | '`');
        let odd = quote && count_free(before, c) % 2 == 1;
        // The closing one is there already: goes over it.
        if next == c && prev != '\\' {
            let skip = match c {
                ')' | ']' | '}' => {
                    let open = PAIRS.iter().find(|x| x.1 == c).map_or(c, |x| x.0);
                    let n = |x: char| s.chars().filter(|y| *y == x).count();
                    n(open) <= n(c)
                }
                _ => quote && odd,
            };
            if skip {
                self.set_cur(pos(p.line, p.col + c.len_utf8()));
                return self.typed(c);
            }
        }
        let close = match c {
            _ if prev == '\\' || !free => None,
            '(' | '[' | '{' => PAIRS.iter().find(|x| x.0 == c).map(|x| x.1).filter(|close| {
                // The line has a closing one that waits for this one.
                let n = |x: char| s.chars().filter(|y| *y == x).count();
                next != *close || n(*close) <= n(c)
            }),
            '\'' if kind == "rust"
                && (prev == '<' || prev == '&' || prev == '+' || prev == ' ' && before.contains("impl")) =>
            {
                None
            }
            _ if quote && !odd && (c != '\'' || !word(prev)) => Some(c),
            _ => None,
        };
        let mut new = c.to_string();
        new.extend(close);
        if c == '`' && kind == "markdown" && before.ends_with("``") {
            new.push_str("``");
        }
        self.edit(id, p, p, &new);
        let at = pos(p.line, p.col + c.len_utf8());
        self.set_cur(at);
        match c {
            ')' | ']' | '}' if before.trim().is_empty() => self.fix_indent(),
            '/' if before.trim() == "<" && markup(kind) => self.fix_indent(),
            '>' if markup(kind) => {
                let generic =
                    before.rfind('<').is_some_and(|i| before[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_'));
                if let Some(name) = object::open_tag(&self.buf().text, at)
                    && (!generic || !matches!(kind, "typescriptreact" | "javascriptreact" | "php"))
                    && !self.buf().text.line(at.line)[at.col..].starts_with("</")
                {
                    self.edit(id, at, at, &format!("</{name}>"));
                    self.set_cur(at);
                }
            }
            _ => {}
        }
        self.typed(c);
    }

    /// Asks for completions after a typed character.
    fn typed(&mut self, c: char) {
        if self.replaying == 0 && self.mode == Mode::Insert {
            self.complete_typed(c);
        }
    }

    fn fix_indent(&mut self) {
        let p = self.cur();
        let old = self.line().len();
        if let Some(c) = self.indent_for(p.line) {
            self.set_indent(p.line, c);
            let len = self.line().len();
            self.set_cur(pos(p.line, (p.col + len).saturating_sub(old)));
        }
    }

    fn new_line(&mut self) {
        let p = self.cur();
        let id = self.buf_id();
        let s = self.line().to_string();
        let (before, after) = s.split_at(p.col);
        let rest = after.trim_start();
        let skip = after.len() - rest.len();
        let own = self.insert.as_ref().is_some_and(|i| i.indent == Some(p.line)) && s.trim().is_empty();
        let base = self.indent_cols(p.line);
        let blank = before.trim().is_empty();
        let cols = if blank { base } else { self.indent_after(p.line, p.col) };
        let closes = rest.starts_with([')', ']', '}']) || (rest.starts_with("</") && markup(self.buf().kind.name));
        let opened = match rest.chars().next() {
            Some('<') => before.trim_end().ends_with('>'),
            Some(c) => PAIRS.iter().any(|x| x.1 == c && before.trim_end().ends_with(x.0)),
            None => false,
        };
        let from = if own { pos(p.line, 0) } else { p };
        let to = pos(p.line, p.col + skip);
        if closes && opened && !blank {
            let inner = self.indent_text(base + self.buf().width);
            let outer = self.indent_text(base);
            self.edit(id, from, to, &format!("\n{inner}\n{outer}"));
            self.set_cur(pos(p.line + 1, inner.len()));
        } else {
            let indent = self.indent_text(cols);
            self.edit(id, from, to, &format!("\n{indent}"));
            self.set_cur(pos(p.line + 1, indent.len()));
            if closes && !blank {
                self.fix_indent();
            }
        }
        self.own_indent();
        self.completion = None;
    }

    fn backspace(&mut self) {
        let p = self.cur();
        let id = self.buf_id();
        if self.mode == Mode::Replace {
            let old = self.insert.as_mut().and_then(|i| i.over.pop());
            let from = pos(p.line, prev_col(self.line(), p.col));
            if let Some(o) = old {
                self.edit(id, from, p, &o.unwrap_or_default());
            }
            self.set_cur(from);
            return;
        }
        if p.col == 0 {
            if p.line > 0 {
                let e = pos(p.line - 1, self.buf().text.line(p.line - 1).len());
                self.edit(id, e, p, "");
                self.set_cur(e);
            }
            return;
        }
        let s = self.line();
        let from = prev_col(s, p.col);
        let (a, b) = (char_at(s, from), char_at(s, p.col));
        let pair = PAIRS.contains(&(a, b)) || (a == b && matches!(a, '"' | '\'' | '`'));
        let width = self.buf().width;
        let (from, to) = if pair {
            (from, p.col + b.len_utf8())
        } else if s[..p.col].bytes().all(|b| b == b' ') {
            ((p.col - 1) / width * width, p.col)
        } else {
            (from, p.col)
        };
        self.edit(id, pos(p.line, from), pos(p.line, to), "");
        self.set_cur(pos(p.line, from));
        self.complete_erased();
    }

    /// `C-w` takes a word, `C-u` the line up to the cursor. Both stop once where the insert started.
    fn erase_to(&mut self, word: bool) {
        let p = self.cur();
        if p.col == 0 {
            return self.backspace();
        }
        let id = self.buf_id();
        self.commit();
        self.buf_mut().undo.begin(p);
        let start = self.insert.as_ref().map_or(p, |i| i.start);
        let indent = indent_of(self.line()).len();
        let mut to = if word {
            let q = motion::word_back(&self.buf().text, p, false);
            // Only blanks before the cursor: they go first.
            if q.line < p.line { 0 } else { q.col }
        } else if p.col > indent {
            indent
        } else {
            0
        };
        if start.line == p.line && start.col < p.col {
            to = to.max(start.col);
        }
        if self.mode == Mode::Replace {
            while self.cur().col > to {
                self.backspace();
            }
            return;
        }
        self.edit(id, pos(p.line, to), p, "");
        self.set_cur(pos(p.line, to));
        self.complete_erased();
    }

    fn walk(&mut self, k: Key) {
        self.completion = None;
        self.complete_token += 1;
        let p = self.cur();
        self.commit();
        self.forget_indent();
        let t = &self.buf().text;
        let s = t.line(p.line);
        let to = match k.code {
            Code::Left if k.ctrl => motion::word_back(t, p, false),
            Code::Right if k.ctrl => motion::word_fwd(t, p, false, false),
            Code::Left => pos(p.line, prev_col(s, p.col)),
            Code::Right => pos(p.line, next_col(s, p.col)),
            Code::Home => pos(p.line, 0),
            Code::End => pos(p.line, s.len()),
            _ => {
                let line = if k.code == Code::Up { p.line.saturating_sub(1) } else { (p.line + 1).min(t.last()) };
                let id = self.win_id();
                self.go_line(id, line);
                self.cur()
            }
        };
        if !matches!(k.code, Code::Up | Code::Down) {
            self.set_cur(to);
        }
        let len = self.line().len();
        self.buf_mut().undo.begin(to);
        if let Some(i) = &mut self.insert {
            (i.count, i.start, i.len, i.block) = (1, to, len, None);
            i.inputs.clear();
            i.over.clear();
        }
        // `.` repeats only what comes after the arrow key.
        if let Some(c) = &mut self.capture {
            (c.inputs, c.visual) = (vec![Input::Key(Key::ch('i'))], None);
        }
    }

    /// Puts text in as it is.
    pub fn paste_text(&mut self, t: &str) {
        if !self.editable() {
            return;
        }
        let id = self.buf_id();
        let (mut a, mut b) = (self.cur(), self.cur());
        match self.mode {
            Mode::Insert | Mode::Replace => {}
            Mode::Visual(_) => {
                let Some(s) = self.visual_span() else { return };
                self.leave_visual();
                (a, b) = (s.a, s.b);
                if s.kind == crate::register::Shape::Lines {
                    b = pos(s.b.line, self.buf().text.line(s.b.line).len());
                }
            }
            _ => {
                a.col = next_col(self.line(), a.col);
                b = a;
            }
        }
        let e = self.edit(id, a, b, t);
        self.set_cur(e);
        if !matches!(self.mode, Mode::Insert | Mode::Replace) {
            self.set_cur(pos(e.line, prev_col(self.line(), e.col)));
        }
    }

    /// Goes back to insert mode after the one command of `C-o`.
    pub fn end_once(&mut self) {
        let Some(end) = self.insert.as_mut().and_then(|i| i.once.take()) else { return };
        self.mode = Mode::Insert;
        let p = self.cur();
        let len = self.line().len();
        let end = end || self.win().want == usize::MAX;
        if end && len > 0 && p.col == crate::text::last_col(self.line()) {
            self.set_cur(pos(p.line, len));
        }
        let (p, len) = (self.cur(), self.line().len());
        if let Some(i) = &mut self.insert {
            (i.count, i.start, i.len) = (1, p, len);
        }
        self.capture_dot(&[Key::ch('i')], None);
    }
}

/// The key goes on with the number of a character: up to three digits, or `u` and four hex digits.
fn takes_digit(code: &str, c: char) -> bool {
    match code.starts_with('u') {
        true => c.is_ascii_hexdigit(),
        false => c.is_ascii_digit() || (code.is_empty() && c == 'u'),
    }
}

/// How often a quote stands in the text without a backslash.
fn count_free(s: &str, q: char) -> usize {
    let mut skip = false;
    s.chars()
        .filter(|c| {
            let hit = *c == q && !skip;
            skip = *c == '\\' && !skip;
            hit
        })
        .count()
}
