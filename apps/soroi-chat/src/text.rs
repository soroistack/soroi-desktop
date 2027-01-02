//! Message bodies: plain text with the small, strict Markdown of Soroi Chat (message-text.ts on the server).
//! Every piece keeps its byte range, so the message view and the field you write in share one parser.

use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Text(String),
    /// The person's id.
    Mention(String),
    /// A workspace emoji name without the colons.
    Emoji(String),
    Code(String),
    /// "**", a link's address and other characters that do not show in a sent message.
    Markup,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub range: Range<usize>,
    pub kind: Kind,
    pub style: Style,
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// "> ", "- " or "1. " before the text.
    pub prefix: Range<usize>,
    pub pieces: Vec<Piece>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Line(Line),
    Quote(Vec<Line>),
    /// Bullets have no first number.
    List {
        start: Option<u32>,
        items: Vec<Line>,
    },
    Code {
        range: Range<usize>,
        text: String,
    },
}

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Bold,
    Italic,
    Strike,
}

impl Mark {
    fn of(run: &str) -> Option<Mark> {
        match run {
            "**" => Some(Mark::Bold),
            "_" => Some(Mark::Italic),
            "~~" => Some(Mark::Strike),
            _ => None,
        }
    }

    fn sign(self) -> char {
        match self {
            Mark::Bold => '*',
            Mark::Italic => '_',
            Mark::Strike => '~',
        }
    }
}

fn is_word(c: Option<char>) -> bool {
    c.is_some_and(char::is_alphanumeric)
}

/// True when a mark between these two characters can start. It ends one when they are swapped.
fn can_open(mark: Mark, before: Option<char>, after: Option<char>) -> bool {
    if after.is_none_or(char::is_whitespace) {
        return false;
    }
    if !is_word(before) {
        return true;
    }
    if mark == Mark::Italic {
        return false;
    }
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    !(is_word(after) && (digit(before) || digit(after)))
}

/// The length of the web or mail address at the start, as it may stand in "[text](address)".
fn href_len(s: &str) -> Option<usize> {
    let start = ["https://", "http://", "mailto:"].into_iter().find(|p| s.starts_with(p))?.len();
    let plain = |c: char| !c.is_whitespace() && !matches!(c, '(' | ')' | '<' | '>');
    let mut at = start;
    while let Some(c) = s[at..].chars().next() {
        if plain(c) {
            at += c.len_utf8();
        } else if c == '(' {
            let inner = s[at + 1..].find(|c| !plain(c))? + at + 1;
            if !s[inner..].starts_with(')') {
                break;
            }
            at = inner + 1;
        } else {
            break;
        }
    }
    (at > start).then_some(at)
}

pub fn is_link(s: &str) -> bool {
    href_len(s) == Some(s.len())
}

/// A bare link ends before trailing punctuation. A ")" stays when it closes a "(" in the link.
fn trim_link<'a>(url: &'a str, closers: &str) -> &'a str {
    let mut part = url;
    while let Some(c) = part.chars().next_back() {
        let extra = c == ')' && part.matches(')').count() > part.matches('(').count();
        if !(".,;:!?'\"]".contains(c) || closers.contains(c) || extra) {
            break;
        }
        part = &part[..part.len() - c.len_utf8()];
    }
    part
}

enum Token<'a> {
    Mention(&'a str),
    Code(&'a str),
    Link { label: &'a str, href: &'a str },
    Url(&'a str),
    Emoji(&'a str),
    Marks(&'a str),
}

fn token(s: &str) -> Option<(usize, Token<'_>)> {
    match s.as_bytes().first()? {
        b'<' => {
            let id = s.strip_prefix("<@")?.get(..36)?;
            let ok = id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f' | b'-')) && s[38..].starts_with('>');
            ok.then_some((39, Token::Mention(id)))
        }
        b'`' => {
            let end = s[1..].find(['`', '\n'])? + 1;
            (end > 1 && s[end..].starts_with('`')).then(|| (end + 1, Token::Code(&s[1..end])))
        }
        b'[' => {
            let end = s[1..].find(['[', ']', '\n'])? + 1;
            let label = &s[1..end];
            let rest = s[end..].strip_prefix("](")?;
            let len = href_len(rest)?;
            let ok = !label.trim().is_empty() && rest[len..].starts_with(')');
            ok.then(|| (end + 2 + len + 1, Token::Link { label, href: &rest[..len] }))
        }
        b'h' => {
            let start = ["https://", "http://"].into_iter().find(|p| s.starts_with(p))?.len();
            let end = s[start..]
                .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"'))
                .map_or(s.len(), |i| start + i);
            (end > start).then(|| (end, Token::Url(&s[..end])))
        }
        b':' => {
            let end = s[1..].find(|c: char| !matches!(c, 'a'..='z' | '0'..='9' | '_' | '+' | '-'))? + 1;
            let name = &s[1..end];
            let ok = (2..=32).contains(&name.len()) && !name.starts_with(['_', '+', '-']) && s[end..].starts_with(':');
            ok.then_some((end + 1, Token::Emoji(name)))
        }
        c @ (b'*' | b'_' | b'~') => {
            let len = s.bytes().take_while(|b| b == c).count();
            Some((len, Token::Marks(&s[..len])))
        }
        _ => None,
    }
}

/// Reads one line that starts at `base` in the body. Marks without an end stay as typed.
fn inline(line: &str, base: usize, link: Option<&str>) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    // Open marks and the place of each one in `out`.
    let mut open: Vec<(Mark, usize)> = Vec::new();
    let push = |out: &mut Vec<Piece>, range: Range<usize>, kind: Kind, link: Option<&str>| {
        out.push(Piece {
            range: base + range.start..base + range.end,
            kind,
            style: Style::default(),
            link: link.map(str::to_string),
        });
    };
    let mut plain = 0;
    let mut at = 0;
    while at < line.len() {
        let Some((len, tok)) = token(&line[at..]) else {
            at += line[at..].chars().next().map_or(1, char::len_utf8);
            continue;
        };
        if plain < at {
            push(&mut out, plain..at, Kind::Text(line[plain..at].to_string()), link);
        }
        let mut end = at + len;
        let text = |r: Range<usize>| Kind::Text(line[r].to_string());
        match tok {
            Token::Mention(id) => push(&mut out, at..end, Kind::Mention(id.to_string()), link),
            Token::Code(code) => {
                push(&mut out, at..at + 1, Kind::Markup, None);
                push(&mut out, at + 1..end - 1, Kind::Code(code.to_string()), link);
                push(&mut out, end - 1..end, Kind::Markup, None);
            }
            Token::Link { label, href } if link.is_none() => {
                push(&mut out, at..at + 1, Kind::Markup, None);
                out.extend(inline(label, base + at + 1, Some(href)));
                push(&mut out, at + 1 + label.len()..end, Kind::Markup, None);
            }
            Token::Url(url) if link.is_none() => {
                let closers: String = open.iter().map(|(m, _)| m.sign()).collect();
                let url = trim_link(url, &closers);
                end = at + url.len();
                push(&mut out, at..end, text(at..end), Some(url));
            }
            Token::Emoji(name) => push(&mut out, at..end, Kind::Emoji(name.to_string()), link),
            Token::Marks(run) => {
                let (before, after) = (line[..at].chars().next_back(), line[end..].chars().next());
                let mark = Mark::of(run);
                let opened = open.iter().position(|(m, _)| Some(*m) == mark);
                match (mark, opened) {
                    (Some(m), Some(i)) if can_open(m, after, before) => {
                        let start = open[i].1;
                        open.truncate(i);
                        out[start].kind = Kind::Markup;
                        for p in &mut out[start + 1..] {
                            match m {
                                Mark::Bold => p.style.bold = true,
                                Mark::Italic => p.style.italic = true,
                                Mark::Strike => p.style.strike = true,
                            }
                        }
                        push(&mut out, at..end, Kind::Markup, None);
                    }
                    (Some(m), None) if can_open(m, before, after) => {
                        open.push((m, out.len()));
                        push(&mut out, at..end, text(at..end), link);
                    }
                    _ => push(&mut out, at..end, text(at..end), link),
                }
            }
            Token::Link { .. } | Token::Url(_) => push(&mut out, at..end, text(at..end), link),
        }
        at = end;
        plain = end;
    }
    if plain < line.len() {
        push(&mut out, plain..line.len(), Kind::Text(line[plain..].to_string()), link);
    }
    out
}

/// The number and the length of "12. " at the start.
fn numbered(line: &str) -> Option<(u32, usize)> {
    let digits = line.bytes().take_while(u8::is_ascii_digit).count();
    let ok = (1..=3).contains(&digits) && line[digits..].starts_with(". ");
    ok.then(|| (line[..digits].parse().unwrap_or(0), digits + 2))
}

/// The length of the "> ", "- " or "1. " at the start of a line, or 0.
pub fn prefix_len(line: &str) -> usize {
    if line.starts_with("> ") || line.starts_with("- ") {
        2
    } else if line == ">" {
        1
    } else {
        numbered(line).map_or(0, |(_, len)| len)
    }
}

fn lines(blocks: &mut Vec<Block>, text: &str, base: usize) {
    let mut at = base;
    for raw in text.split('\n') {
        let len = prefix_len(raw);
        let line = Line {
            prefix: at..at + len,
            pieces: inline(&raw[len..], at + len, None),
        };
        at += raw.len() + 1;
        let number = numbered(raw).map(|(n, _)| n);
        match blocks.last_mut() {
            _ if len == 0 => blocks.push(Block::Line(line)),
            Some(Block::Quote(rows)) if raw.starts_with('>') => rows.push(line),
            _ if raw.starts_with('>') => blocks.push(Block::Quote(vec![line])),
            // A number out of order starts a new list, so people always see the number they typed.
            Some(Block::List { start, items }) if start.map(|s| s + items.len() as u32) == number => items.push(line),
            _ => blocks.push(Block::List {
                start: number,
                items: vec![line],
            }),
        }
    }
}

/// The next ``` block from `from` on: its range and the range of its text.
fn fence(body: &str, from: usize) -> Option<(Range<usize>, Range<usize>)> {
    let mut at = from;
    while let Some(i) = body[at..].find("```") {
        let start = at + i;
        let ticks = body[start..].bytes().take_while(|b| *b == b'`').count().min(8);
        for len in (3..=ticks).rev() {
            let after = start + len;
            let sign = &body[start..after];
            // The rest of the first line is the language, if the line has no other tick.
            let line = body[after..].find(['\n', '`']).filter(|e| body[after + e..].starts_with('\n'));
            let text = line.map_or(after, |e| after + e + 1);
            if let Some(end) = body[text..].find(sign) {
                return Some((start..text + end + len, text..text + end));
            }
        }
        at = start + 1;
    }
    None
}

pub fn parse(body: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut last = 0;
    // The line break beside a block belongs to the block.
    let push_lines = |blocks: &mut Vec<Block>, from: usize, to: usize| {
        let (mut a, mut b) = (from, to);
        let mut any = true;
        if from > 0 {
            if body[a..b].starts_with('\n') {
                a += 1;
            } else if a == b {
                any = false;
            }
        }
        if any && to < body.len() {
            if a == b && (from == 0 || a > from) {
                any = false;
            } else if body[a..b].ends_with('\n') {
                b -= 1;
            }
        }
        if any {
            lines(blocks, &body[a..b], a);
        }
    };
    while let Some((range, text)) = fence(body, last) {
        push_lines(&mut blocks, last, range.start);
        let code = &body[text];
        blocks.push(Block::Code {
            range: range.clone(),
            text: code.strip_suffix('\n').unwrap_or(code).to_string(),
        });
        last = range.end;
    }
    push_lines(&mut blocks, last, body.len());
    blocks
}

/// The message as it reads, without the markup. For notifications and Activity.
pub fn plain(body: &str, name_of: &dyn Fn(&str) -> String) -> String {
    let line = |l: &Line| -> String {
        l.pieces
            .iter()
            .map(|p| match &p.kind {
                Kind::Text(s) | Kind::Code(s) => s.clone(),
                Kind::Mention(id) => format!("@{}", name_of(id)),
                Kind::Emoji(name) => format!(":{name}:"),
                Kind::Markup => String::new(),
            })
            .collect()
    };
    let mut out: Vec<String> = Vec::new();
    for b in parse(body) {
        match b {
            Block::Line(l) => out.push(line(&l)),
            Block::Quote(rows) => out.extend(rows.iter().map(line)),
            Block::List { start, items } => {
                out.extend(items.iter().enumerate().map(|(i, l)| match start {
                    Some(s) => format!("{}. {}", s as usize + i, line(l)),
                    None => format!("- {}", line(l)),
                }));
            }
            Block::Code { text, .. } => out.push(text),
        }
    }
    out.join("\n")
}

pub fn preview(body: &str, files: &str, max: usize, name_of: &dyn Fn(&str) -> String) -> String {
    let plain = plain(body, name_of).split_whitespace().collect::<Vec<_>>().join(" ");
    if plain.is_empty() {
        return files.to_string();
    }
    if plain.chars().count() <= max {
        plain
    } else {
        plain.chars().take(max).collect::<String>() + "…"
    }
}

/// The first link in the text, for opening it with a key.
pub fn first_link(body: &str) -> Option<String> {
    let of = |lines: &[Line]| lines.iter().flat_map(|l| &l.pieces).find_map(|p| p.link.clone());
    parse(body).iter().find_map(|b| match b {
        Block::Line(l) => of(std::slice::from_ref(l)),
        Block::Quote(lines) | Block::List { items: lines, .. } => of(lines),
        Block::Code { .. } => None,
    })
}

/// The body as people typed it: <@id> back to @Name.
pub fn decode_mentions(body: &str, name_of: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest = body;
    while let Some(i) = rest.find("<@") {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let len = match token(rest) {
            Some((len, Token::Mention(id))) => {
                out.push_str(&name_of(id).map_or(rest[..len].to_string(), |n| format!("@{n}")));
                len
            }
            _ => {
                out.push_str("<@");
                2
            }
        };
        rest = &rest[len..];
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "11111111-1111-4111-8111-111111111111";

    /// The shown pieces of a one-line body: "b" bold, "i" italic, "s" strike, "c" code, "@" mention, ":" emoji.
    fn shown(body: &str) -> Vec<String> {
        let blocks = parse(body);
        let [Block::Line(l)] = &blocks[..] else {
            panic!("one line expected: {blocks:?}")
        };
        let mut out: Vec<String> = Vec::new();
        let mut last = None;
        for p in l.pieces.iter().filter(|p| p.kind != Kind::Markup) {
            let mut look = String::new();
            for (on, c) in [(p.style.bold, 'b'), (p.style.italic, 'i'), (p.style.strike, 's')] {
                if on {
                    look.push(c);
                }
            }
            let text = match &p.kind {
                Kind::Text(s) => s.clone(),
                Kind::Code(s) => {
                    look.push('c');
                    s.clone()
                }
                Kind::Mention(_) => "@".into(),
                Kind::Emoji(n) => format!(":{n}"),
                Kind::Markup => String::new(),
            };
            if let Some(href) = &p.link {
                look.push_str(&format!("({href})"));
            }
            if last.as_ref() == Some(&look) {
                out.last_mut().unwrap().push_str(&text);
            } else {
                out.push(if look.is_empty() { text } else { format!("{look}|{text}") });
            }
            last = Some(look);
        }
        out
    }

    #[test]
    fn links_end_before_punctuation() {
        assert_eq!(
            shown("see https://soroi.dev/a."),
            ["see ", "(https://soroi.dev/a)|https://soroi.dev/a", "."]
        );
        assert_eq!(
            shown("(https://en.wikipedia.org/wiki/Tallinn_(city))")[1],
            "(https://en.wikipedia.org/wiki/Tallinn_(city))|https://en.wikipedia.org/wiki/Tallinn_(city)"
        );
        assert_eq!(shown("**https://soroi.dev**"), ["b(https://soroi.dev)|https://soroi.dev"]);
    }

    #[test]
    fn marks_nest_around_links_mentions_and_emojis() {
        assert_eq!(shown(&format!("run `pnpm dev` <@{ID}>")), ["run ", "c|pnpm dev", " @"]);
        assert_eq!(shown("`https://x.dev **a**`"), ["c|https://x.dev **a**"]);
        assert_eq!(
            shown("**go _:party:_ [here](https://soroi.dev)**"),
            ["b|go ", "bi|:party", "b| ", "b(https://soroi.dev)|here"]
        );
        assert_eq!(shown("**a ~~b**"), ["b|a ~~b"]);
    }

    #[test]
    fn unclear_markup_stays_as_typed() {
        for body in [
            "5 * 3 * 2 and *note*",
            "user_id, _id and __init__",
            "x**2 + y**2, **kwargs",
            "** not bold ** ~~~ **open",
            "[x](javascript:alert(1)) [y](data:text/html,1) [z](/etc)",
            "<img src=x onerror=\"alert(1)\">",
            ">_< -5 2026. aasta",
        ] {
            assert_eq!(shown(body), [body]);
        }
    }

    #[test]
    fn quotes_lists_and_blocks() {
        let shape = |body: &str| -> Vec<String> {
            parse(body)
                .iter()
                .map(|b| match b {
                    Block::Line(l) => format!("line{}", l.pieces.len()),
                    Block::Quote(rows) => format!("quote{}", rows.len()),
                    Block::List { start, items } => format!("list{start:?}x{}", items.len()),
                    Block::Code { text, .. } => format!("code[{text}]"),
                })
                .collect()
        };
        assert_eq!(
            shape("> a\n> b\n- c\n1. d\n2. e\n5. f"),
            ["quote2", "listNonex1", "listSome(1)x2", "listSome(5)x1"]
        );
        assert_eq!(shape("a\n```ts\nconst x = 1;\n```\nb"), ["line1", "code[const x = 1;]", "line1"]);
        assert_eq!(shape("```\na\n```"), ["code[a]"]);
        assert_eq!(shape("a\n\n```b```\n\nc"), ["line1", "line0", "code[b]", "line0", "line1"]);
        assert_eq!(shape("```open"), ["line1"]);
    }

    #[test]
    fn every_byte_of_a_line_belongs_to_one_piece() {
        for body in ["- **a** [b](https://x.dev) `c` é", "> _x_ ~~y~~ :ok: https://a.dev, (z)"] {
            let mut at = 0;
            for b in parse(body) {
                let rows = match b {
                    Block::Quote(rows) | Block::List { items: rows, .. } => rows,
                    _ => panic!(),
                };
                for l in rows {
                    assert_eq!(l.prefix.start, at);
                    at = l.prefix.end;
                    for p in l.pieces {
                        assert_eq!(p.range.start, at);
                        at = p.range.end;
                    }
                }
            }
            assert_eq!(at, body.len());
        }
    }

    #[test]
    fn hostile_input_is_quick() {
        let started = std::time::Instant::now();
        for part in ["_(**(~~(", "[", "`", "[a](https://(", "*", "- > "] {
            parse(&part.repeat(8000 / part.len()));
        }
        assert!(started.elapsed().as_secs_f32() < 2.0);
    }

    #[test]
    fn plain_text_drops_the_markup() {
        let body = format!("**Hi** <@{ID}>\n- [plan](https://soroi.dev)\n> ~~old~~");
        assert_eq!(plain(&body, &|_| "Mari".into()), "Hi @Mari\n- plan\nold");
        assert_eq!(
            decode_mentions(&body, &|_| Some("Mari".into())),
            "**Hi** @Mari\n- [plan](https://soroi.dev)\n> ~~old~~"
        );
        assert_eq!(decode_mentions("a <@ b", &|_| None), "a <@ b");
    }
}
