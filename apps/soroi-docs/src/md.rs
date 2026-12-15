//! Reads Markdown (CommonMark with GitHub tables and strikethrough) into a doc. Covers what people
//! write in .md files: headings, lists, quotes, code, rules, tables, emphasis and links. Raw HTML
//! stays as text.

use std::sync::Arc;

use serde_json::{Value, json};

use crate::doc::json::{doc_json, doc_of};
use crate::doc::{Block, Doc, Kind, Para, Style};

pub fn import(text: &str) -> Doc {
    let lines: Vec<&str> = text.lines().collect();
    let mut blocks = Vec::new();
    // The indents of the open lists, outermost first, with the column where item text starts.
    let mut lists: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim_end();
        let indent = line.len() - line.trim_start().len();
        let t = line.trim_start();
        if t.is_empty() {
            i += 1;
            continue;
        }
        if let Some(fence) = ["```", "~~~"].into_iter().find(|f| t.starts_with(f)) {
            let lang = t.trim_start_matches(fence.chars().next().unwrap()).trim();
            let mut code = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with(fence) {
                let l = lines[i];
                code.push(&l[indent.min(l.len() - l.trim_start().len())..]);
                i += 1;
            }
            i += 1;
            let language = (!lang.is_empty()).then(|| Arc::from(lang.split_whitespace().next().unwrap_or(lang)));
            blocks.push(Block::Para(Para::plain(Kind::Code { language }, &code.join("\n"))));
            lists.clear();
            continue;
        }
        if is_rule(t) {
            blocks.push(Block::Rule);
            lists.clear();
            i += 1;
            continue;
        }
        if let Some(level) = heading(t) {
            let body = t[level..].trim().trim_end_matches('#').trim_end();
            blocks.push(Block::Para(inline(Kind::Heading(level.min(4) as u8), body)));
            lists.clear();
            i += 1;
            continue;
        }
        if let Some((ordered, start, width)) = marker(t) {
            while lists.last().is_some_and(|&(ind, _)| indent < ind) {
                lists.pop();
            }
            if lists.last().is_none_or(|&(_, text_at)| indent >= text_at) {
                lists.push((indent, indent + width));
            }
            let depth = lists.len() as u8 - 1;
            let mut body = vec![t[width..].trim()];
            i += 1;
            // Lazy and indented continuation lines belong to the item.
            while i < lines.len() {
                let next = lines[i].trim();
                if next.is_empty() || starts_block(next) {
                    break;
                }
                body.push(lines[i]);
                i += 1;
            }
            // Items of one list share the number of its first item.
            let prev = blocks
                .iter()
                .rev()
                .map_while(|b| match b {
                    Block::Para(Para { kind: Kind::Item { ordered, depth, start }, .. }) => Some((*ordered, *depth, *start)),
                    _ => None,
                })
                .find(|&(_, d, _)| d <= depth);
            let start = match prev {
                Some((o, d, s)) if d == depth && o == ordered => s,
                _ => start,
            };
            let p = paragraph(Kind::Item { ordered, depth, start }, &body);
            blocks.push(Block::Para(p));
            continue;
        }
        if t.starts_with('>') {
            let mut body = Vec::new();
            while i < lines.len() && lines[i].trim_start().starts_with('>') {
                let q = lines[i].trim_start()[1..].strip_prefix(' ').unwrap_or(&lines[i].trim_start()[1..]);
                if q.trim().is_empty() {
                    if !body.is_empty() {
                        blocks.push(Block::Para(paragraph(Kind::Quote, &body)));
                        body.clear();
                    }
                } else {
                    body.push(q);
                }
                i += 1;
            }
            if !body.is_empty() {
                blocks.push(Block::Para(paragraph(Kind::Quote, &body)));
            }
            lists.clear();
            continue;
        }
        if t.starts_with('|') && lines.get(i + 1).is_some_and(|l| is_table_rule(l.trim())) {
            let mut rows = vec![cells(t)];
            i += 2;
            while i < lines.len() && lines[i].trim().starts_with('|') {
                rows.push(cells(lines[i].trim()));
                i += 1;
            }
            blocks.push(Block::Other(Arc::new(table(&rows))));
            lists.clear();
            continue;
        }
        let mut body = vec![line];
        i += 1;
        let mut kind = Kind::Paragraph;
        while i < lines.len() {
            let next = lines[i].trim();
            if next.is_empty() || starts_block(next) && !setext(next) {
                break;
            }
            if setext(next) {
                kind = Kind::Heading(if next.starts_with('=') { 1 } else { 2 });
                i += 1;
                break;
            }
            body.push(lines[i]);
            i += 1;
        }
        // Text right under a list item without a blank line is lazy continuation; with one it ends the list.
        lists.clear();
        blocks.push(Block::Para(paragraph(kind, &body)));
    }
    let mut doc = Doc { blocks };
    doc = doc_of(&doc_json(&doc));
    if doc.blocks.is_empty() {
        doc = Doc::default();
    }
    doc
}

fn heading(t: &str) -> Option<usize> {
    let n = t.chars().take_while(|&c| c == '#').count();
    ((1..=6).contains(&n) && (t.len() == n || t[n..].starts_with([' ', '\t']))).then_some(n)
}

fn is_rule(t: &str) -> bool {
    let c = t.chars().next().unwrap_or(' ');
    matches!(c, '-' | '*' | '_') && t.chars().filter(|&x| x == c).count() >= 3 && t.chars().all(|x| x == c || x == ' ')
}

fn setext(t: &str) -> bool {
    !t.is_empty() && (t.chars().all(|c| c == '=') || t.chars().all(|c| c == '-'))
}

/// A list marker: ordered, start number, and the width up to the item text.
fn marker(t: &str) -> Option<(bool, u32, usize)> {
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    let (ordered, start, rest) = if t.starts_with(['-', '*', '+']) && !is_rule(t) {
        (false, 1, &t[1..])
    } else if (1..=9).contains(&digits) && t[digits..].starts_with(['.', ')']) {
        (true, t[..digits].parse().ok()?, &t[digits + 1..])
    } else {
        return None;
    };
    (rest.is_empty() || rest.starts_with([' ', '\t'])).then(|| (ordered, start, t.len() - rest.trim_start().len()))
}

fn starts_block(t: &str) -> bool {
    t.starts_with("```") || t.starts_with("~~~") || t.starts_with('>') || heading(t).is_some() || is_rule(t) || marker(t).is_some()
}

fn is_table_rule(t: &str) -> bool {
    t.contains('-') && t.chars().all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
}

fn cells(row: &str) -> Vec<String> {
    let inner = row.trim().trim_start_matches('|');
    let inner = inner.strip_suffix('|').filter(|s| !s.ends_with('\\')).unwrap_or(inner);
    let mut out = vec![String::new()];
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => out.last_mut().unwrap().push(chars.next().unwrap()),
            '|' => out.push(String::new()),
            _ => out.last_mut().unwrap().push(c),
        }
    }
    out.into_iter().map(|c| c.trim().to_string()).collect()
}

fn table(rows: &[Vec<String>]) -> Value {
    let width = rows.iter().map(Vec::len).max().unwrap_or(1);
    let rows: Vec<Value> = rows
        .iter()
        .enumerate()
        .map(|(r, row)| {
            let cells: Vec<Value> = (0..width)
                .map(|c| {
                    let text = row.get(c).map_or("", String::as_str);
                    let mut p = inline(Kind::Paragraph, text);
                    if r == 0 {
                        p.restyle(0, p.len(), &|s| s.bold = true);
                    }
                    let content = if p.is_empty() { json!({ "type": "paragraph" }) } else { doc_json(&Doc { blocks: vec![Block::Para(p)] })["content"][0].clone() };
                    json!({ "type": "tableCell", "attrs": { "colspan": 1, "rowspan": 1, "colwidth": null }, "content": [content] })
                })
                .collect();
            json!({ "type": "tableRow", "content": cells })
        })
        .collect();
    json!({ "type": "table", "content": rows })
}

/// Joins the lines of one paragraph. Two trailing spaces or a backslash make a line break.
fn paragraph(kind: Kind, lines: &[&str]) -> Para {
    let mut text = String::new();
    for (n, l) in lines.iter().enumerate() {
        let hard = l.ends_with("  ") || l.trim_end().ends_with('\\');
        let l = l.trim();
        let l = if hard { l.trim_end_matches('\\').trim_end() } else { l };
        text.push_str(l);
        if n + 1 < lines.len() {
            text.push(if hard { '\n' } else { ' ' });
        }
    }
    inline(kind, &text)
}

fn inline(kind: Kind, text: &str) -> Para {
    let mut p = Para::new(kind);
    let chars: Vec<char> = text.chars().collect();
    spans(&chars, &Style::default(), &mut p);
    p
}

fn link_style(style: &Style, href: &str) -> Style {
    let attrs = json!({ "href": href, "target": "_blank", "rel": "noopener noreferrer nofollow", "class": null });
    Style { link: Some(Arc::from(attrs.to_string())), ..style.clone() }
}

/// Finds `delim` after `from` that can close emphasis: not after a space.
fn closing(s: &[char], from: usize, delim: &[char]) -> Option<usize> {
    let mut j = from;
    while j + delim.len() <= s.len() {
        if s[j] == '\\' {
            j += 2;
            continue;
        }
        if s[j] == '`' {
            j = code_end(s, j).map_or(j + 1, |(_, end)| end);
            continue;
        }
        let after = s.get(j + delim.len()).copied();
        let single_star = delim.len() == 1 && s[j] == delim[0] && after == Some(delim[0]);
        if s[j..j + delim.len()] == *delim && j > from && !s[j - 1].is_whitespace() && !single_star {
            if delim[0] == '_' && after.is_some_and(char::is_alphanumeric) {
                j += 1;
                continue;
            }
            return Some(j);
        }
        j += if single_star { 2 } else { 1 };
    }
    None
}

/// A code span at `i`: its text range and the index after it.
fn code_end(s: &[char], i: usize) -> Option<((usize, usize), usize)> {
    let n = s[i..].iter().take_while(|&&c| c == '`').count();
    let mut j = i + n;
    while j < s.len() {
        let m = s[j..].iter().take_while(|&&c| c == '`').count();
        if m == n {
            return Some(((i + n, j), j + n));
        }
        j += m.max(1);
    }
    None
}

/// The `[text](href)` at `i`: text range, href, and the index after it.
fn link_at(s: &[char], i: usize) -> Option<((usize, usize), String, usize)> {
    let mut depth = 0;
    let mut j = i;
    let close = loop {
        match s.get(j)? {
            '\\' => j += 1,
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    break j;
                }
            }
            _ => {}
        }
        j += 1;
    };
    if s.get(close + 1) != Some(&'(') {
        return None;
    }
    let end = close + 2 + s[close + 2..].iter().position(|&c| c == ')')?;
    let target: String = s[close + 2..end].iter().collect();
    let href = target.split_whitespace().next().unwrap_or("").trim_start_matches('<').trim_end_matches('>').to_string();
    Some(((i + 1, close), href, end + 1))
}

fn spans(s: &[char], style: &Style, p: &mut Para) {
    let mut plain = String::new();
    let flush = |plain: &mut String, p: &mut Para| {
        p.insert(p.len(), plain, style);
        plain.clear();
    };
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if c == '\\' && s.get(i + 1).is_some_and(|n| n.is_ascii_punctuation()) {
            plain.push(s[i + 1]);
            i += 2;
            continue;
        }
        if c == '`'
            && let Some(((a, b), end)) = code_end(s, i)
        {
            flush(&mut plain, p);
            let code: String = s[a..b].iter().collect();
            let code = if code.starts_with(' ') && code.ends_with(' ') && code.trim() != "" { &code[1..code.len() - 1] } else { &code };
            p.insert(p.len(), code, &Style { code: true, ..style.clone() });
            i = end;
            continue;
        }
        if c == '!'
            && s.get(i + 1) == Some(&'[')
            && let Some(((a, b), href, end)) = link_at(s, i + 1)
        {
            flush(&mut plain, p);
            let alt: String = s[a..b].iter().collect();
            p.insert(p.len(), if alt.is_empty() { &href } else { &alt }, &link_style(style, &href));
            i = end;
            continue;
        }
        if c == '['
            && let Some(((a, b), href, end)) = link_at(s, i)
        {
            flush(&mut plain, p);
            spans(&s[a..b], &link_style(style, &href), p);
            i = end;
            continue;
        }
        if c == '<'
            && let Some(len) = s[i + 1..].iter().position(|&c| c == '>' || c == ' ')
            && s[i + 1 + len] == '>'
        {
            let url: String = s[i + 1..i + 1 + len].iter().collect();
            if url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:") {
                flush(&mut plain, p);
                p.insert(p.len(), &url, &link_style(style, &url));
                i += len + 2;
                continue;
            }
        }
        let double = s.get(i + 1) == Some(&c);
        let opens = s.get(i + if double { 2 } else { 1 }).is_some_and(|n| !n.is_whitespace());
        let word_inside = c == '_' && i > 0 && s[i - 1].is_alphanumeric();
        if matches!(c, '*' | '_' | '~') && opens && !word_inside && (c != '~' || double) {
            let delim: &[char] = if double { &s[i..i + 2] } else { &s[i..i + 1] };
            if let Some(end) = closing(s, i + delim.len(), delim) {
                flush(&mut plain, p);
                let mut inner = style.clone();
                match (c, double) {
                    ('~', _) => inner.strike = true,
                    (_, true) => inner.bold = true,
                    _ => inner.italic = true,
                }
                spans(&s[i + delim.len()..end], &inner, p);
                i = end + delim.len();
                continue;
            }
        }
        plain.push(c);
        i += 1;
    }
    flush(&mut plain, p);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paras(d: &Doc) -> Vec<&Para> {
        d.blocks.iter().filter_map(Block::para).collect()
    }

    #[test]
    fn reads_blocks() {
        let d = import(
            "# Title\n\nIntro line one\nline two  \nbreak\n\nSub\n---\n\n- One\n- Two\n  - Nested\n3. Three\n4. Four\n\n> Quoted\n> text\n\n```rust\nfn main() {}\n```\n\n***\n\n| A | B |\n|---|---|\n| 1 | 2 |\n",
        );
        let p = paras(&d);
        assert_eq!(p[0].kind, Kind::Heading(1));
        assert_eq!(p[1].text, "Intro line one line two\nbreak");
        assert_eq!(p[2].kind, Kind::Heading(2));
        assert_eq!(p[3].kind, Kind::Item { ordered: false, depth: 0, start: 1 });
        assert_eq!(p[5].kind, Kind::Item { ordered: false, depth: 1, start: 1 });
        assert_eq!(p[6].kind, Kind::Item { ordered: true, depth: 0, start: 3 });
        assert_eq!(p[7].kind, Kind::Item { ordered: true, depth: 0, start: 3 });
        assert_eq!((p[8].kind.clone(), p[8].text.as_str()), (Kind::Quote, "Quoted text"));
        assert_eq!(p[9].kind, Kind::Code { language: Some(Arc::from("rust")) });
        assert_eq!(p[9].text, "fn main() {}");
        assert!(d.blocks.iter().any(|b| matches!(b, Block::Rule)));
        assert!(d.blocks.iter().any(|b| matches!(b, Block::Other(v) if v["type"] == "table")));
    }

    #[test]
    fn reads_inline_styles() {
        let p = inline(Kind::Paragraph, "a **bold** _it_ ~~gone~~ `x*y` [site](https://x.ee) snake_case_name");
        assert_eq!(p.text, "a bold it gone x*y site snake_case_name");
        let style = |word: &str| {
            let at = p.text.find(word).unwrap();
            p.style_at(p.text[..at].chars().count() + 1)
        };
        assert!(style("bold").bold);
        assert!(style("it ").italic);
        assert!(style("gone").strike);
        assert!(style("x*y").code);
        assert_eq!(style("site").href().as_deref(), Some("https://x.ee"));
        assert_eq!(style("snake"), Style::default());
    }
}
