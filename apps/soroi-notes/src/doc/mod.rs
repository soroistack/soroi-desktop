//! The web editor stores ProseMirror JSON (TipTap StarterKit, Image and pageLink).
//! The desktop editor edits Markdown, one block per line. This module converts both ways.
//!
//! A page opens for editing only when its doc survives the round trip unchanged (`editable`),
//! so formatting the desktop app does not know is never lost.

pub mod inline;
pub mod links;

use serde_json::{Map, Value, json};

use inline::{Kind, Marks};
pub use links::Links;

const MARKS: [(&str, &str, &str); 4] = [
    ("bold", "**", "**"),
    ("italic", "*", "*"),
    ("strike", "~~", "~~"),
    ("underline", "<u>", "</u>"),
];

fn str_attr<'a>(node: &'a Value, key: &str) -> Option<&'a str> {
    node.get("attrs")?.get(key)?.as_str()
}

fn children(node: &Value) -> &[Value] {
    node.get("content").and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn mark_types(node: &Value) -> Vec<&str> {
    node.get("marks")
        .and_then(Value::as_array)
        .map_or(Vec::new(), |m| m.iter().filter_map(|m| m["type"].as_str()).collect())
}

fn link_href(node: &Value) -> Option<&str> {
    node.get("marks")?
        .as_array()?
        .iter()
        .find(|m| m["type"] == "link")
        .and_then(|m| str_attr(m, "href"))
}

// ---------- doc to Markdown ----------

pub fn to_markdown(doc: &Value, links: &Links) -> String {
    let mut lines = Vec::new();
    blocks_to_lines(children(doc), links, &mut lines);
    lines.join("\n")
}

fn blocks_to_lines(blocks: &[Value], links: &Links, out: &mut Vec<String>) {
    for b in blocks {
        match b["type"].as_str().unwrap_or("") {
            "paragraph" => {
                let text = inline_to_md(children(b), links);
                let text = match text.chars().next() {
                    Some(c) if starts_block(&text) || c == ' ' => format!("\\{text}"),
                    _ => text,
                };
                out.extend(text.split('\n').map(str::to_string));
            }
            "heading" => {
                let level = b["attrs"]["level"].as_u64().unwrap_or(1).clamp(1, 3) as usize;
                let text = format!("{} {}", "#".repeat(level), inline_to_md(children(b), links));
                out.extend(text.split('\n').map(str::to_string));
            }
            "bulletList" | "orderedList" => {
                let ordered = b["type"] == "orderedList";
                let start = b["attrs"]["start"].as_u64().unwrap_or(1);
                for (n, item) in children(b).iter().enumerate() {
                    let marker = if ordered {
                        format!("{}. ", start + n as u64)
                    } else {
                        "- ".to_string()
                    };
                    let mut inner = Vec::new();
                    blocks_to_lines(children(item), links, &mut inner);
                    let pad = " ".repeat(marker.len());
                    for (k, line) in inner.iter().enumerate() {
                        out.push(if k == 0 {
                            format!("{marker}{line}")
                        } else {
                            format!("{pad}{line}")
                        });
                    }
                    if inner.is_empty() {
                        out.push(marker);
                    }
                }
            }
            "taskList" => {
                for item in children(b) {
                    let mut inner = Vec::new();
                    blocks_to_lines(children(item), links, &mut inner);
                    let checked = item["attrs"]["checked"] == true;
                    let marker = if checked { "- [x] " } else { "- [ ] " };
                    for (k, line) in inner.iter().enumerate() {
                        out.push(if k == 0 { format!("{marker}{line}") } else { format!("  {line}") });
                    }
                    if inner.is_empty() {
                        out.push(marker.to_string());
                    }
                }
            }
            "blockquote" => {
                let mut inner = Vec::new();
                blocks_to_lines(children(b), links, &mut inner);
                out.extend(inner.iter().map(|l| if l.is_empty() { ">".to_string() } else { format!("> {l}") }));
            }
            "codeBlock" => {
                out.push(format!("```{}", str_attr(b, "language").unwrap_or("")));
                let text: String = children(b).iter().filter_map(|t| t["text"].as_str()).collect();
                if !text.is_empty() {
                    out.extend(text.split('\n').map(str::to_string));
                }
                out.push("```".to_string());
            }
            "horizontalRule" => out.push("---".to_string()),
            "image" => out.push(format!(
                "![{}]({})",
                inline::escape(str_attr(b, "alt").unwrap_or("")),
                inline::escape_href(str_attr(b, "src").unwrap_or(""))
            )),
            // Unknown blocks make the round trip fail, so the page opens read-only.
            other => out.push(format!("<{other}>")),
        }
    }
}

/// True when a paragraph that starts like this would read back as another block.
fn starts_block(text: &str) -> bool {
    let digits = text.chars().take_while(char::is_ascii_digit).count();
    text.starts_with(['#', '-', '>', '!', '`']) || (digits > 0 && text[digits..].starts_with(". "))
}

fn inline_to_md(nodes: &[Value], links: &Links) -> String {
    let mut out = String::new();
    let mut i = 0;
    while i < nodes.len() {
        let href = link_href(&nodes[i]);
        let mut j = i + 1;
        while j < nodes.len() && link_href(&nodes[j]) == href {
            j += 1;
        }
        match href {
            Some(h) => {
                out.push('[');
                out.push_str(&marked(&nodes[i..j], links));
                out.push_str("](");
                out.push_str(&inline::escape_href(h));
                out.push(')');
            }
            None => out.push_str(&marked(&nodes[i..j], links)),
        }
        i = j;
    }
    out
}

/// Inline nodes with bold, italic, strike and underline as delimiters. Marks stay open across nodes.
fn marked(nodes: &[Value], links: &Links) -> String {
    let mut out = String::new();
    let mut open: Vec<usize> = Vec::new();
    for node in nodes {
        let types = mark_types(node);
        let want: Vec<usize> = (0..MARKS.len()).filter(|&k| types.contains(&MARKS[k].0)).collect();
        if let Some(first_bad) = open.iter().position(|k| !want.contains(k)) {
            for &k in open[first_bad..].iter().rev() {
                out.push_str(MARKS[k].2);
            }
            open.truncate(first_bad);
        }
        for k in want {
            if !open.contains(&k) {
                out.push_str(MARKS[k].1);
                open.push(k);
            }
        }
        match node["type"].as_str().unwrap_or("") {
            "text" => {
                let text = node["text"].as_str().unwrap_or("");
                if types.contains(&"code") {
                    out.push('`');
                    out.push_str(&inline::escape_code(text));
                    out.push('`');
                } else {
                    out.push_str(&inline::escape(text));
                }
            }
            "hardBreak" => out.push_str("\\\n"),
            "pageLink" => {
                out.push_str("[[");
                out.push_str(&links.label(str_attr(node, "id").unwrap_or("")));
                out.push_str("]]");
            }
            other => out.push_str(&format!("<{other}>")),
        }
    }
    for &k in open.iter().rev() {
        out.push_str(MARKS[k].2);
    }
    out
}

// ---------- Markdown to doc ----------

pub fn from_markdown(md: &str, links: &Links) -> Value {
    if md.is_empty() {
        return json!({ "type": "doc", "content": [] });
    }
    let lines: Vec<&str> = md.split('\n').collect();
    json!({ "type": "doc", "content": parse_blocks(&lines, links) })
}

fn odd_trailing_backslashes(line: &str) -> bool {
    line.chars().rev().take_while(|&c| c == '\\').count() % 2 == 1
}

/// The line plus the lines a trailing backslash joins to it, and the index after them.
fn joined(lines: &[&str], mut i: usize) -> (String, usize) {
    let mut text = lines[i].to_string();
    while odd_trailing_backslashes(&text) && i + 1 < lines.len() {
        i += 1;
        text.push('\n');
        text.push_str(lines[i]);
    }
    (text, i + 1)
}

fn heading_level(line: &str) -> Option<usize> {
    let n = line.chars().take_while(|&c| c == '#').count();
    ((1..=3).contains(&n) && line[n..].starts_with(' ')).then_some(n)
}

/// `N. ` at the start: the number and the marker width.
pub fn ordered_marker(line: &str) -> Option<(u64, usize)> {
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 || digits > 9 || !line[digits..].starts_with(". ") {
        return None;
    }
    Some((line[..digits].parse().ok()?, digits + 2))
}

pub fn task_marker(line: &str) -> Option<bool> {
    match line.get(..6) {
        Some("- [ ] ") => Some(false),
        Some("- [x] ") => Some(true),
        _ => None,
    }
}

/// `![alt](src)` filling the whole line.
pub fn image_line(line: &str) -> Option<(String, String)> {
    if !line.starts_with("![") || !line.ends_with(')') {
        return None;
    }
    let b = line.as_bytes();
    let mut j = 2;
    while j + 1 < b.len() {
        match b[j] {
            b'\\' => j += 2,
            b']' if b[j + 1] == b'(' => break,
            _ => j += 1,
        }
    }
    if j + 1 >= b.len() {
        return None;
    }
    let src_raw = &line[j + 2..line.len() - 1];
    let mut k = 0;
    let sb = src_raw.as_bytes();
    while k < sb.len() {
        match sb[k] {
            b'\\' => k += 2,
            b')' | b' ' => return None,
            _ => k += 1,
        }
    }
    if src_raw.is_empty() {
        return None;
    }
    Some((inline::unescape(&line[2..j]), inline::unescape(src_raw)))
}

fn parse_blocks(lines: &[&str], links: &Links) -> Vec<Value> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if let Some(lang) = line.strip_prefix("```") {
            let end = lines[i + 1..].iter().position(|l| *l == "```").map_or(lines.len(), |p| i + 1 + p);
            let text = lines[i + 1..end].join("\n");
            let mut block =
                json!({ "type": "codeBlock", "attrs": { "language": if lang.is_empty() { Value::Null } else { lang.into() } } });
            if !text.is_empty() {
                block["content"] = json!([{ "type": "text", "text": text }]);
            }
            out.push(block);
            i = end + 1;
        } else if line == "---" {
            out.push(json!({ "type": "horizontalRule" }));
            i += 1;
        } else if let Some(level) = heading_level(line) {
            let (text, next) = joined(lines, i);
            out.push(json!({ "type": "heading", "attrs": { "level": level }, "content": inline_nodes(&text[level + 1..], links) }));
            i = next;
        } else if line.starts_with('>') {
            let end = lines[i..].iter().position(|l| !l.starts_with('>')).map_or(lines.len(), |p| i + p);
            let inner: Vec<&str> = lines[i..end].iter().map(|l| l.strip_prefix("> ").unwrap_or(&l[1..])).collect();
            out.push(json!({ "type": "blockquote", "content": parse_blocks(&inner, links) }));
            i = end;
        } else if task_marker(line).is_some() {
            let mut items = Vec::new();
            while let Some(checked) = lines.get(i).and_then(|l| task_marker(l)) {
                let mut inner = vec![&lines[i][6..]];
                i += 1;
                while i < lines.len() && lines[i].starts_with("  ") {
                    inner.push(&lines[i][2..]);
                    i += 1;
                }
                items.push(json!({ "type": "taskItem", "attrs": { "checked": checked }, "content": parse_blocks(&inner, links) }));
            }
            out.push(json!({ "type": "taskList", "content": items }));
        } else if line.starts_with("- ") || ordered_marker(line).is_some() {
            let ordered = !line.starts_with("- ");
            let start = ordered_marker(line).map_or(1, |(n, _)| n);
            let mut items = Vec::new();
            while i < lines.len() {
                let width = match (ordered, ordered_marker(lines[i])) {
                    (false, _) if lines[i].starts_with("- ") && task_marker(lines[i]).is_none() => 2,
                    (true, Some((_, w))) => w,
                    _ => break,
                };
                let pad = " ".repeat(width);
                let mut inner = vec![&lines[i][width..]];
                i += 1;
                while i < lines.len() && lines[i].starts_with(&pad) {
                    inner.push(&lines[i][width..]);
                    i += 1;
                }
                items.push(json!({ "type": "listItem", "content": parse_blocks(&inner, links) }));
            }
            out.push(if ordered {
                json!({ "type": "orderedList", "attrs": { "start": start, "type": null }, "content": items })
            } else {
                json!({ "type": "bulletList", "content": items })
            });
        } else if let Some((alt, src)) = image_line(line) {
            out.push(json!({ "type": "image", "attrs": { "src": src, "alt": if alt.is_empty() { Value::Null } else { alt.into() }, "title": null } }));
            i += 1;
        } else {
            let (text, next) = joined(lines, i);
            let mut p = json!({ "type": "paragraph" });
            let nodes = inline_nodes(&text, links);
            if !nodes.is_empty() {
                p["content"] = Value::Array(nodes);
            }
            out.push(p);
            i = next;
        }
    }
    out
}

fn marks_json(m: &Marks) -> Vec<Value> {
    let mut out = Vec::new();
    if let Some(href) = &m.link {
        out.push(
            json!({ "type": "link", "attrs": { "href": href, "target": "_blank", "rel": "noopener noreferrer nofollow", "class": null } }),
        );
    }
    for (on, name) in [
        (m.bold, "bold"),
        (m.code, "code"),
        (m.italic, "italic"),
        (m.strike, "strike"),
        (m.underline, "underline"),
    ] {
        if on {
            out.push(json!({ "type": name }));
        }
    }
    out
}

fn with_marks(mut node: Value, m: &Marks) -> Value {
    let marks = marks_json(m);
    if !marks.is_empty() {
        node["marks"] = Value::Array(marks);
    }
    node
}

pub fn inline_nodes(s: &str, links: &Links) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::new();
    for span in inline::parse(s) {
        let text = &s[span.range.clone()];
        let node = match span.kind {
            Kind::Text(m) => with_marks(json!({ "type": "text", "text": text }), &m),
            Kind::HardBreak => json!({ "type": "hardBreak" }),
            Kind::PageLink(m) => match links.resolve(text) {
                Some(id) => with_marks(json!({ "type": "pageLink", "attrs": { "id": id } }), &m),
                None => with_marks(json!({ "type": "text", "text": format!("[[{text}]]") }), &m),
            },
            Kind::Delim | Kind::Href => continue,
        };
        push_merged(&mut out, node);
    }
    out
}

/// Adds a node, joining it to the previous text node when both have the same marks, like ProseMirror.
fn push_merged(out: &mut Vec<Value>, node: Value) {
    if node["type"] == "text"
        && let Some(last) = out.last_mut()
        && last["type"] == "text"
        && last.get("marks") == node.get("marks")
    {
        let joined = format!("{}{}", last["text"].as_str().unwrap_or(""), node["text"].as_str().unwrap_or(""));
        last["text"] = joined.into();
        return;
    }
    out.push(node);
}

// ---------- round trip ----------

/// The doc without defaults: null attrs, extra link attrs, empty lists, mark order, split text nodes.
pub fn normalize(v: &Value) -> Value {
    let Some(obj) = v.as_object() else { return v.clone() };
    let mut out = Map::new();
    let kind = obj.get("type").and_then(Value::as_str).unwrap_or("");
    for (k, val) in obj {
        match k.as_str() {
            "attrs" => {
                let mut attrs = Map::new();
                for (ak, av) in val.as_object().into_iter().flatten() {
                    let keep = !av.is_null() && (kind != "link" || ak == "href");
                    if keep {
                        attrs.insert(ak.clone(), av.clone());
                    }
                }
                if kind == "orderedList" && !attrs.contains_key("start") {
                    attrs.insert("start".into(), 1.into());
                }
                if !attrs.is_empty() {
                    out.insert(k.clone(), Value::Object(attrs));
                }
            }
            "content" => {
                let mut nodes = Vec::new();
                for child in val.as_array().into_iter().flatten() {
                    let child = normalize(child);
                    if child["type"] == "text" && child["text"].as_str().is_none_or(str::is_empty) {
                        continue;
                    }
                    push_merged(&mut nodes, child);
                }
                if kind == "doc" && nodes.len() == 1 && nodes[0] == json!({ "type": "paragraph" }) {
                    nodes.clear();
                }
                if !nodes.is_empty() {
                    out.insert(k.clone(), Value::Array(nodes));
                }
            }
            "marks" => {
                let mut marks: Vec<Value> = val.as_array().into_iter().flatten().map(normalize).collect();
                marks.sort_by(|a, b| a["type"].as_str().cmp(&b["type"].as_str()));
                if !marks.is_empty() {
                    out.insert(k.clone(), Value::Array(marks));
                }
            }
            _ => {
                out.insert(k.clone(), val.clone());
            }
        }
    }
    if kind == "orderedList" && !out.contains_key("attrs") {
        out.insert("attrs".into(), json!({ "start": 1 }));
    }
    Value::Object(out)
}

/// The ids of the pages a doc links to.
pub fn link_ids(doc: &Value) -> Vec<String> {
    let mut ids = Vec::new();
    fn walk(v: &Value, ids: &mut Vec<String>) {
        if v["type"] == "pageLink"
            && let Some(id) = str_attr(v, "id")
            && !ids.iter().any(|i| i == id)
        {
            ids.push(id.to_string());
        }
        for c in children(v) {
            walk(c, ids);
        }
    }
    walk(doc, &mut ids);
    ids
}

/// The image sources in a doc.
pub fn image_srcs(doc: &Value) -> Vec<String> {
    let mut srcs = Vec::new();
    fn walk(v: &Value, srcs: &mut Vec<String>) {
        if v["type"] == "image"
            && let Some(src) = str_attr(v, "src")
            && !srcs.iter().any(|s| s == src)
        {
            srcs.push(src.to_string());
        }
        for c in children(v) {
            walk(c, srcs);
        }
    }
    walk(doc, &mut srcs);
    srcs
}

type Swap<'a> = &'a dyn Fn(&str) -> Option<String>;

/// A copy of the doc with page link ids and image sources swapped. None keeps the value.
/// Sync uses it, because this computer and the server give the same page different ids.
pub fn map_refs(doc: &Value, link: Swap, src: Swap) -> Value {
    let mut out = doc.clone();
    fn walk(v: &mut Value, link: Swap, src: Swap) {
        let (key, map): (&str, Swap) = match v["type"].as_str() {
            Some("pageLink") => ("id", link),
            Some("image") => ("src", src),
            _ => ("", &|_| None),
        };
        if !key.is_empty()
            && let Some(new) = v["attrs"][key].as_str().and_then(map)
        {
            v["attrs"][key] = new.into();
        }
        if let Some(c) = v.get_mut("content").and_then(Value::as_array_mut) {
            for child in c {
                walk(child, link, src);
            }
        }
    }
    walk(&mut out, link, src);
    out
}

/// The Markdown for a doc, or None when the editor would change it.
pub fn editable(doc: &Value, links: &Links) -> Option<String> {
    let md = to_markdown(doc, links);
    (normalize(&from_markdown(&md, links)) == normalize(doc)).then_some(md)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "11111111-1111-4111-8111-111111111111";

    fn links() -> Links {
        Links::new(vec![(A.into(), "Roadmap".into())])
    }

    fn round_trip(md: &str) {
        let doc = from_markdown(md, &links());
        assert_eq!(to_markdown(&doc, &links()), md, "doc: {doc:#}");
        assert!(editable(&doc, &links()).is_some());
    }

    #[test]
    fn markdown_round_trips() {
        round_trip("");
        round_trip("# Title\nplain **bold** *it* ***both*** ~~gone~~ <u>under</u> `code`");
        round_trip("## Two\n### Three\n\nafter a gap");
        round_trip("- one\n- two\n  - nested\n  second para\n- three");
        round_trip("- plain\n- [ ] open\n  - nested\n- [x] done **bold**\n- [ ] \n- plain");
        round_trip("3. three\n4. four\n   - inner");
        round_trip("> quoted\n>\n> - list in quote");
        round_trip("```rust\nfn main() {}\n\n```\n---\n![a cat](/files/11111111-1111-4111-8111-111111111111)");
        round_trip("see [[Roadmap]] and [the *docs*](https://x.dev/a_(b\\)) now");
        round_trip("line one\\\nline two");
        round_trip("\\# not a heading\n\\- not a list\n\\1. not ordered\n\\ leading space");
        round_trip("price \\* 3 \\[x\\] a\\\\b");
    }

    #[test]
    fn unresolved_links_stay_text() {
        let doc = from_markdown("[[Nope]]", &links());
        assert_eq!(doc["content"][0]["content"][0]["text"], "[[Nope]]");
    }

    #[test]
    fn web_docs_with_defaults_are_editable() {
        let doc = json!({ "type": "doc", "content": [
            { "type": "heading", "attrs": { "level": 2 }, "content": [{ "type": "text", "text": "Plan" }] },
            { "type": "paragraph", "content": [
                { "type": "text", "text": "go " },
                { "type": "text", "marks": [{ "type": "link", "attrs": { "href": "https://soroi.dev", "target": "_blank", "rel": "noopener noreferrer nofollow", "class": null } }, { "type": "bold" }], "text": "here" },
                { "type": "pageLink", "attrs": { "id": A } },
                { "type": "text", "text": " " }
            ] },
            { "type": "paragraph" },
            { "type": "orderedList", "attrs": { "start": 1, "type": null }, "content": [
                { "type": "listItem", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "a" }] }] }
            ] },
            { "type": "image", "attrs": { "src": "/files/x", "alt": null, "title": null, "width": null, "height": null } }
        ] });
        let md = editable(&doc, &links()).expect("editable");
        assert_eq!(md, "## Plan\ngo [**here**](https://soroi.dev)[[Roadmap]] \n\n1. a\n![](/files/x)");
    }

    #[test]
    fn web_checklists_are_editable() {
        let item = |checked: bool, text: &str| json!({ "type": "taskItem", "attrs": { "checked": checked }, "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": text }] }] });
        let doc = json!({ "type": "doc", "content": [{ "type": "taskList", "content": [item(false, "Milk"), item(true, "[ ] Bread")] }] });
        let md = editable(&doc, &links()).expect("editable");
        assert_eq!(md, "- [ ] Milk\n- [x] \\[ \\] Bread");
    }

    #[test]
    fn unknown_formatting_is_not_editable() {
        let table = json!({ "type": "doc", "content": [{ "type": "table" }] });
        assert!(editable(&table, &links()).is_none());
        let titled = json!({ "type": "doc", "content": [{ "type": "image", "attrs": { "src": "/a", "title": "x" } }] });
        assert!(editable(&titled, &links()).is_none());
        let highlight = json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "x", "marks": [{ "type": "highlight" }] }] }] });
        assert!(editable(&highlight, &links()).is_none());
        let empty_para = json!({ "type": "doc", "content": [{ "type": "paragraph" }] });
        assert_eq!(editable(&empty_para, &links()).as_deref(), Some(""));
    }
}
