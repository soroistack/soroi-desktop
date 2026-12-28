//! Vim patterns as Rust regexes, and the search through a buffer.

use regex::{Regex, RegexBuilder};

use crate::text::{Pos, Text, pos};

#[derive(Clone, Debug)]
pub struct Pattern {
    pub source: String,
    re: Regex,
    /// The pattern can match over line ends.
    multi: bool,
}

/// Where in a match the cursor goes: the `e+1` of `/x/e+1`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Offset {
    Lines(i64),
    Start(i64),
    End(i64),
}

/// Splits `x/e+1`. Text after the slash that is no offset stays in the pattern, so `/src/app` finds that text.
pub fn split_offset(s: &str, slash: char) -> (&str, Option<Offset>) {
    let mut skip = false;
    let at = s.char_indices().find(|(_, c)| {
        let hit = *c == slash && !skip;
        skip = *c == '\\' && !skip;
        hit
    });
    let Some((i, _)) = at else { return (s, None) };
    let rest = &s[i + 1..];
    let (make, n): (fn(i64) -> Offset, &str) = match rest.chars().next() {
        None => return (&s[..i], None),
        Some('e') => (Offset::End, &rest[1..]),
        Some('s' | 'b') => (Offset::Start, &rest[1..]),
        Some(_) => (Offset::Lines, rest),
    };
    let n = match n {
        "" => Some(0),
        "+" => Some(1),
        "-" => Some(-1),
        n => n.parse().ok().filter(|n: &i64| n.abs() < 100_000),
    };
    n.map_or((s, None), |n| (&s[..i], Some(make(n))))
}

/// Translates a Vim pattern. `smart` is false for `*`, which ignores case always.
pub fn compile(p: &str, smart: bool) -> Result<Pattern, String> {
    let (body, multi, case) = translate(p)?;
    let upper = {
        let mut skip = false;
        p.chars().any(|c| {
            let hit = !skip && c.is_uppercase();
            skip = c == '\\' && !skip;
            hit
        })
    };
    let ignore = case.unwrap_or(!(smart && upper));
    let re = RegexBuilder::new(&body)
        .case_insensitive(ignore)
        .multi_line(true)
        .size_limit(20_000_000)
        .build()
        .map_err(|_| format!("Bad pattern: {p}"))?;
    Ok(Pattern { source: p.into(), re, multi })
}

fn translate(p: &str) -> Result<(String, bool, Option<bool>), String> {
    let mut out = String::new();
    let mut multi = false;
    let mut case = None;
    // How much is special without a backslash: 1 is Vim's default, 2 very magic, 0 very nomagic.
    let mut magic = 1;
    let mut chars = p.chars().peekable();
    let mut start = true;
    let mut marked = false;
    while let Some(c) = chars.next() {
        let was_start = std::mem::take(&mut start);
        let (c, esc) = if c == '\\' { (chars.next().unwrap_or('\\'), true) } else { (c, false) };
        // Whether the character acts as an operator here.
        let op = match c {
            '(' | ')' | '|' | '+' | '=' | '?' | '{' | '<' | '>' | '@' | '&' => esc != (magic == 2),
            '*' | '.' | '[' | '~' => esc != (magic >= 1),
            '^' | '$' => !esc || magic == 0,
            '%' => esc != (magic == 2),
            _ => esc,
        };
        if !op {
            if esc && c == '/' {
                out.push('/');
            } else {
                out.push_str(&regex::escape(&c.to_string()));
            }
            continue;
        }
        match c {
            'v' => (magic, start) = (2, was_start),
            'm' => (magic, start) = (1, was_start),
            'V' | 'M' => (magic, start) = (0, was_start),
            'c' => (case, start) = (Some(true), was_start),
            'C' => (case, start) = (Some(false), was_start),
            '(' => {
                out.push('(');
                start = true;
            }
            '|' => {
                out.push('|');
                start = true;
            }
            ')' => out.push(')'),
            '%' => match chars.next() {
                Some('(') => {
                    out.push_str("(?:");
                    start = true;
                }
                _ => return Err(format!("Pattern part not supported: %{p}")),
            },
            '+' => out.push('+'),
            '=' | '?' => out.push('?'),
            '*' if was_start => out.push_str("\\*"),
            '*' => out.push('*'),
            '.' => out.push('.'),
            '{' => {
                let mut n = String::new();
                for c in chars.by_ref() {
                    if c == '}' {
                        break;
                    }
                    if c != '\\' {
                        n.push(c);
                    }
                }
                let (lazy, n) = match n.strip_prefix('-') {
                    Some(n) => ("?", n.to_string()),
                    None => ("", n),
                };
                match n.as_str() {
                    "" | "," => out.push('*'),
                    n if n.starts_with(',') => out.push_str(&format!("{{0{n}}}")),
                    n => out.push_str(&format!("{{{n}}}")),
                }
                out.push_str(lazy);
            }
            '<' => out.push_str("\\b{start}"),
            '>' => out.push_str("\\b{end}"),
            '^' if was_start => {
                out.push('^');
                start = true;
            }
            '^' => out.push_str("\\^"),
            '$' => {
                let rest: String = chars.clone().collect();
                let end =
                    rest.is_empty() || rest.starts_with("\\|") || rest.starts_with("\\)") || rest.starts_with("\\n");
                out.push_str(if end || (magic == 2 && rest.starts_with(['|', ')'])) { "$" } else { "\\$" });
            }
            '[' => class(&mut chars, &mut out),
            '~' => out.push('~'),
            'n' => {
                multi = true;
                out.push_str("\\n");
            }
            '_' => {
                multi = true;
                match chars.next() {
                    Some('s') => out.push_str("\\s"),
                    Some('.') => out.push_str("(?s:.)"),
                    Some('[') => {
                        out.push_str("(?:\\n|");
                        class(&mut chars, &mut out);
                        out.push(')');
                    }
                    Some('^') => out.push('^'),
                    Some('$') => out.push('$'),
                    _ => return Err(format!("Bad pattern: {p}")),
                }
            }
            'z' => match chars.next() {
                Some('s') => {
                    out.push_str("(?<z>");
                    marked = true;
                }
                Some('e') => {
                    if !marked {
                        out.insert_str(0, "(?<z>");
                    }
                    out.push(')');
                    marked = false;
                    // The rest must still match, after the group.
                    continue;
                }
                _ => return Err(format!("Bad pattern: {p}")),
            },
            's' => out.push_str("[ \\t]"),
            'S' => out.push_str("[^ \\t\\n]"),
            'd' => out.push_str("[0-9]"),
            'D' => out.push_str("[^0-9\\n]"),
            'w' => out.push_str("[0-9A-Za-z_]"),
            'W' => out.push_str("[^0-9A-Za-z_\\n]"),
            'a' => out.push_str("[A-Za-z]"),
            'A' => out.push_str("[^A-Za-z\\n]"),
            'h' => out.push_str("[A-Za-z_]"),
            'x' => out.push_str("[0-9A-Fa-f]"),
            'l' => out.push_str("(?-i:[a-z])"),
            'u' => out.push_str("(?-i:[A-Z])"),
            'i' | 'k' => out.push_str("\\w"),
            't' => out.push_str("\\t"),
            'e' => out.push_str("\\x1b"),
            'r' => out.push_str("\\r"),
            '1'..='9' | '@' | '&' => return Err(format!("Pattern part not supported: \\{c}")),
            c => out.push_str(&regex::escape(&c.to_string())),
        }
    }
    if marked {
        out.push(')');
    }
    Ok((out, multi, case))
}

fn class(chars: &mut std::iter::Peekable<std::str::Chars>, out: &mut String) {
    let rest: String = chars.clone().collect();
    // A `[` without its `]` is a plain character.
    if !rest.chars().skip(1).any(|c| c == ']') {
        out.push_str("\\[");
        return;
    }
    out.push('[');
    if chars.peek() == Some(&'^') {
        chars.next();
        out.push_str("^\\n");
    }
    let mut first = true;
    while let Some(c) = chars.next() {
        match c {
            ']' if !first => break,
            '[' if chars.peek() == Some(&':') => {
                out.push('[');
                for c in chars.by_ref() {
                    out.push(c);
                    if c == ']' {
                        break;
                    }
                }
            }
            '\\' => match chars.next() {
                Some(c) => {
                    out.push('\\');
                    out.push(c);
                }
                None => out.push_str("\\\\"),
            },
            ']' | '[' | '&' | '~' => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
        first = false;
    }
    out.push(']');
}

/// The pattern that finds `s` as it is.
pub fn literal(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\\' | '/' | '.' | '*' | '[' | ']' | '^' | '$' | '~' => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    out
}

impl Pattern {
    /// The byte ranges in one line. Patterns that cross lines give nothing here.
    pub fn in_line(&self, s: &str) -> Vec<(usize, usize)> {
        if self.multi {
            return vec![];
        }
        self.re
            .captures_iter(s)
            .filter_map(|c| c.name("z").or_else(|| c.get(0)))
            .map(|m| (m.start(), m.end()))
            .collect()
    }

    /// All matches in the lines `from..to`.
    pub fn all(&self, t: &Text, from: usize, to: usize) -> Vec<(Pos, Pos)> {
        if !self.multi {
            let line = |l: usize| self.in_line(t.line(l)).into_iter().map(move |(a, b)| (pos(l, a), pos(l, b)));
            return (from..to.min(t.len())).flat_map(line).collect();
        }
        let s = t.lines[from..to.min(t.len())].join("\n") + "\n";
        let mut out = Vec::new();
        let (mut line, mut start) = (from, 0);
        for c in self.re.captures_iter(&s) {
            let Some(m) = c.name("z").or_else(|| c.get(0)) else { continue };
            let mut place = |i: usize| {
                while line < t.last() && start + t.line(line).len() < i {
                    start += t.line(line).len() + 1;
                    line += 1;
                }
                t.clamp(pos(line, i - start.min(i)))
            };
            let a = place(m.start());
            out.push((a, place(m.end())));
        }
        out
    }

    /// The next match from a place. The second value is true when the search went around the end.
    pub fn next(&self, t: &Text, from: Pos, fwd: bool) -> Option<(Pos, Pos, bool)> {
        if self.multi {
            let all = self.all(t, 0, t.len());
            let hit = if fwd { all.iter().find(|h| h.0 > from) } else { all.iter().rev().find(|h| h.0 < from) };
            let first = if fwd { all.first() } else { all.last() };
            return hit.map(|h| (h.0, h.1, false)).or_else(|| first.map(|h| (h.0, h.1, true)));
        }
        let n = t.len();
        for i in 0..=n {
            let l = if fwd { (from.line + i) % n } else { (from.line + n - i % n) % n };
            let hits = self.in_line(t.line(l));
            let ok = |a: usize| match i {
                0 if fwd => a > from.col,
                0 => a < from.col,
                _ if i == n => true,
                _ => true,
            };
            let hit = if fwd { hits.iter().find(|h| ok(h.0)) } else { hits.iter().rev().find(|h| ok(h.0)) };
            if let Some((a, b)) = hit {
                let around = i > 0 && if fwd { l <= from.line } else { l >= from.line };
                return Some((pos(l, *a), pos(l, *b), around));
            }
        }
        None
    }

    /// Replaces matches in a line of text. Gives the new text and the ranges of the new parts.
    pub fn replace(&self, s: &str, with: &str, all: bool) -> Option<(String, Vec<(usize, usize)>)> {
        let mut out = String::new();
        let mut parts = Vec::new();
        let mut at = 0;
        for c in self.re.captures_iter(s) {
            let Some(m) = c.name("z").or_else(|| c.get(0)) else { continue };
            out.push_str(&s[at..m.start()]);
            let a = out.len();
            expand(with, &c, &mut out);
            parts.push((a, out.len()));
            at = m.end();
            if !all {
                break;
            }
        }
        if parts.is_empty() {
            return None;
        }
        out.push_str(&s[at..]);
        Some((out, parts))
    }

    pub fn is_multi(&self) -> bool {
        self.multi
    }
}

/// Writes the replacement of `:s`, with `&`, `\1` and the case marks.
fn expand(with: &str, c: &regex::Captures, out: &mut String) {
    let mut one: Option<bool> = None;
    let mut run: Option<bool> = None;
    let mut push = |s: &str, one: &mut Option<bool>, run: Option<bool>| {
        for ch in s.chars() {
            match one.take().or(run) {
                Some(true) => out.extend(ch.to_uppercase()),
                Some(false) => out.extend(ch.to_lowercase()),
                None => out.push(ch),
            }
        }
    };
    let mut chars = with.chars();
    while let Some(ch) = chars.next() {
        match ch {
            '&' => push(&c[0], &mut one, run),
            '\\' => match chars.next() {
                Some(d @ '0'..='9') => {
                    // The groups of \zs and \ze do not count.
                    let n = d as usize - '0' as usize;
                    if let Some(m) = c.get(n) {
                        push(m.as_str(), &mut one, run);
                    }
                }
                Some('n' | 'r') => push("\n", &mut one, run),
                Some('t') => push("\t", &mut one, run),
                Some('u') => one = Some(true),
                Some('l') => one = Some(false),
                Some('U') => run = Some(true),
                Some('L') => run = Some(false),
                Some('e' | 'E') => run = None,
                Some(o) => push(&o.to_string(), &mut one, run),
                None => push("\\", &mut one, run),
            },
            ch => push(&ch.to_string(), &mut one, run),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hits(p: &str, s: &str) -> Vec<(usize, usize)> {
        compile(p, true).unwrap().in_line(s)
    }

    #[test]
    fn vim_patterns_find_what_vim_finds() {
        assert_eq!(hits("\\<foo\\>", "food foo"), [(5, 8)]);
        assert_eq!(hits("a\\+", "caat a+"), [(1, 3), (5, 6)]);
        assert_eq!(hits("a+", "caat a+"), [(5, 7)]);
        assert_eq!(hits("\\v(a|b)+", "xabx"), [(1, 3)]);
        assert_eq!(hits("(x)", "f(x)"), [(1, 4)]);
        assert_eq!(hits("Foo", "foo Foo"), [(4, 7)]);
        assert_eq!(hits("foo", "foo Foo"), [(0, 3), (4, 7)]);
        assert_eq!(hits("foo\\C", "foo Foo"), [(0, 3)]);
        assert_eq!(hits("a\\{-1,}", "aaa"), [(0, 1), (1, 2), (2, 3)]);
        assert_eq!(hits("x\\zsb", "ab xb"), [(4, 5)]);
        assert_eq!(hits("[^a]", "ab"), [(1, 2)]);
        assert_eq!(hits("$5", "a$5"), [(1, 3)]);
        assert_eq!(hits("[", "a[1"), [(1, 2)]);
        assert_eq!(hits(&literal("a.b*[c]"), "axb a.b*[c]"), [(4, 11)]);
    }

    #[test]
    fn an_offset_is_no_part_of_the_pattern() {
        assert_eq!(split_offset("x/e+1", '/'), ("x", Some(Offset::End(1))));
        assert_eq!(split_offset("x/-", '/'), ("x", Some(Offset::Lines(-1))));
        assert_eq!(split_offset("/", '/'), ("", None));
        assert_eq!(split_offset("a\\/e", '/'), ("a\\/e", None));
        assert_eq!(split_offset("src/app", '/'), ("src/app", None));
    }

    #[test]
    fn matches_cross_lines_and_replacements_expand() {
        let t = Text::new("a\nb\na\nb\n");
        let p = compile("a\\nb", true).unwrap();
        assert_eq!(p.all(&t, 0, 4), [(pos(0, 0), pos(1, 1)), (pos(2, 0), pos(3, 1))]);
        let p = compile("\\(\\w\\+\\) \\(\\w\\+\\)", true).unwrap();
        assert_eq!(p.replace("ab cd", "\\u\\2-\\U&", false).unwrap().0, "Cd-AB CD");
    }
}
