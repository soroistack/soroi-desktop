//! A document in the web editor's format: TipTap (ProseMirror) JSON. The desktop editor works on
//! flat blocks: each paragraph, heading, list item, quote line or code block is one `Para`.
//!
//! A top-level node becomes blocks only when the blocks write back the same JSON. Anything else
//! (tables, images, lists with two paragraphs in one item, unknown marks) stays an `Other` block:
//! shown, never changed, and saved as it came.

pub mod edit;
pub mod json;

use std::sync::Arc;

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    Center,
    Right,
    Justify,
}

impl Align {
    pub const ALL: [Align; 4] = [Align::Left, Align::Center, Align::Right, Align::Justify];

    pub fn key(self) -> &'static str {
        match self {
            Align::Left => "left",
            Align::Center => "center",
            Align::Right => "right",
            Align::Justify => "justify",
        }
    }

    pub fn from_key(s: &str) -> Option<Align> {
        Align::ALL.into_iter().find(|a| a.key() == s)
    }
}

/// The look of a run of text. Strings keep the web's own values, so they write back unchanged.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub code: bool,
    /// CSS font-family, like `Georgia, "Gelasio", "DejaVu Serif", serif`.
    pub font: Option<Arc<str>>,
    /// CSS size, like `12pt`.
    pub size: Option<Arc<str>>,
    pub color: Option<Arc<str>>,
    /// The highlight colour. An empty string is a highlight without a colour (yellow).
    pub highlight: Option<Arc<str>>,
    /// The link mark's attributes as compact JSON.
    pub link: Option<Arc<str>>,
}

impl Style {
    pub fn href(&self) -> Option<String> {
        let v: Value = serde_json::from_str(self.link.as_deref()?).ok()?;
        v["href"].as_str().map(str::to_string)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Paragraph,
    /// Levels 1 to 4.
    Heading(u8),
    /// A list item. `start` is the first number of its ordered list.
    Item { ordered: bool, depth: u8, start: u32 },
    Quote,
    Code { language: Option<Arc<str>> },
}

/// A run of `len` characters with one style.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Span {
    pub len: usize,
    pub style: Style,
}

/// One line-wrapped block of text. `\n` in the text is a line break (a hard break, or a newline
/// in a code block).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Para {
    pub kind: Kind,
    pub align: Option<Align>,
    pub text: String,
    pub spans: Vec<Span>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Para(Para),
    PageBreak,
    Rule,
    /// A top-level node the editor shows but does not change.
    Other(Arc<Value>),
}

impl Block {
    pub fn para(&self) -> Option<&Para> {
        match self {
            Block::Para(p) => Some(p),
            _ => None,
        }
    }

    pub fn para_mut(&mut self) -> Option<&mut Para> {
        match self {
            Block::Para(p) => Some(p),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Doc {
    pub blocks: Vec<Block>,
}

/// The byte offset of character `ch` in `s`.
pub fn byte_at(s: &str, ch: usize) -> usize {
    s.char_indices().nth(ch).map_or(s.len(), |(b, _)| b)
}

impl Para {
    pub fn new(kind: Kind) -> Para {
        Para { kind, align: None, text: String::new(), spans: Vec::new() }
    }

    pub fn plain(kind: Kind, text: &str) -> Para {
        let mut p = Para::new(kind);
        p.insert(0, text, &Style::default());
        p
    }

    pub fn len(&self) -> usize {
        self.spans.iter().map(|s| s.len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Merges equal neighbours and drops empty spans.
    fn tidy(&mut self) {
        let mut out: Vec<Span> = Vec::with_capacity(self.spans.len());
        for s in self.spans.drain(..) {
            if s.len == 0 {
                continue;
            }
            match out.last_mut() {
                Some(last) if last.style == s.style => last.len += s.len,
                _ => out.push(s),
            }
        }
        self.spans = out;
    }

    /// Splits spans so that one starts at `ch`. Returns the index of that span.
    fn cut(&mut self, ch: usize) -> usize {
        let mut at = 0;
        for i in 0..self.spans.len() {
            if at == ch {
                return i;
            }
            let len = self.spans[i].len;
            if ch < at + len {
                let style = self.spans[i].style.clone();
                self.spans[i].len = ch - at;
                self.spans.insert(i + 1, Span { len: at + len - ch, style });
                return i + 1;
            }
            at += len;
        }
        self.spans.len()
    }

    /// The style for text typed at `ch`: the one of the character before, or after at the start.
    pub fn style_at(&self, ch: usize) -> Style {
        let mut at = 0;
        let mut last = None;
        for s in &self.spans {
            if ch <= at + s.len && ch > at {
                return s.style.clone();
            }
            if ch == 0 && at == 0 {
                return s.style.clone();
            }
            at += s.len;
            last = Some(&s.style);
        }
        last.cloned().unwrap_or_default()
    }

    pub fn insert(&mut self, ch: usize, text: &str, style: &Style) {
        let n = text.chars().count();
        if n == 0 {
            return;
        }
        let ch = ch.min(self.len());
        let b = byte_at(&self.text, ch);
        self.text.insert_str(b, text);
        let i = self.cut(ch);
        self.spans.insert(i, Span { len: n, style: style.clone() });
        self.tidy();
    }

    pub fn remove(&mut self, from: usize, to: usize) {
        let (from, to) = (from.min(self.len()), to.min(self.len()));
        if from >= to {
            return;
        }
        let (a, b) = (byte_at(&self.text, from), byte_at(&self.text, to));
        self.text.replace_range(a..b, "");
        let i = self.cut(from);
        let j = self.cut(to);
        self.spans.drain(i..j);
        self.tidy();
    }

    /// The characters `from..to` as a paragraph of the same kind.
    pub fn slice(&self, from: usize, to: usize) -> Para {
        let mut p = self.clone();
        p.remove(to, p.len());
        p.remove(0, from);
        p
    }

    pub fn append(&mut self, other: &Para) {
        self.text.push_str(&other.text);
        self.spans.extend(other.spans.iter().cloned());
        self.tidy();
    }

    pub fn restyle(&mut self, from: usize, to: usize, f: &dyn Fn(&mut Style)) {
        let (from, to) = (from.min(self.len()), to.min(self.len()));
        if from >= to {
            return;
        }
        let i = self.cut(from);
        let j = self.cut(to);
        for s in &mut self.spans[i..j] {
            f(&mut s.style);
        }
        self.tidy();
    }

    /// Each span with its text.
    pub fn runs(&self) -> impl Iterator<Item = (&str, &Style)> {
        let mut b = 0;
        let text = &self.text;
        self.spans.iter().map(move |s| {
            let end = b + text[b..].char_indices().nth(s.len).map_or(text.len() - b, |(i, _)| i);
            let run = &text[b..end];
            b = end;
            (run, &s.style)
        })
    }

    /// The styles of the spans that touch `from..to`.
    pub fn common_style(&self, from: usize, to: usize) -> Vec<&Style> {
        let mut at = 0;
        let mut out = Vec::new();
        for s in &self.spans {
            if at < to && at + s.len > from {
                out.push(&s.style);
            }
            at += s.len;
        }
        out
    }
}

impl Default for Doc {
    fn default() -> Self {
        Doc { blocks: vec![Block::Para(Para::new(Kind::Paragraph))] }
    }
}

impl Doc {
    /// Keeps the cursor somewhere to go: a doc starts empty with a paragraph, and ends with one
    /// when its last block is a table, image or break.
    pub fn ensure_editable(&mut self) {
        if !matches!(self.blocks.last(), Some(Block::Para(_))) {
            self.blocks.push(Block::Para(Para::new(Kind::Paragraph)));
        }
    }

    /// The text of the doc, one line per block, for search and the list.
    pub fn plain_text(&self) -> String {
        let mut lines = Vec::new();
        for b in &self.blocks {
            match b {
                Block::Para(p) => lines.push(p.text.trim().to_string()),
                Block::Other(v) => lines.push(json::node_text(v)),
                _ => {}
            }
        }
        lines.retain(|l| !l.is_empty());
        lines.join("\n")
    }

    pub fn para(&self, i: usize) -> Option<&Para> {
        self.blocks.get(i)?.para()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bold() -> Style {
        Style { bold: true, ..Style::default() }
    }

    #[test]
    fn insert_remove_and_restyle_keep_spans_tidy() {
        let mut p = Para::plain(Kind::Paragraph, "Hello world");
        p.restyle(6, 11, &|s| s.bold = true);
        assert_eq!(p.spans.len(), 2);
        p.insert(11, "!", &bold());
        assert_eq!(p.spans, vec![Span { len: 6, style: Style::default() }, Span { len: 6, style: bold() }]);
        p.remove(5, 6);
        assert_eq!(p.text, "Helloworld!");
        p.restyle(0, 11, &|s| s.bold = true);
        assert_eq!(p.spans.len(), 1);
        assert_eq!(p.style_at(0), bold());
    }

    #[test]
    fn slices_and_appends_with_multibyte_text() {
        let mut p = Para::plain(Kind::Paragraph, "Tšau õun");
        p.restyle(0, 4, &|s| s.italic = true);
        let tail = p.slice(5, 8);
        assert_eq!(tail.text, "õun");
        assert!(!tail.spans[0].style.italic);
        let mut head = p.slice(0, 4);
        head.append(&tail);
        assert_eq!(head.text, "Tšauõun");
        assert_eq!(head.len(), 7);
        assert_eq!(head.spans.len(), 2);
    }

    #[test]
    fn typing_takes_the_style_before_the_cursor() {
        let mut p = Para::plain(Kind::Paragraph, "ab");
        p.restyle(0, 1, &|s| s.bold = true);
        assert!(p.style_at(1).bold);
        assert!(!p.style_at(2).bold);
        assert!(p.style_at(0).bold);
    }
}
