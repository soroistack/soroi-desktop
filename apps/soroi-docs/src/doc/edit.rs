//! Edits on a doc. Positions are (block, character) and always sit in a paragraph.

use super::{Align, Block, Doc, Kind, Para, Style};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pos {
    pub block: usize,
    pub ch: usize,
}

impl Pos {
    pub fn new(block: usize, ch: usize) -> Pos {
        Pos { block, ch }
    }
}

impl Doc {
    fn p(&mut self, i: usize) -> &mut Para {
        self.blocks[i].para_mut().expect("positions sit in paragraphs")
    }

    pub fn len_of(&self, i: usize) -> usize {
        self.para(i).map_or(0, Para::len)
    }

    /// The first paragraph at or after `i`, else the last one before it.
    pub fn para_near(&self, i: usize) -> usize {
        (i..self.blocks.len()).chain((0..i.min(self.blocks.len())).rev()).find(|&j| self.para(j).is_some()).unwrap_or(0)
    }

    pub fn clamp(&self, p: Pos) -> Pos {
        let block = if self.para(p.block).is_some() { p.block } else { self.para_near(p.block.min(self.blocks.len().saturating_sub(1))) };
        Pos::new(block, p.ch.min(self.len_of(block)))
    }

    pub fn start(&self) -> Pos {
        Pos::new(self.para_near(0), 0)
    }

    pub fn end(&self) -> Pos {
        let last = (0..self.blocks.len()).rev().find(|&j| self.para(j).is_some()).unwrap_or(0);
        Pos::new(last, self.len_of(last))
    }

    /// The paragraph before or after `i`, skipping tables, images and breaks.
    pub fn next_para(&self, i: usize, forward: bool) -> Option<usize> {
        if forward {
            (i + 1..self.blocks.len()).find(|&j| self.para(j).is_some())
        } else {
            (0..i).rev().find(|&j| self.para(j).is_some())
        }
    }

    /// Types text at `at`. Newlines start new paragraphs, except in a code block.
    pub fn insert_text(&mut self, at: Pos, text: &str, style: &Style) -> Pos {
        let at = self.clamp(at);
        if matches!(self.p(at.block).kind, Kind::Code { .. }) {
            self.p(at.block).insert(at.ch, text, &Style::default());
            return Pos::new(at.block, at.ch + text.chars().count());
        }
        let mut pos = at;
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                pos = self.split(pos);
            }
            let line = line.trim_end_matches('\r');
            self.p(pos.block).insert(pos.ch, line, style);
            pos.ch += line.chars().count();
        }
        pos
    }

    /// A line break inside the paragraph (Shift+Enter).
    pub fn insert_break(&mut self, at: Pos, style: &Style) -> Pos {
        let at = self.clamp(at);
        self.p(at.block).insert(at.ch, "\n", style);
        Pos::new(at.block, at.ch + 1)
    }

    /// Removes everything between `a` and `b`. Paragraphs at both ends join.
    pub fn delete(&mut self, a: Pos, b: Pos) -> Pos {
        let (a, b) = (self.clamp(a.min(b)), self.clamp(a.max(b)));
        if a.block == b.block {
            self.p(a.block).remove(a.ch, b.ch);
            return a;
        }
        let tail = self.p(b.block).slice(b.ch, usize::MAX);
        let head = self.p(a.block);
        head.remove(a.ch, usize::MAX);
        head.append(&tail);
        self.blocks.drain(a.block + 1..=b.block);
        a
    }

    /// Enter: splits the paragraph. A heading ends; an empty list item or quote line leaves the list.
    pub fn split(&mut self, at: Pos) -> Pos {
        let at = self.clamp(at);
        let p = self.p(at.block);
        if p.is_empty() && matches!(p.kind, Kind::Item { .. } | Kind::Quote) {
            self.lift(at.block);
            return at;
        }
        let mut tail = p.slice(at.ch, usize::MAX);
        p.remove(at.ch, usize::MAX);
        if matches!(tail.kind, Kind::Heading(_)) && tail.is_empty() {
            tail.kind = Kind::Paragraph;
        }
        self.blocks.insert(at.block + 1, Block::Para(tail));
        Pos::new(at.block + 1, 0)
    }

    /// Ctrl+Enter: a page break after the cursor's paragraph part.
    pub fn insert_page_break(&mut self, at: Pos) -> Pos {
        let at = self.clamp(at);
        let mut tail = self.p(at.block).slice(at.ch, usize::MAX);
        self.p(at.block).remove(at.ch, usize::MAX);
        if matches!(tail.kind, Kind::Heading(_)) && tail.is_empty() {
            tail.kind = Kind::Paragraph;
        }
        let first_empty = at.ch == 0;
        self.blocks.insert(at.block + 1, Block::PageBreak);
        self.blocks.insert(at.block + 2, Block::Para(tail));
        if first_empty && self.p(at.block).is_empty() && at.block > 0 {
            self.blocks.remove(at.block);
            return Pos::new(at.block + 1, 0);
        }
        Pos::new(at.block + 2, 0)
    }

    /// Takes a list item out one level, and a quote line or top-level item out of its list.
    pub fn lift(&mut self, i: usize) {
        let p = self.p(i);
        p.kind = match p.kind {
            Kind::Item { ordered, depth, start } if depth > 0 => Kind::Item { ordered, depth: depth - 1, start },
            _ => Kind::Paragraph,
        };
    }

    /// Backspace at the start of paragraph `i`. Returns where the cursor goes.
    pub fn join_back(&mut self, i: usize) -> Pos {
        let p = self.p(i);
        if matches!(p.kind, Kind::Item { .. } | Kind::Quote) {
            self.lift(i);
            return Pos::new(i, 0);
        }
        if i == 0 {
            if p.kind != Kind::Paragraph {
                p.kind = Kind::Paragraph;
            }
            return Pos::new(0, 0);
        }
        match &self.blocks[i - 1] {
            Block::Para(prev) if prev.is_empty() => {
                self.blocks.remove(i - 1);
                Pos::new(i - 1, 0)
            }
            Block::Para(prev) => {
                let at = prev.len();
                let cur = self.p(i).clone();
                self.p(i - 1).append(&cur);
                self.blocks.remove(i);
                Pos::new(i - 1, at)
            }
            _ => {
                self.blocks.remove(i - 1);
                Pos::new(i - 1, 0)
            }
        }
    }

    /// Delete at the end of paragraph `i`.
    pub fn join_forward(&mut self, i: usize) -> Pos {
        let at = Pos::new(i, self.len_of(i));
        match self.blocks.get(i + 1) {
            Some(Block::Para(next)) => {
                let next = next.clone();
                self.p(i).append(&next);
                self.blocks.remove(i + 1);
            }
            Some(_) => {
                self.blocks.remove(i + 1);
                self.ensure_editable();
            }
            None => {}
        }
        at
    }

    /// The paragraphs a selection touches.
    pub fn paras_in(&self, a: Pos, b: Pos) -> Vec<usize> {
        (a.block.min(b.block)..=a.block.max(b.block)).filter(|&i| self.para(i).is_some()).collect()
    }

    pub fn restyle(&mut self, a: Pos, b: Pos, f: &dyn Fn(&mut Style)) {
        let (a, b) = (a.min(b), a.max(b));
        for i in self.paras_in(a, b) {
            let from = if i == a.block { a.ch } else { 0 };
            let to = if i == b.block { b.ch } else { usize::MAX };
            let p = self.p(i);
            if !matches!(p.kind, Kind::Code { .. }) {
                p.restyle(from, to, f);
            }
        }
    }

    /// The styles of the selected text, or of the character before a cursor.
    pub fn styles_in(&self, a: Pos, b: Pos) -> Vec<Style> {
        let (a, b) = (a.min(b), a.max(b));
        if a == b {
            return vec![self.para(a.block).map(|p| p.style_at(a.ch)).unwrap_or_default()];
        }
        let mut out = Vec::new();
        for i in self.paras_in(a, b) {
            let p = self.para(i).unwrap();
            let from = if i == a.block { a.ch } else { 0 };
            let to = if i == b.block { b.ch } else { p.len() };
            for s in p.common_style(from, to) {
                if !out.contains(s) {
                    out.push(s.clone());
                }
            }
        }
        if out.is_empty() {
            out.push(self.para(a.block).map(|p| p.style_at(a.ch)).unwrap_or_default());
        }
        out
    }

    pub fn set_kind(&mut self, a: Pos, b: Pos, kind: &Kind) {
        for i in self.paras_in(a, b) {
            let p = self.p(i);
            p.kind = kind.clone();
            if let Kind::Code { .. } = kind {
                p.spans = vec![super::Span { len: p.len(), style: Style::default() }];
                p.spans.retain(|s| s.len > 0);
            }
        }
    }

    pub fn set_align(&mut self, a: Pos, b: Pos, align: Option<Align>) {
        for i in self.paras_in(a, b) {
            self.p(i).align = align;
        }
    }

    /// Turns the paragraphs into a list, or back into paragraphs when all are that list already.
    pub fn toggle_list(&mut self, a: Pos, b: Pos, ordered: bool) {
        let ids = self.paras_in(a, b);
        let all = ids.iter().all(|&i| matches!(self.para(i).map(|p| &p.kind), Some(Kind::Item { ordered: o, .. }) if *o == ordered));
        for i in ids {
            let p = self.p(i);
            p.kind = if all {
                Kind::Paragraph
            } else {
                let depth = if let Kind::Item { depth, .. } = p.kind { depth } else { 0 };
                Kind::Item { ordered, depth, start: 1 }
            };
        }
    }

    /// Tab and Shift+Tab in a list. An item goes one deeper only under an item.
    pub fn indent(&mut self, a: Pos, b: Pos, deeper: bool) -> bool {
        let ids = self.paras_in(a, b);
        let mut any = false;
        for i in ids {
            let prev_depth = match i.checked_sub(1).and_then(|j| self.para(j)) {
                Some(Para { kind: Kind::Item { depth, .. }, .. }) => Some(*depth),
                _ => None,
            };
            let p = self.p(i);
            if let Kind::Item { ordered, depth, start } = p.kind {
                any = true;
                if deeper {
                    if prev_depth.is_some_and(|d| d >= depth) && depth < 8 {
                        p.kind = Kind::Item { ordered, depth: depth + 1, start };
                    }
                } else {
                    self.lift(i);
                }
            }
        }
        any
    }

    /// The blocks between `a` and `b`, for copy.
    pub fn copy(&self, a: Pos, b: Pos) -> Vec<Block> {
        let (a, b) = (a.min(b), a.max(b));
        let mut out = Vec::new();
        for i in a.block..=b.block {
            match &self.blocks[i] {
                Block::Para(p) => {
                    let from = if i == a.block { a.ch } else { 0 };
                    let to = if i == b.block { b.ch } else { usize::MAX };
                    out.push(Block::Para(p.slice(from, to)));
                }
                other => out.push(other.clone()),
            }
        }
        out
    }

    /// Pastes blocks copied in this app. The first and last paragraph join the text around them.
    pub fn paste_blocks(&mut self, at: Pos, blocks: &[Block]) -> Pos {
        let at = self.clamp(at);
        if let [Block::Para(only)] = blocks {
            let mut p = self.p(at.block).clone();
            let tail = p.slice(at.ch, usize::MAX);
            p.remove(at.ch, usize::MAX);
            let mut piece = only.clone();
            piece.kind = p.kind.clone();
            piece.align = p.align;
            p.append(&piece);
            let end = p.len();
            p.append(&tail);
            self.blocks[at.block] = Block::Para(p);
            return Pos::new(at.block, end);
        }
        let tail = self.p(at.block).slice(at.ch, usize::MAX);
        self.p(at.block).remove(at.ch, usize::MAX);
        let mut i = at.block;
        for (n, b) in blocks.iter().enumerate() {
            match (n, b) {
                (0, Block::Para(first)) => self.p(at.block).append(first),
                _ => {
                    i += 1;
                    self.blocks.insert(i, b.clone());
                }
            }
        }
        match &mut self.blocks[i] {
            Block::Para(last) if i != at.block => {
                let end = last.len();
                last.append(&tail);
                Pos::new(i, end)
            }
            _ => {
                self.blocks.insert(i + 1, Block::Para(tail));
                Pos::new(i + 1, 0)
            }
        }
    }

    /// The start and end of the word at `at`.
    pub fn word_at(&self, at: Pos) -> (Pos, Pos) {
        let Some(p) = self.para(at.block) else { return (at, at) };
        let chars: Vec<char> = p.text.chars().collect();
        let word = |c: char| c.is_alphanumeric() || c == '_' || c == '\'';
        let mut a = at.ch.min(chars.len());
        let mut b = a;
        let on_word = chars.get(a).is_some_and(|&c| word(c)) || (a > 0 && word(chars[a - 1]));
        if on_word {
            while a > 0 && word(chars[a - 1]) {
                a -= 1;
            }
            while b < chars.len() && word(chars[b]) {
                b += 1;
            }
        } else if b < chars.len() {
            b += 1;
        }
        (Pos::new(at.block, a), Pos::new(at.block, b))
    }

    /// Ctrl+Left and Ctrl+Right: the next word start or end.
    pub fn word_step(&self, at: Pos, forward: bool) -> Pos {
        let Some(p) = self.para(at.block) else { return at };
        let chars: Vec<char> = p.text.chars().collect();
        let mut i = at.ch.min(chars.len());
        if forward {
            if i == chars.len() {
                return self.next_para(at.block, true).map_or(at, |j| Pos::new(j, 0));
            }
            while i < chars.len() && !chars[i].is_alphanumeric() {
                i += 1;
            }
            while i < chars.len() && chars[i].is_alphanumeric() {
                i += 1;
            }
        } else {
            if i == 0 {
                return self.next_para(at.block, false).map_or(at, |j| Pos::new(j, self.len_of(j)));
            }
            while i > 0 && !chars[i - 1].is_alphanumeric() {
                i -= 1;
            }
            while i > 0 && chars[i - 1].is_alphanumeric() {
                i -= 1;
            }
        }
        Pos::new(at.block, i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(lines: &[&str]) -> Doc {
        Doc { blocks: lines.iter().map(|l| Block::Para(Para::plain(Kind::Paragraph, l))).collect() }
    }

    fn texts(d: &Doc) -> Vec<String> {
        d.blocks.iter().map(|b| b.para().map_or("#".into(), |p| p.text.clone())).collect()
    }

    #[test]
    fn enter_splits_and_backspace_joins() {
        let mut d = doc(&["Hello world"]);
        let at = d.split(Pos::new(0, 5));
        assert_eq!(texts(&d), ["Hello", " world"]);
        assert_eq!(at, Pos::new(1, 0));
        let back = d.join_back(1);
        assert_eq!(texts(&d), ["Hello world"]);
        assert_eq!(back, Pos::new(0, 5));
    }

    #[test]
    fn deletes_across_paragraphs_and_skipped_blocks() {
        let mut d = doc(&["one", "two", "three"]);
        d.blocks.insert(1, Block::PageBreak);
        let at = d.delete(Pos::new(0, 1), Pos::new(3, 2));
        assert_eq!(texts(&d), ["oree"]);
        assert_eq!(at, Pos::new(0, 1));
    }

    #[test]
    fn typing_newlines_makes_paragraphs() {
        let mut d = doc(&["ab"]);
        let at = d.insert_text(Pos::new(0, 1), "x\ny\r\nz", &Style::default());
        assert_eq!(texts(&d), ["ax", "y", "zb"]);
        assert_eq!(at, Pos::new(2, 1));
    }

    #[test]
    fn lists_toggle_indent_and_leave_on_enter() {
        let mut d = doc(&["a", "b"]);
        d.toggle_list(Pos::new(0, 0), Pos::new(1, 0), false);
        assert!(d.indent(Pos::new(1, 0), Pos::new(1, 0), true));
        assert_eq!(d.para(1).unwrap().kind, Kind::Item { ordered: false, depth: 1, start: 1 });
        // The first item has nothing above it to go under.
        d.indent(Pos::new(0, 0), Pos::new(0, 0), true);
        assert_eq!(d.para(0).unwrap().kind, Kind::Item { ordered: false, depth: 0, start: 1 });
        let at = d.split(Pos::new(1, 1));
        assert_eq!(d.para(2).unwrap().kind, Kind::Item { ordered: false, depth: 1, start: 1 });
        d.split(at);
        assert_eq!(d.para(2).unwrap().kind, Kind::Item { ordered: false, depth: 0, start: 1 });
        d.toggle_list(Pos::new(0, 0), Pos::new(2, 0), false);
        assert!(d.blocks.iter().all(|b| b.para().unwrap().kind == Kind::Paragraph));
    }

    #[test]
    fn page_break_splits_the_paragraph() {
        let mut d = doc(&["ab"]);
        let at = d.insert_page_break(Pos::new(0, 1));
        assert_eq!(texts(&d), ["a", "#", "b"]);
        assert_eq!(at, Pos::new(2, 0));
    }

    #[test]
    fn copy_and_paste_keep_styles_and_join_ends() {
        let mut d = doc(&["one", "two"]);
        d.restyle(Pos::new(0, 0), Pos::new(0, 3), &|s| s.bold = true);
        let copied = d.copy(Pos::new(0, 1), Pos::new(1, 2));
        let mut e = doc(&["[]"]);
        let at = e.paste_blocks(Pos::new(0, 1), &copied);
        assert_eq!(texts(&e), ["[ne", "tw]"]);
        assert_eq!(at, Pos::new(1, 2));
        assert!(e.para(0).unwrap().style_at(2).bold);
    }

    #[test]
    fn words() {
        let d = doc(&["Hi there, you"]);
        assert_eq!(d.word_at(Pos::new(0, 5)), (Pos::new(0, 3), Pos::new(0, 8)));
        assert_eq!(d.word_step(Pos::new(0, 0), true), Pos::new(0, 2));
        assert_eq!(d.word_step(Pos::new(0, 13), false), Pos::new(0, 10));
    }
}
