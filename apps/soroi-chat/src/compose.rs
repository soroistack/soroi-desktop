//! Writing a message: the text field's content, its files, and the formatting keys. The functions work
//! on a text and a selection in bytes, and return the new selection.

use std::ops::Range;

use crate::model::{Attachment, Quote};
use crate::text::prefix_len;

pub enum UploadState {
    Uploading,
    Done(Attachment),
}

pub struct Upload {
    pub ticket: u64,
    pub name: String,
    pub size: u64,
    pub state: UploadState,
}

#[derive(Default)]
pub struct Composer {
    pub text: String,
    pub files: Vec<Upload>,
    pub quote: Option<Quote>,
    /// The message being edited. `kept` is the unsent text from before.
    pub editing: Option<String>,
    pub kept: String,
    /// The highlighted row of the "@" or ":" list, and the query it was closed for with Esc.
    pub index: usize,
    pub closed: String,
    /// The open link form: the address and the text it goes on.
    pub link: Option<(String, Range<usize>)>,
    /// Where the caret goes on the next frame.
    pub select: Option<Range<usize>>,
}

impl Composer {
    pub fn is_empty(&self) -> bool {
        self.text.trim().is_empty() && self.files.is_empty()
    }

    pub fn uploading(&self) -> bool {
        self.files.iter().any(|f| matches!(f.state, UploadState::Uploading))
    }

    pub fn start_editing(&mut self, id: String, body: String) {
        if self.editing.is_none() {
            self.kept = std::mem::take(&mut self.text);
        }
        self.editing = Some(id);
        self.select = Some(body.len()..body.len());
        self.text = body;
    }

    pub fn stop_editing(&mut self) {
        self.editing = None;
        self.text = std::mem::take(&mut self.kept);
        self.select = Some(self.text.len()..self.text.len());
    }
}

fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |i| i + 1)
}

fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |i| at + i)
}

/// Puts `mark` around the selection, or takes it away when it is there.
pub fn toggle_mark(text: &mut String, sel: Range<usize>, mark: &str) -> Range<usize> {
    let n = mark.len();
    let inner = &text[sel.clone()];
    if text[..sel.start].ends_with(mark) && text[sel.end..].starts_with(mark) {
        text.replace_range(sel.end..sel.end + n, "");
        text.replace_range(sel.start - n..sel.start, "");
        return sel.start - n..sel.end - n;
    }
    if inner.len() >= 2 * n && inner.starts_with(mark) && inner.ends_with(mark) {
        let bare = inner[n..inner.len() - n].to_string();
        text.replace_range(sel.clone(), &bare);
        return sel.start..sel.start + bare.len();
    }
    // A mark next to a space is not a mark, so the spaces stay outside.
    let lead = inner.len() - inner.trim_start().len();
    let core = inner.trim().len();
    let (a, b) = if core == 0 {
        (sel.start, sel.start)
    } else {
        (sel.start + lead, sel.start + lead + core)
    };
    text.insert_str(b, mark);
    text.insert_str(a, mark);
    a + n..b + n
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prefix {
    Quote,
    Bullets,
    Numbers,
}

/// Makes the selected lines a quote or a list, or plain again when they all are one.
pub fn toggle_prefix(text: &mut String, sel: Range<usize>, kind: Prefix) -> Range<usize> {
    let (a, b) = (line_start(text, sel.start), line_end(text, sel.end));
    let has = |l: &str| match kind {
        Prefix::Quote => l.starts_with('>'),
        Prefix::Bullets => l.starts_with("- "),
        Prefix::Numbers => prefix_len(l) > 0 && l.starts_with(|c: char| c.is_ascii_digit()),
    };
    let lines: Vec<&str> = text[a..b].split('\n').collect();
    let off = lines.iter().all(|l| has(l));
    let new: Vec<String> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let bare = &l[prefix_len(l)..];
            match kind {
                _ if off => bare.to_string(),
                Prefix::Quote => format!("> {bare}"),
                Prefix::Bullets => format!("- {bare}"),
                Prefix::Numbers => format!("{}. {bare}", i + 1),
            }
        })
        .collect();
    let new = new.join("\n");
    text.replace_range(a..b, &new);
    let end = a + new.len();
    if sel.is_empty() { end..end } else { a..end }
}

/// Puts the selected lines into one code block, or takes the block's fences away.
pub fn toggle_block(text: &mut String, sel: Range<usize>) -> Range<usize> {
    let inside = crate::text::parse(text).into_iter().find_map(|b| match b {
        crate::text::Block::Code { range, text } if range.start <= sel.start && sel.end <= range.end => Some((range, text)),
        _ => None,
    });
    if let Some((range, code)) = inside {
        text.replace_range(range.clone(), &code);
        return range.start..range.start + code.len();
    }
    let (a, b) = (line_start(text, sel.start), line_end(text, sel.end));
    let code = text[a..b].to_string();
    text.replace_range(a..b, &format!("```\n{code}\n```"));
    a + 4..a + 4 + code.len()
}

/// Puts a link on the text in `range`. Without text the address shows.
pub fn insert_link(text: &mut String, range: Range<usize>, href: &str) -> Range<usize> {
    let label = text[range.clone()].replace(['[', ']', '\n'], " ");
    let link = if label.trim().is_empty() {
        href.to_string()
    } else {
        format!("[{label}]({href})")
    };
    text.replace_range(range.clone(), &link);
    let end = range.start + link.len();
    end..end
}

/// The next line. It goes on with a list or a quote, and an empty item leaves it.
pub fn new_line(text: &mut String, sel: Range<usize>) -> Range<usize> {
    let start = line_start(text, sel.start);
    let line = &text[start..line_end(text, sel.start)];
    let len = if in_block(text, sel.start) { 0 } else { prefix_len(line) };
    if len > 0 && sel.start >= start + len {
        if line.len() == len && sel.is_empty() {
            text.replace_range(start..start + len, "");
            return start..start;
        }
        let prefix = match line.split_once(". ").and_then(|(n, _)| n.parse::<u32>().ok()) {
            Some(n) if !line.starts_with(['>', '-']) => format!("{}. ", n + 1),
            _ => format!("{} ", &line[..1]),
        };
        text.replace_range(sel.clone(), &format!("\n{prefix}"));
        let at = sel.start + 1 + prefix.len();
        return at..at;
    }
    text.replace_range(sel.clone(), "\n");
    sel.start + 1..sel.start + 1
}

/// True when the caret is in a code block, also one that is not closed yet. Enter adds a line there.
pub fn in_block(text: &str, at: usize) -> bool {
    text[..at]
        .split('\n')
        .filter(|l| l.trim_start().starts_with("```") && l.matches("```").count() == 1)
        .count()
        % 2
        == 1
}

#[derive(Clone, Debug, PartialEq)]
pub enum Query {
    /// The text after "@", and where the "@" is.
    Person(String, usize),
    Emoji(String, usize),
}

/// The "@part" or ":part" right before the caret.
pub fn query(text: &str, at: usize) -> Option<Query> {
    if in_block(text, at) {
        return None;
    }
    let before = &text[line_start(text, at)..at];
    let base = at - before.len();
    let sign = before.rfind(['@', ':', ' '])?;
    let word = &before[sign + 1..];
    // After a space, "(" or a mark, never inside a word, so an e-mail address or "10:30" opens nothing.
    let opens = match before[..sign].chars().next_back() {
        None => true,
        Some(c) if c.is_whitespace() || c == '(' => true,
        Some('*' | '_' | '~') => !before[..sign].trim_end_matches(['*', '_', '~']).ends_with(char::is_alphanumeric),
        _ => false,
    };
    if !opens {
        return None;
    }
    match before.as_bytes()[sign] {
        b'@' if word.chars().count() <= 30 => Some(Query::Person(word.to_string(), base + sign)),
        b':' if (2..=30).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_alphanumeric() || b"_+-".contains(&b)) => {
            Some(Query::Emoji(word.to_string(), base + sign))
        }
        _ => None,
    }
}

/// Puts `word` at the caret, with a space before it when a word is there.
pub fn insert_word(text: &mut String, sel: Range<usize>, word: &str) -> Range<usize> {
    let gap = text[..sel.start].chars().next_back().is_some_and(|c| !c.is_whitespace());
    let new = format!("{}{word}", if gap { " " } else { "" });
    text.replace_range(sel.clone(), &new);
    let end = sel.start + new.len();
    end..end
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, sel: Range<usize>, f: impl Fn(&mut String, Range<usize>) -> Range<usize>) -> (String, Range<usize>) {
        let mut s = text.to_string();
        let r = f(&mut s, sel);
        (s, r)
    }

    #[test]
    fn marks_toggle_around_the_words() {
        let bold = |t: &mut String, s| toggle_mark(t, s, "**");
        assert_eq!(run("a word b", 1..7, bold), ("a **word** b".into(), 4..8));
        assert_eq!(run("a **word** b", 4..8, bold), ("a word b".into(), 2..6));
        assert_eq!(run("**word**", 0..8, bold), ("word".into(), 0..4));
        assert_eq!(run("a ", 2..2, bold), ("a ****".into(), 4..4));
    }

    #[test]
    fn lists_and_quotes_toggle_and_go_on() {
        let bullets = |t: &mut String, s| toggle_prefix(t, s, Prefix::Bullets);
        let numbers = |t: &mut String, s| toggle_prefix(t, s, Prefix::Numbers);
        assert_eq!(run("a\nb", 0..3, bullets).0, "- a\n- b");
        assert_eq!(run("- a\n- b", 0..7, numbers).0, "1. a\n2. b");
        assert_eq!(run("1. a\n2. b", 0..9, numbers).0, "a\nb");
        assert_eq!(run("1. a", 4..4, new_line), ("1. a\n2. ".into(), 8..8));
        assert_eq!(run("- a\n- ", 6..6, new_line), ("- a\n".into(), 4..4));
        assert_eq!(run("> a", 3..3, new_line).0, "> a\n> ");
        assert_eq!(run("ab", 1..1, new_line).0, "a\nb");
    }

    #[test]
    fn code_blocks_and_links() {
        assert_eq!(run("a\nb", 0..3, toggle_block), ("```\na\nb\n```".into(), 4..7));
        assert_eq!(run("```\na\nb\n```", 4..7, toggle_block), ("a\nb".into(), 0..3));
        assert!(in_block("```ts\nlet a", 10) && !in_block("```\na\n```\n", 10));
        assert_eq!(
            run("see plan", 4..8, |t, s| insert_link(t, s, "https://a.dev")).0,
            "see [plan](https://a.dev)"
        );
    }

    #[test]
    fn suggestions_open_only_at_a_word_start() {
        assert_eq!(query("hi @ma", 6), Some(Query::Person("ma".into(), 3)));
        assert_eq!(query("**@ma", 5), Some(Query::Person("ma".into(), 2)));
        assert_eq!(query("a@ma", 4), None);
        assert_eq!(query("so :ta", 6), Some(Query::Emoji("ta".into(), 3)));
        assert_eq!(query("at 10:30", 8), None);
        assert_eq!(query(":)", 2), None);
        assert_eq!(query("@mari hello", 11), None);
    }
}
