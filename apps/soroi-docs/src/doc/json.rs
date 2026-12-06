//! Reads and writes the web editor's JSON. A top-level node turns into blocks only when the blocks
//! write back the same node (after `normalize`). Else it stays as it came.

use std::sync::Arc;

use serde_json::{Map, Value, json};

use super::{Align, Block, Doc, Kind, Para, Style};

pub fn doc_of(v: &Value) -> Doc {
    let mut blocks = Vec::new();
    for node in v["content"].as_array().map(Vec::as_slice).unwrap_or_default() {
        match parse_top(node) {
            Some(parsed) if normalize(&Value::Array(write_blocks(&parsed))) == normalize(&json!([node])) => {
                blocks.extend(parsed)
            }
            _ => blocks.push(Block::Other(Arc::new(node.clone()))),
        }
    }
    let mut doc = Doc { blocks };
    doc.ensure_editable();
    doc
}

pub fn doc_json(doc: &Doc) -> Value {
    json!({ "type": "doc", "content": write_blocks(&doc.blocks) })
}

// ---- Reading ----

fn s(v: &Value) -> Option<Arc<str>> {
    v.as_str().map(Arc::from)
}

fn style_of(marks: &Value) -> Option<Style> {
    let mut st = Style::default();
    for m in marks.as_array().map(Vec::as_slice).unwrap_or_default() {
        let a = &m["attrs"];
        match m["type"].as_str()? {
            "bold" => st.bold = true,
            "italic" => st.italic = true,
            "underline" => st.underline = true,
            "strike" => st.strike = true,
            "code" => st.code = true,
            "link" => st.link = Some(Arc::from(compact(a).to_string())),
            "textStyle" => {
                st.font = s(&a["fontFamily"]);
                st.size = s(&a["fontSize"]);
                st.color = s(&a["color"]);
            }
            "highlight" => st.highlight = Some(s(&a["color"]).unwrap_or_else(|| Arc::from(""))),
            _ => return None,
        }
    }
    Some(st)
}

fn inline_into(p: &mut Para, content: &Value) -> Option<()> {
    for n in content.as_array().map(Vec::as_slice).unwrap_or_default() {
        let style = style_of(&n["marks"])?;
        let at = p.len();
        match n["type"].as_str()? {
            "text" => p.insert(at, n["text"].as_str()?, &style),
            "hardBreak" => p.insert(at, "\n", &style),
            _ => return None,
        }
    }
    Some(())
}

fn align_of(v: &Value) -> Option<Align> {
    v["attrs"]["textAlign"].as_str().and_then(Align::from_key)
}

fn para_of(node: &Value, kind: Kind) -> Option<Para> {
    let mut p = Para::new(kind);
    p.align = align_of(node);
    inline_into(&mut p, &node["content"])?;
    Some(p)
}

fn list_into(node: &Value, depth: u8, out: &mut Vec<Block>) -> Option<()> {
    let ordered = node["type"] == "orderedList";
    let start = node["attrs"]["start"].as_u64().unwrap_or(1) as u32;
    for item in node["content"].as_array()? {
        if item["type"] != "listItem" {
            return None;
        }
        let parts = item["content"].as_array()?;
        let first = parts.first()?;
        if first["type"] != "paragraph" {
            return None;
        }
        out.push(Block::Para(para_of(first, Kind::Item { ordered, depth, start })?));
        for sub in &parts[1..] {
            if !matches!(sub["type"].as_str(), Some("bulletList" | "orderedList")) {
                return None;
            }
            list_into(sub, depth.checked_add(1)?, out)?;
        }
    }
    Some(())
}

fn parse_top(node: &Value) -> Option<Vec<Block>> {
    let mut out = Vec::new();
    match node["type"].as_str()? {
        "paragraph" => out.push(Block::Para(para_of(node, Kind::Paragraph)?)),
        "heading" => {
            let level = node["attrs"]["level"].as_u64()?;
            if !(1..=4).contains(&level) {
                return None;
            }
            out.push(Block::Para(para_of(node, Kind::Heading(level as u8))?));
        }
        "bulletList" | "orderedList" => list_into(node, 0, &mut out)?,
        "blockquote" => {
            for p in node["content"].as_array()? {
                if p["type"] != "paragraph" {
                    return None;
                }
                out.push(Block::Para(para_of(p, Kind::Quote)?));
            }
        }
        "codeBlock" => {
            let mut p = Para::new(Kind::Code { language: s(&node["attrs"]["language"]) });
            for t in node["content"].as_array().map(Vec::as_slice).unwrap_or_default() {
                if t["type"] != "text" || t.get("marks").is_some_and(|m| m.as_array().is_some_and(|a| !a.is_empty())) {
                    return None;
                }
                let at = p.len();
                p.insert(at, t["text"].as_str()?, &Style::default());
            }
            out.push(Block::Para(p));
        }
        "pageBreak" => out.push(Block::PageBreak),
        "horizontalRule" => out.push(Block::Rule),
        _ => return None,
    }
    Some(out)
}

// ---- Writing ----

fn marks_of(st: &Style) -> Vec<Value> {
    let mut m = Vec::new();
    for (on, name) in [(st.bold, "bold"), (st.italic, "italic"), (st.underline, "underline"), (st.strike, "strike"), (st.code, "code")] {
        if on {
            m.push(json!({ "type": name }));
        }
    }
    if let Some(link) = &st.link {
        m.push(json!({ "type": "link", "attrs": serde_json::from_str::<Value>(link).unwrap_or(Value::Null) }));
    }
    if st.font.is_some() || st.size.is_some() || st.color.is_some() {
        m.push(json!({ "type": "textStyle", "attrs": {
            "fontFamily": st.font.as_deref(),
            "fontSize": st.size.as_deref(),
            "color": st.color.as_deref(),
        }}));
    }
    if let Some(h) = &st.highlight {
        m.push(json!({ "type": "highlight", "attrs": { "color": if h.is_empty() { None } else { Some(&**h) } } }));
    }
    m
}

fn with_marks(mut node: Value, st: &Style) -> Value {
    let marks = marks_of(st);
    if !marks.is_empty() {
        node["marks"] = Value::Array(marks);
    }
    node
}

fn inline_json(p: &Para) -> Vec<Value> {
    let mut out = Vec::new();
    for (run, st) in p.runs() {
        for (i, part) in run.split('\n').enumerate() {
            if i > 0 {
                out.push(with_marks(json!({ "type": "hardBreak" }), st));
            }
            if !part.is_empty() {
                out.push(with_marks(json!({ "type": "text", "text": part }), st));
            }
        }
    }
    out
}

fn text_node(p: &Para, kind: &str) -> Value {
    let mut node = json!({ "type": kind, "attrs": { "textAlign": p.align.map(Align::key) } });
    if let Kind::Heading(level) = p.kind {
        node["attrs"]["level"] = json!(level);
    }
    let content = inline_json(p);
    if !content.is_empty() {
        node["content"] = Value::Array(content);
    }
    node
}

/// Builds one list from `items[*i..]` at `depth`. Depths are already at most one deeper than the
/// item before.
fn build_list(items: &[(&Para, u8)], i: &mut usize, depth: u8) -> Value {
    let Kind::Item { ordered, start, .. } = items[*i].0.kind else { unreachable!() };
    let mut children = Vec::new();
    while *i < items.len() {
        let (p, d) = items[*i];
        let Kind::Item { ordered: o, .. } = p.kind else { break };
        if d < depth || (d == depth && o != ordered && !children.is_empty()) {
            break;
        }
        let mut content = vec![text_node(p, "paragraph")];
        *i += 1;
        while *i < items.len() && items[*i].1 > depth {
            content.push(build_list(items, i, depth + 1));
        }
        children.push(json!({ "type": "listItem", "content": content }));
    }
    let mut node = json!({ "type": if ordered { "orderedList" } else { "bulletList" }, "content": children });
    if ordered {
        node["attrs"] = json!({ "start": start, "type": null });
    }
    node
}

pub fn write_blocks(blocks: &[Block]) -> Vec<Value> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < blocks.len() {
        match &blocks[i] {
            Block::Para(p) => match &p.kind {
                Kind::Paragraph | Kind::Heading(_) => {
                    out.push(text_node(p, if p.kind == Kind::Paragraph { "paragraph" } else { "heading" }));
                    i += 1;
                }
                Kind::Item { .. } => {
                    let mut items = Vec::new();
                    let mut prev: Option<u8> = None;
                    while let Some(Block::Para(q @ Para { kind: Kind::Item { depth, .. }, .. })) = blocks.get(i) {
                        let d = prev.map_or(0, |p| (*depth).min(p + 1));
                        items.push((q, d));
                        prev = Some(d);
                        i += 1;
                    }
                    let mut k = 0;
                    while k < items.len() {
                        out.push(build_list(&items, &mut k, 0));
                    }
                }
                Kind::Quote => {
                    let mut content = Vec::new();
                    while let Some(Block::Para(q @ Para { kind: Kind::Quote, .. })) = blocks.get(i) {
                        content.push(text_node(q, "paragraph"));
                        i += 1;
                    }
                    out.push(json!({ "type": "blockquote", "content": content }));
                }
                Kind::Code { language } => {
                    let mut node = json!({ "type": "codeBlock", "attrs": { "language": language.as_deref() } });
                    if !p.text.is_empty() {
                        node["content"] = json!([{ "type": "text", "text": p.text }]);
                    }
                    out.push(node);
                    i += 1;
                }
            },
            Block::PageBreak => {
                out.push(json!({ "type": "pageBreak" }));
                i += 1;
            }
            Block::Rule => {
                out.push(json!({ "type": "horizontalRule" }));
                i += 1;
            }
            Block::Other(v) => {
                out.push((**v).clone());
                i += 1;
            }
        }
    }
    out
}

// ---- Comparing ----

/// An object without null values.
fn compact(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(m.iter().filter(|(_, v)| !v.is_null()).map(|(k, v)| (k.clone(), v.clone())).collect()),
        _ => Value::Object(Map::new()),
    }
}

/// The JSON with editor defaults removed, so two ways to write the same content compare equal:
/// null attributes, `start: 1`, empty attrs, content and marks, textStyle marks without values,
/// and mark order.
pub fn normalize(v: &Value) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.iter().map(normalize).collect()),
        Value::Object(m) => {
            let kind = m.get("type").and_then(Value::as_str).unwrap_or("");
            let mut out = Map::new();
            for (k, val) in m {
                match k.as_str() {
                    "attrs" => {
                        let mut a = compact(val);
                        if kind == "orderedList" && a.get("start") == Some(&json!(1)) {
                            a.as_object_mut().map(|o| o.remove("start"));
                        }
                        if a.as_object().is_some_and(|o| !o.is_empty()) {
                            out.insert(k.clone(), a);
                        }
                    }
                    "marks" => {
                        let mut marks: Vec<Value> = val
                            .as_array()
                            .map(Vec::as_slice)
                            .unwrap_or_default()
                            .iter()
                            .map(normalize)
                            .filter(|mk| !(mk["type"] == "textStyle" && mk.get("attrs").is_none()))
                            .collect();
                        marks.sort_by(|a, b| a["type"].as_str().cmp(&b["type"].as_str()));
                        if !marks.is_empty() {
                            out.insert(k.clone(), Value::Array(marks));
                        }
                    }
                    "content" if val.as_array().is_some_and(Vec::is_empty) => {}
                    _ => {
                        out.insert(k.clone(), normalize(val));
                    }
                }
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// The paragraphs of a table cell, for drawing. Content that is not a paragraph shows as its text.
pub fn cell_paras(cell: &Value) -> Vec<Para> {
    cell["content"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|n| {
            let kind = match n["type"].as_str() {
                Some("heading") => Kind::Heading(n["attrs"]["level"].as_u64().unwrap_or(1).clamp(1, 4) as u8),
                _ => Kind::Paragraph,
            };
            para_of(n, kind.clone()).unwrap_or_else(|| Para::plain(kind, &node_text(n)))
        })
        .collect()
}

/// The text inside any node, for search.
pub fn node_text(v: &Value) -> String {
    let mut out = String::new();
    fn walk(v: &Value, out: &mut String) {
        if let Some(t) = v["text"].as_str() {
            out.push_str(t);
        }
        for c in v["content"].as_array().map(Vec::as_slice).unwrap_or_default() {
            walk(c, out);
            if c["type"] == "paragraph" {
                out.push(' ');
            }
        }
    }
    walk(v, &mut out);
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(body: Value) -> Doc {
        let doc = doc_of(&body);
        assert_eq!(normalize(&doc_json(&doc)), normalize(&body), "round trip changed the doc");
        doc
    }

    #[test]
    fn reads_and_writes_text_marks_and_headings() {
        let body = json!({ "type": "doc", "content": [
            { "type": "heading", "attrs": { "textAlign": null, "level": 1 }, "content": [{ "type": "text", "text": "Offer" }] },
            { "type": "paragraph", "attrs": { "textAlign": "center" }, "content": [
                { "type": "text", "text": "Plain " },
                { "type": "text", "marks": [{ "type": "bold" }, { "type": "textStyle", "attrs": { "fontFamily": "Georgia", "fontSize": "14pt", "color": null } }], "text": "loud" },
                { "type": "hardBreak" },
                { "type": "text", "marks": [{ "type": "link", "attrs": { "href": "https://soroi.dev", "target": "_blank", "rel": null, "class": null } }], "text": "link" },
                { "type": "text", "marks": [{ "type": "highlight", "attrs": { "color": "#fde68a" } }], "text": " mark" },
            ]},
            { "type": "paragraph", "attrs": { "textAlign": null } },
        ]});
        let doc = round_trip(body);
        assert_eq!(doc.blocks.len(), 3);
        let p = doc.para(1).unwrap();
        assert_eq!(p.text, "Plain loud\nlink mark");
        assert_eq!(p.align, Some(Align::Center));
        assert_eq!(p.style_at(8).font.as_deref(), Some("Georgia"));
        assert_eq!(p.style_at(13).href().as_deref(), Some("https://soroi.dev"));
    }

    #[test]
    fn flattens_nested_lists_and_builds_them_again() {
        let item = |t: &str, sub: Option<Value>| {
            let mut c = vec![json!({ "type": "paragraph", "attrs": { "textAlign": null }, "content": [{ "type": "text", "text": t }] })];
            c.extend(sub);
            json!({ "type": "listItem", "content": c })
        };
        let body = json!({ "type": "doc", "content": [
            { "type": "bulletList", "content": [
                item("a", Some(json!({ "type": "orderedList", "attrs": { "start": 1, "type": null }, "content": [item("a1", None), item("a2", None)] }))),
                item("b", None),
            ]},
            { "type": "orderedList", "attrs": { "start": 3, "type": null }, "content": [item("c", None)] },
            { "type": "blockquote", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "q" }] }] },
            { "type": "codeBlock", "attrs": { "language": null }, "content": [{ "type": "text", "text": "x = 1\ny = 2" }] },
            { "type": "pageBreak" },
            { "type": "horizontalRule" },
            { "type": "paragraph" },
        ]});
        let doc = round_trip(body);
        let kinds: Vec<_> = doc.blocks.iter().map(|b| b.para().map(|p| p.kind.clone())).collect();
        assert_eq!(kinds[1], Some(Kind::Item { ordered: true, depth: 1, start: 1 }));
        assert_eq!(kinds[4], Some(Kind::Item { ordered: true, depth: 0, start: 3 }));
        assert_eq!(kinds[5], Some(Kind::Quote));
        assert!(matches!(doc.blocks[7], Block::PageBreak));
    }

    #[test]
    fn keeps_tables_images_and_odd_lists_as_they_came() {
        let table = json!({ "type": "table", "content": [{ "type": "tableRow", "content": [
            { "type": "tableCell", "attrs": { "colspan": 1, "rowspan": 1, "colwidth": null }, "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "cell" }] }] }
        ]}]});
        let two_paras = json!({ "type": "bulletList", "content": [{ "type": "listItem", "content": [
            { "type": "paragraph", "content": [{ "type": "text", "text": "one" }] },
            { "type": "paragraph", "content": [{ "type": "text", "text": "two" }] },
        ]}]});
        let odd_mark = json!({ "type": "paragraph", "content": [{ "type": "text", "text": "x", "marks": [{ "type": "subscript" }] }] });
        let nodes = vec![table, two_paras, odd_mark, json!({ "type": "image", "attrs": { "src": "/files/x" } })];
        let doc = doc_of(&json!({ "type": "doc", "content": nodes }));
        assert_eq!(doc.blocks.iter().filter(|b| matches!(b, Block::Other(_))).count(), 4);
        // The cursor needs a paragraph after the image.
        assert!(matches!(doc.blocks.last(), Some(Block::Para(_))));
        let back = doc_json(&doc);
        assert_eq!(back["content"].as_array().unwrap()[..4], nodes[..]);
        assert_eq!(doc.plain_text(), "cell\none two\nx");
    }

    #[test]
    fn an_empty_body_opens_with_one_paragraph() {
        let doc = doc_of(&json!({ "type": "doc", "content": [] }));
        assert_eq!(doc, Doc::default());
    }
}
