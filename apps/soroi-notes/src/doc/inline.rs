//! Inline Markdown of the editor: **bold**, *italic*, ~~strike~~, <u>underline</u>, `code`,
//! [text](url), [[page link]] and backslash escapes. A trailing backslash before a newline is a hard break.
//!
//! One parser feeds both the doc builder and the editor colors, so what the editor shows is what gets saved.

use std::ops::Range;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Marks {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub underline: bool,
    pub code: bool,
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Text that ends up in the doc, with its marks.
    Text(Marks),
    /// Syntax only: delimiters, escape backslashes, brackets.
    Delim,
    /// The `](url)` end of a link.
    Href,
    /// The label of a `[[page link]]`, without brackets.
    PageLink(Marks),
    /// The newline of a hard break.
    HardBreak,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub kind: Kind,
}

fn char_at(s: &str, i: usize) -> Option<char> {
    s[i..].chars().next()
}

/// The mark delimiter at `i`, if any. `**` wins over `*`.
fn delim_at(s: &str, i: usize) -> Option<&'static str> {
    let rest = &s[i..];
    ["**", "~~", "</u>", "<u>", "*"].into_iter().find(|d| rest.starts_with(d))
}

/// The end of a code span that opens at `i`, after its closing backtick.
fn code_end(s: &str, i: usize) -> Option<usize> {
    let b = s.as_bytes();
    let mut j = i + 1;
    while j < b.len() {
        match b[j] {
            b'\\' if j + 1 < b.len() => j += 1 + char_at(s, j + 1).map_or(1, char::len_utf8),
            b'`' => return Some(j + 1),
            _ => j += 1,
        }
    }
    None
}

/// True when the delimiter `d` shows up again after `from`, outside escapes and code spans.
fn closes_later(s: &str, from: usize, d: &str) -> bool {
    let b = s.as_bytes();
    let mut j = from;
    while j < b.len() {
        if b[j] == b'\\' {
            j += 1 + char_at(s, j + 1).map_or(0, char::len_utf8);
            continue;
        }
        if b[j] == b'`'
            && let Some(end) = code_end(s, j)
        {
            j = end;
            continue;
        }
        if let Some(found) = delim_at(s, j) {
            if found == d {
                return true;
            }
            j += found.len();
            continue;
        }
        j += char_at(s, j).map_or(1, char::len_utf8);
    }
    false
}

/// For a link that opens with `[` at `i`: the index of `](` and the end after `)`.
fn link_parts(s: &str, i: usize) -> Option<(usize, usize)> {
    let b = s.as_bytes();
    let mut j = i + 1;
    let mid = loop {
        if j + 1 >= b.len() || b[j] == b'\n' {
            return None;
        }
        match b[j] {
            b'\\' => j += 1 + char_at(s, j + 1).map_or(1, char::len_utf8),
            b'`' => j = code_end(s, j)?,
            b'[' if b.get(j + 1) == Some(&b'[') => j = s[j..].find("]]").map(|k| j + k + 2)?,
            b']' if b[j + 1] == b'(' => break j,
            _ => j += 1,
        }
    };
    let mut k = mid + 2;
    while k < b.len() {
        match b[k] {
            b'\\' if k + 1 < b.len() => k += 1 + char_at(s, k + 1).map_or(1, char::len_utf8),
            b')' => return (k > mid + 2).then_some((mid, k + 1)),
            b' ' | b'\n' | b'\t' => return None,
            _ => k += 1,
        }
    }
    None
}

/// Removes backslash escapes.
pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some(n) => out.push(n),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn parse(s: &str) -> Vec<Span> {
    let mut p = Parser {
        s,
        out: Vec::new(),
        marks: Marks::default(),
        text_from: 0,
    };
    p.run(0, s.len());
    p.flush(s.len());
    p.out
}

struct Parser<'a> {
    s: &'a str,
    out: Vec<Span>,
    marks: Marks,
    text_from: usize,
}

impl Parser<'_> {
    fn flush(&mut self, to: usize) {
        if to > self.text_from {
            self.out.push(Span {
                range: self.text_from..to,
                kind: Kind::Text(self.marks.clone()),
            });
        }
        self.text_from = to;
    }

    fn push(&mut self, range: Range<usize>, kind: Kind) {
        self.flush(range.start);
        self.text_from = range.end;
        self.out.push(Span { range, kind });
    }

    fn toggle(&mut self, d: &str) {
        match d {
            "**" => self.marks.bold = !self.marks.bold,
            "*" => self.marks.italic = !self.marks.italic,
            "~~" => self.marks.strike = !self.marks.strike,
            "<u>" => self.marks.underline = true,
            _ => self.marks.underline = false,
        }
    }

    fn is_on(&self, d: &str) -> bool {
        match d {
            "**" => self.marks.bold,
            "*" => self.marks.italic,
            "~~" => self.marks.strike,
            _ => self.marks.underline,
        }
    }

    fn run(&mut self, from: usize, to: usize) {
        let s = self.s;
        let b = s.as_bytes();
        let mut i = from;
        while i < to {
            match b[i] {
                b'\\' if i + 1 < to => {
                    let next = char_at(s, i + 1).unwrap_or('\\');
                    self.push(i..i + 1, Kind::Delim);
                    if next == '\n' {
                        self.push(i + 1..i + 2, Kind::HardBreak);
                    }
                    i += 1 + next.len_utf8();
                }
                b'`' => match code_end(s, i).filter(|&end| end <= to) {
                    Some(end) => {
                        self.push(i..i + 1, Kind::Delim);
                        self.code(i + 1, end - 1);
                        self.push(end - 1..end, Kind::Delim);
                        i = end;
                    }
                    None => i += 1,
                },
                b'[' if b.get(i + 1) == Some(&b'[') => {
                    let close = s[i + 2..to]
                        .find("]]")
                        .map(|k| i + 2 + k)
                        .filter(|&c| !s[i + 2..c].contains('\n') && c > i + 2);
                    match close {
                        Some(c) => {
                            self.push(i..i + 2, Kind::Delim);
                            let mut marks = self.marks.clone();
                            marks.link = None;
                            self.push(i + 2..c, Kind::PageLink(marks));
                            self.push(c..c + 2, Kind::Delim);
                            i = c + 2;
                        }
                        None => i += 2,
                    }
                }
                b'[' if self.marks.link.is_none() => match link_parts(s, i).filter(|&(_, end)| end <= to) {
                    Some((mid, end)) => {
                        self.push(i..i + 1, Kind::Delim);
                        self.marks.link = Some(unescape(&s[mid + 2..end - 1]));
                        self.run(i + 1, mid);
                        self.push(mid..end, Kind::Href);
                        self.marks.link = None;
                        i = end;
                    }
                    None => i += 1,
                },
                _ => match delim_at(s, i) {
                    Some(d) => {
                        // An opener counts only when its closer follows, so "5 * 3" stays text.
                        let ok = match d {
                            "<u>" => !self.marks.underline && closes_later(s, i + 3, "</u>"),
                            "</u>" => self.marks.underline,
                            _ => self.is_on(d) || closes_later(s, i + d.len(), d),
                        };
                        if ok {
                            self.push(i..i + d.len(), Kind::Delim);
                            self.toggle(d);
                        }
                        i += d.len();
                    }
                    None => i += char_at(s, i).map_or(1, char::len_utf8),
                },
            }
        }
    }

    /// The inside of a code span. Only `\\` and `` \` `` escape here.
    fn code(&mut self, from: usize, to: usize) {
        self.flush(from);
        self.marks.code = true;
        let b = self.s.as_bytes();
        let mut i = from;
        while i < to {
            if b[i] == b'\\' && i + 1 < to && matches!(b[i + 1], b'\\' | b'`') {
                self.push(i..i + 1, Kind::Delim);
                i += 2;
            } else {
                i += char_at(self.s, i).map_or(1, char::len_utf8);
            }
        }
        self.flush(to);
        self.marks.code = false;
    }
}

/// Escapes text so `parse` reads it back as plain text.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (i, c) in text.char_indices() {
        let u_tag = c == '<' && (text[i..].starts_with("<u>") || text[i..].starts_with("</u>"));
        if matches!(c, '\\' | '*' | '`' | '~' | '[' | ']') || u_tag {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

pub fn escape_code(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '`') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

pub fn escape_href(href: &str) -> String {
    let mut out = String::with_capacity(href.len());
    for c in href.chars() {
        if matches!(c, '\\' | ')') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(s: &str) -> Vec<(String, Kind)> {
        parse(s).into_iter().map(|sp| (s[sp.range.clone()].to_string(), sp.kind)).collect()
    }

    #[test]
    fn plain_text_is_one_span() {
        assert_eq!(texts("hello"), vec![("hello".into(), Kind::Text(Marks::default()))]);
    }

    #[test]
    fn bold_and_italic() {
        let t = texts("a **b** *c*");
        let bold = Marks {
            bold: true,
            ..Marks::default()
        };
        let italic = Marks {
            italic: true,
            ..Marks::default()
        };
        assert!(t.contains(&("b".into(), Kind::Text(bold))));
        assert!(t.contains(&("c".into(), Kind::Text(italic))));
    }

    #[test]
    fn a_lone_star_stays_text() {
        let t = texts("5 * 3");
        assert!(t.iter().all(|(_, k)| matches!(k, Kind::Text(m) if *m == Marks::default())));
    }

    #[test]
    fn links_and_page_links() {
        let t = texts("see [docs](https://x.dev/a) and [[Roadmap]]");
        let link = Marks {
            link: Some("https://x.dev/a".into()),
            ..Marks::default()
        };
        assert!(t.contains(&("docs".into(), Kind::Text(link))));
        assert!(t.contains(&("](https://x.dev/a)".into(), Kind::Href)));
        assert!(t.contains(&("Roadmap".into(), Kind::PageLink(Marks::default()))));
    }

    #[test]
    fn escapes_and_code() {
        let t = texts(r"\*not\* `a\`b`");
        let code = Marks {
            code: true,
            ..Marks::default()
        };
        assert!(t.contains(&("*not".into(), Kind::Text(Marks::default()))));
        assert!(t.contains(&("`b".into(), Kind::Text(code))));
    }

    #[test]
    fn hard_break() {
        let t = texts("a\\\nb");
        assert!(t.contains(&("\n".into(), Kind::HardBreak)));
    }
}
