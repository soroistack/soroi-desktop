//! Text objects. They work like mini.ai: `n` and `l` pick the next and the last one, and without a covering
//! object the next one is taken.

use crate::motion::{around, pair};
use crate::text::{Class, Pos, Text, char_at, class, next_col, pos, prev_col};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Where {
    Here,
    Next,
    Last,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Object {
    pub around: bool,
    pub at: Where,
    pub kind: char,
}

/// The characters after `i` and `a` with their names, for the key help.
pub const KINDS: &[(char, &str)] = &[
    ('w', "Word"),
    ('W', "WORD"),
    ('s', "Sentence"),
    ('p', "Paragraph"),
    ('(', "( ) without the space"),
    (')', "( )"),
    ('[', "[ ] without the space"),
    (']', "[ ]"),
    ('{', "{ } without the space"),
    ('}', "{ }"),
    ('<', "< > without the space"),
    ('>', "< >"),
    ('b', "Any bracket"),
    ('B', "{ }"),
    ('"', "Double quotes"),
    ('\'', "Single quotes"),
    ('`', "Backticks"),
    ('q', "Any quote"),
    ('t', "Tag"),
    ('f', "Function call"),
    ('a', "Argument"),
];

/// A found range. `line` ranges cover whole lines.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Found {
    pub a: Pos,
    /// The end, not part of the range.
    pub b: Pos,
    pub line: bool,
}

fn chars(a: Pos, b: Pos) -> Found {
    Found { a, b: b.max(a), line: false }
}

/// Outer and inner range of a pair.
type Pair = (Found, Found);

pub fn find(t: &Text, p: Pos, o: Object, count: usize) -> Option<Found> {
    match o.kind {
        'w' | 'W' => return Some(word(t, p, o.around, o.kind == 'W', count)),
        's' => return Some(sentence(t, p, o.around, count)),
        'p' => return Some(paragraph(t, p, o.around, count)),
        _ => {}
    }
    let hit = match o.at {
        Where::Here => cover(t, p, o.kind, count).or_else(|| nth(t, p, o.kind, 1, true)),
        Where::Next => nth(t, p, o.kind, count, true),
        Where::Last => nth(t, p, o.kind, count, false),
    }?;
    Some(if o.around { hit.0 } else { hit.1 })
}

/// The same object one size up, for `i(` on a selection that is one already.
pub fn wider(t: &Text, sel: Found, o: Object) -> Option<Found> {
    for n in 1..20 {
        let hit = cover(t, sel.a, o.kind, n)?;
        let f = if o.around { hit.0 } else { hit.1 };
        if f.a <= sel.a && f.b >= sel.b && (f.a, f.b) != (sel.a, sel.b) {
            return Some(f);
        }
    }
    None
}

/// The outer and the inner range of what a surround character stands for.
pub fn surround(t: &Text, p: Pos, kind: char) -> Option<(Found, Found)> {
    let known = is_quote(kind) || matches!(kind, 't' | 'f') || brackets(kind).is_some();
    if known {
        return cover(t, p, kind, 1).map(|(o, i)| (o, Found { line: false, ..i }));
    }
    quotes(t, p.line, kind).into_iter().find(|(o, _)| o.a <= p && p < o.b)
}

fn is_quote(k: char) -> bool {
    matches!(k, '"' | '\'' | '`' | 'q')
}

fn cover(t: &Text, p: Pos, kind: char, count: usize) -> Option<Pair> {
    match kind {
        k if is_quote(k) => quotes(t, p.line, k).into_iter().filter(|(o, _)| o.a <= p && p < o.b).nth(count - 1),
        't' => tags(t, p, count),
        'f' => {
            let mut at = p;
            let mut n = 0;
            let mut first = true;
            loop {
                let on_name = std::mem::take(&mut first);
                let name_end = {
                    let s = t.line(at.line);
                    let mut c = at.col;
                    while c < s.len() && name_char(char_at(s, c)) {
                        c = next_col(s, c);
                    }
                    c
                };
                // On the name itself, the call is the one that follows.
                let open = if on_name && char_at(t.line(at.line), name_end) == '(' {
                    pos(at.line, name_end)
                } else {
                    around(t, at, '(', ')')?.0
                };
                if let Some(c) = call(t, open)
                    && c.0.a <= p
                    && p < c.0.b
                {
                    n += 1;
                    if n == count {
                        return Some(c);
                    }
                }
                at = before(t, call(t, open).map_or(open, |c| c.0.a))?;
            }
        }
        'a' => args(t, p, count).or_else(|| (count == 1).then(|| args_on_bracket(t, p)).flatten()),
        _ => {
            let set = brackets(kind)?;
            let mut at = p;
            let mut hit = None;
            for _ in 0..count {
                let best = set.iter().filter_map(|(o, c)| around(t, at, *o, *c)).max_by_key(|h| h.0)?;
                hit = Some(best);
                match before(t, best.0) {
                    Some(b) => at = b,
                    None if count == 1 => {}
                    None => return None,
                }
            }
            hit.map(|(a, b)| bracket_pair(t, a, b, kind))
        }
    }
}

fn brackets(kind: char) -> Option<&'static [(char, char)]> {
    Some(match kind {
        '(' | ')' => &[('(', ')')],
        '[' | ']' => &[('[', ']')],
        '{' | '}' | 'B' => &[('{', '}')],
        '<' | '>' => &[('<', '>')],
        'b' => &[('(', ')'), ('[', ']'), ('{', '}')],
        _ => return None,
    })
}

fn bracket_pair(t: &Text, a: Pos, b: Pos, kind: char) -> Pair {
    let outer = chars(a, pos(b.line, b.col + 1));
    let (mut x, mut y) = (pos(a.line, a.col + 1), b);
    if matches!(kind, '(' | '[' | '{' | '<') {
        (x, y) = trim(t, x, y);
    } else if kind == 'B' && x.line < y.line && x.col == t.line(x.line).len() {
        // Vim's own object leaves the brackets on their lines.
        let last = &t.line(y.line)[..y.col];
        if last.trim().is_empty() {
            let line = y.line - 1;
            if line > x.line {
                return (outer, Found { a: pos(x.line + 1, 0), b: pos(line, t.line(line).len()), line: true });
            }
        } else {
            x = pos(x.line + 1, 0);
        }
    }
    (outer, chars(x, y))
}

fn trim(t: &Text, mut a: Pos, mut b: Pos) -> (Pos, Pos) {
    while a < b {
        let s = t.line(a.line);
        if a.col >= s.len() {
            a = pos(a.line + 1, 0);
        } else if char_at(s, a.col).is_whitespace() {
            a.col = next_col(s, a.col);
        } else {
            break;
        }
    }
    while a < b {
        let s = t.line(b.line);
        if b.col == 0 {
            b = pos(b.line - 1, t.line(b.line - 1).len());
        } else if char_at(s, prev_col(s, b.col)).is_whitespace() {
            b.col = prev_col(s, b.col);
        } else {
            break;
        }
    }
    (a, b)
}

fn before(t: &Text, p: Pos) -> Option<Pos> {
    if p.col > 0 {
        Some(pos(p.line, prev_col(t.line(p.line), p.col)))
    } else {
        let l = (0..p.line).rev().find(|l| !t.line(*l).is_empty())?;
        Some(pos(l, prev_col(t.line(l), t.line(l).len())))
    }
}

/// Pairs of quotes on a line, from its start.
fn quotes(t: &Text, line: usize, kind: char) -> Vec<Pair> {
    let s = t.line(line);
    let mut v = Vec::new();
    let mut open: Option<(usize, char)> = None;
    let mut skip = false;
    for (i, c) in s.char_indices() {
        if skip {
            skip = false;
        } else if c == '\\' {
            skip = true;
        } else if let Some((a, q)) = open {
            if c == q {
                v.push((chars(pos(line, a), pos(line, i + 1)), chars(pos(line, a + 1), pos(line, i))));
                open = None;
            }
        } else if c == kind || (kind == 'q' && matches!(c, '"' | '\'' | '`')) {
            open = Some((i, c));
        }
    }
    v
}

fn name_char(c: char) -> bool {
    c == '_' || c == '.' || c == '$' || c == ':' || c.is_alphanumeric()
}

/// The call whose arguments open at `open`.
fn call(t: &Text, open: Pos) -> Option<Pair> {
    let s = t.line(open.line);
    let mut a = open.col;
    while a > 0 && name_char(char_at(s, prev_col(s, a))) {
        a = prev_col(s, a);
    }
    if a == open.col {
        return None;
    }
    let end = pair(t, open, '(', ')', true)?;
    Some((chars(pos(open.line, a), pos(end.line, end.col + 1)), chars(pos(open.line, open.col + 1), end)))
}

/// The argument under the cursor.
fn args(t: &Text, p: Pos, count: usize) -> Option<Pair> {
    let mut at = p;
    let mut hit = None;
    for _ in 0..count {
        let c = char_at(t.line(at.line), at.col);
        if "([{)]}".contains(c) {
            at = if "([{".contains(c) { before(t, at)? } else { before(t, pair_open(t, at)?)? };
        }
        let sets = [('(', ')'), ('[', ']'), ('{', '}')];
        let (a, b) = sets.iter().filter_map(|(o, c)| around(t, at, *o, *c)).max_by_key(|h| h.0)?;
        hit = Some((a, b, at));
        at = a;
    }
    let (a, b, at) = hit?;
    let v = split_args(t, a, b);
    v.iter().find(|(o, _)| o.a <= at && at < o.b).or_else(|| v.iter().find(|(o, _)| at == o.b)).copied()
}

fn pair_open(t: &Text, close: Pos) -> Option<Pos> {
    let c = char_at(t.line(close.line), close.col);
    let (o, c) = [('(', ')'), ('[', ']'), ('{', '}')].into_iter().find(|x| x.1 == c)?;
    pair(t, close, c, o, false)
}

/// On the opening bracket the first argument is taken, on the closing one the last.
fn args_on_bracket(t: &Text, p: Pos) -> Option<Pair> {
    let sets = [('(', ')'), ('[', ']'), ('{', '}')];
    let (a, b) = sets.iter().filter_map(|(o, c)| around(t, p, *o, *c)).max_by_key(|h| h.0)?;
    let mut v = split_args(t, a, b);
    if p == b { v.pop() } else { (!v.is_empty()).then(|| v.remove(0)) }
}

fn split_args(t: &Text, a: Pos, b: Pos) -> Vec<Pair> {
    let mut cuts = vec![pos(a.line, a.col + 1)];
    let mut depth = 0;
    let mut quote: Option<char> = None;
    let mut skip = false;
    for l in a.line..=b.line {
        let s = t.line(l);
        let from = if l == a.line { a.col + 1 } else { 0 };
        let to = if l == b.line { b.col } else { s.len() };
        for (i, c) in s[from..to].char_indices() {
            if skip {
                skip = false;
                continue;
            }
            match (quote, c) {
                (_, '\\') => skip = true,
                (Some(q), c) if c == q => quote = None,
                (Some(_), _) => {}
                (None, '"' | '\'' | '`') => quote = Some(c),
                (None, '(' | '[' | '{') => depth += 1,
                (None, ')' | ']' | '}') => depth -= 1,
                (None, ',') if depth == 0 => cuts.push(pos(l, from + i)),
                _ => {}
            }
        }
        if quote.is_some_and(|q| q != '`') {
            quote = None;
        }
    }
    let n = cuts.len();
    let mut out = Vec::new();
    for i in 0..n {
        let start = if i == 0 { cuts[0] } else { pos(cuts[i].line, cuts[i].col + 1) };
        let end = if i + 1 < n { cuts[i + 1] } else { b };
        let inner = trim(t, start, end);
        if inner.0 == inner.1 {
            continue;
        }
        let outer = if i > 0 {
            chars(cuts[i], inner.1)
        } else if n > 1 {
            // The first one takes the comma after it.
            chars(inner.0, pos(cuts[1].line, cuts[1].col + 1))
        } else {
            chars(inner.0, inner.1)
        };
        out.push((outer, chars(inner.0, inner.1)));
    }
    out
}

struct Tag {
    a: Pos,
    b: Pos,
    name: String,
    close: bool,
}

/// Opening and closing tags near a place.
fn all_tags(t: &Text, line: usize) -> Vec<Tag> {
    let (from, to) = (line.saturating_sub(1500), (line + 1500).min(t.last()));
    let mut out = Vec::new();
    let mut l = from;
    let mut c = 0;
    while l <= to {
        let s = t.line(l);
        let Some(i) = s.get(c..).and_then(|r| r.find('<')) else {
            l += 1;
            c = 0;
            continue;
        };
        let a = pos(l, c + i);
        let rest = &s[a.col + 1..];
        let close = rest.starts_with('/');
        let rest = rest.trim_start_matches('/');
        let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || "-_.:".contains(*c)).collect();
        c = a.col + 1;
        // A letter must follow, or `>` for a fragment.
        if name.is_empty() && !rest.starts_with('>') {
            continue;
        }
        let Some((end, empty)) = tag_end(t, pos(l, a.col + 1), to) else { continue };
        l = end.line;
        c = end.col;
        const VOID: [&str; 10] = ["br", "img", "input", "hr", "meta", "link", "source", "area", "col", "wbr"];
        if !empty && !VOID.contains(&name.as_str()) {
            out.push(Tag { a, b: end, name, close });
        }
    }
    out
}

/// The place after the `>` of a tag. Skips quotes and `{}`, where a `>` does not count.
fn tag_end(t: &Text, from: Pos, to: usize) -> Option<(Pos, bool)> {
    let mut quote = None;
    let mut depth = 0;
    let mut last = ' ';
    for l in from.line..=to.min(from.line + 60) {
        let start = if l == from.line { from.col } else { 0 };
        for (i, c) in t.line(l)[start..].char_indices() {
            match (quote, c) {
                (Some(q), c) if c == q => quote = None,
                (Some(_), _) => {}
                (None, '"' | '\'' | '`') => quote = Some(c),
                (None, '{') => depth += 1,
                (None, '}') => depth -= 1,
                (None, '>') if depth <= 0 => return Some((pos(l, start + i + 1), last == '/')),
                (None, '<') if depth <= 0 => return None,
                _ => {}
            }
            last = c;
        }
    }
    None
}

fn tag_pairs(t: &Text, line: usize) -> Vec<Pair> {
    let mut stack: Vec<Tag> = Vec::new();
    let mut out = Vec::new();
    for tag in all_tags(t, line) {
        if !tag.close {
            stack.push(tag);
        } else if let Some(i) = stack.iter().rposition(|o| o.name == tag.name) {
            stack.truncate(i + 1);
            if let Some(o) = stack.pop() {
                out.push((chars(o.a, tag.b), chars(o.b, tag.a)));
            }
        }
    }
    out
}

/// The tag that belongs to the one at a place, both given by their `<`.
pub fn other_tag(t: &Text, a: Pos) -> Option<Pos> {
    tag_pairs(t, a.line).into_iter().find_map(|(outer, inner)| match a {
        a if a == outer.a => Some(inner.b),
        a if a == inner.b => Some(outer.a),
        _ => None,
    })
}

fn tags(t: &Text, p: Pos, count: usize) -> Option<Pair> {
    let mut v = tag_pairs(t, p.line);
    v.retain(|(o, _)| o.a <= p && p < o.b);
    v.sort_by_key(|(o, _)| std::cmp::Reverse(o.a));
    v.into_iter().nth(count - 1)
}

/// The name of the open tag at a place and where its closing tag would go, for closing tags by themselves.
pub fn open_tag(t: &Text, end: Pos) -> Option<String> {
    let s = &t.line(end.line)[..end.col];
    let at = s.rfind('<')?;
    let (b, empty) = tag_end(t, pos(end.line, at + 1), end.line)?;
    let name: String = s[at + 1..].chars().take_while(|c| c.is_alphanumeric() || "-_.:".contains(*c)).collect();
    const VOID: [&str; 10] = ["br", "img", "input", "hr", "meta", "link", "source", "area", "col", "wbr"];
    (b == end && !empty && !name.is_empty() && !VOID.contains(&name.as_str())).then_some(name)
}

/// The nth object after or before a place, within 500 lines.
fn nth(t: &Text, p: Pos, kind: char, count: usize, fwd: bool) -> Option<Pair> {
    let mut v: Vec<Pair> = Vec::new();
    let lines: Vec<usize> = if fwd {
        (p.line..(p.line + 500).min(t.len())).collect()
    } else {
        (p.line.saturating_sub(500)..=p.line).rev().collect()
    };
    if kind == 't' {
        v = tag_pairs(t, p.line);
    } else {
        for l in lines {
            let mut here: Vec<Pair> = match kind {
                k if is_quote(k) => quotes(t, l, k),
                _ => {
                    let s = t.line(l);
                    let open: &[char] = match kind {
                        'f' | '(' | ')' => &['('],
                        '[' | ']' => &['['],
                        '{' | '}' | 'B' => &['{'],
                        '<' | '>' => &['<'],
                        'a' | 'b' => &['(', '[', '{'],
                        _ => return None,
                    };
                    let hits: Vec<(usize, char)> = s.char_indices().filter(|(_, c)| open.contains(c)).collect();
                    hits.into_iter()
                        .flat_map(|(i, c)| -> Vec<Pair> {
                            let a = pos(l, i);
                            if kind == 'f' {
                                return call(t, a).into_iter().collect();
                            }
                            let close = match c {
                                '(' => ')',
                                '[' => ']',
                                '{' => '}',
                                _ => '>',
                            };
                            let Some(b) = pair(t, a, c, close, true) else { return vec![] };
                            if kind == 'a' { split_args(t, a, b) } else { vec![bracket_pair(t, a, b, kind)] }
                        })
                        .collect()
                }
            };
            here.retain(|(o, _)| if fwd { o.a > p } else { o.b <= p });
            v.extend(here);
            if v.len() >= count + 20 {
                break;
            }
        }
    }
    v.retain(|(o, _)| if fwd { o.a > p } else { o.b <= p });
    v.sort_by_key(|(o, _)| o.a);
    if !fwd {
        v.sort_by_key(|(o, _)| std::cmp::Reverse(o.b));
    }
    v.into_iter().nth(count - 1)
}

fn word(t: &Text, p: Pos, around: bool, big: bool, count: usize) -> Found {
    let s = t.line(p.line);
    let cls = |c: usize| class(char_at(s, c), big);
    if s.is_empty() {
        return chars(p, p);
    }
    let run = |from: usize| {
        let mut b = from;
        let k = cls(from);
        while b < s.len() && cls(b) == k {
            b = next_col(s, b);
        }
        b
    };
    let k = cls(p.col);
    let mut a = p.col;
    while a > 0 && cls(prev_col(s, a)) == k {
        a = prev_col(s, a);
    }
    let mut b = p.col;
    if !around {
        for _ in 0..count {
            if b < s.len() {
                b = run(b);
            }
        }
        return chars(pos(p.line, a), pos(p.line, b));
    }
    let mut spaced = false;
    for _ in 0..count {
        if b >= s.len() {
            break;
        }
        let was_blank = cls(b) == Class::Blank;
        b = run(b);
        spaced = k == Class::Blank;
        if was_blank && b < s.len() {
            b = run(b);
        }
        if !was_blank && b < s.len() && cls(b) == Class::Blank {
            spaced = true;
            b = run(b);
        }
    }
    // Without space after the word, the space before it goes too.
    if !spaced {
        let mut x = a;
        while x > 0 && cls(prev_col(s, x)) == Class::Blank {
            x = prev_col(s, x);
        }
        if x > 0 {
            a = x;
        }
    }
    chars(pos(p.line, a), pos(p.line, b))
}

fn sentence(t: &Text, p: Pos, around: bool, count: usize) -> Found {
    let mut a = crate::motion::sentence(t, pos(p.line, next_col(t.line(p.line), p.col)), false);
    if a > p {
        a = p;
    }
    // The first sentence of a file starts at its first column.
    if a.line == 0 && t.line(0)[..a.col].trim().is_empty() {
        a.col = 0;
    }
    let mut b = p;
    for _ in 0..count {
        b = crate::motion::sentence(t, b, true);
    }
    if b.line > a.line && (b.col == 0 || t.line(b.line).trim().is_empty()) {
        b = pos(b.line - 1, t.line(b.line - 1).len());
    } else if b.line == t.last() && next_col(t.line(b.line), b.col) >= t.line(b.line).len() {
        b.col = t.line(b.line).len();
    }
    if !around {
        let s = t.line(b.line);
        while b.line == a.line && b.col > a.col && char_at(s, prev_col(s, b.col)).is_whitespace() {
            b.col = prev_col(s, b.col);
        }
    }
    chars(a, b)
}

fn paragraph(t: &Text, p: Pos, around: bool, count: usize) -> Found {
    let blank = |l: usize| t.line(l).trim().is_empty();
    let k = blank(p.line);
    let mut a = p.line;
    while a > 0 && blank(a - 1) == k {
        a -= 1;
    }
    let mut b = p.line;
    let run = |mut l: usize| {
        let k = blank(l);
        while l < t.last() && blank(l + 1) == k {
            l += 1;
        }
        l
    };
    b = run(b);
    let more = if around { count * 2 - 1 } else { count - 1 };
    for _ in 0..more {
        if b < t.last() {
            b = run(b + 1);
        } else if around && !k {
            while a > 0 && blank(a - 1) {
                a -= 1;
            }
        }
    }
    Found { a: pos(a, 0), b: pos(b, t.line(b).len()), line: true }
}
