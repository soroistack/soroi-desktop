//! OpenDocument spreadsheets (LibreOffice, Collabora). Formulas are OpenFormula: `of:=SUM([.A1:.B2];1)`
//! there, `=SUM(A1:B2,1)` here. Reads and writes values, formulas, bold and italic.

use std::collections::{BTreeMap, HashMap};

use roxmltree::{Document, Node};

use super::{Content, Sheet, all_values, esc, number_input, text_input, zip};
use crate::formula::Cell;
use crate::formula::address::{MAX_COLS, MAX_ROWS, key, key_col, key_row};
use crate::formula::refs::{point_text, sheet_prefix};
use crate::formula::tokens::{Kind, tokenize};
use crate::formula::values::Value;
use crate::model::Workbook;

const MIME: &str = "application/vnd.oasis.opendocument.spreadsheet";

const NS: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0" xmlns:of="urn:oasis:names:tc:opendocument:xmlns:of:1.2" office:version="1.3""#;

/// `=SUM(A1:B2,'My tab'!C3)` as OpenFormula: `of:=SUM([.A1:.B2];['My tab'.C3])`.
pub fn to_open_formula(formula: &str) -> String {
    let chars: Vec<char> = formula.chars().collect();
    let Ok(tokens) = tokenize(formula) else { return format!("of:={formula}") };
    let mut out = String::from("of:=");
    let mut at = 0;
    for t in tokens {
        let text = match &t.kind {
            Kind::Ref(r) => {
                let sheet = r.sheet.as_deref().map(|s| format!("'{}'", s.replace('\'', "''"))).unwrap_or_default();
                let end = r.end.map(|e| format!(":.{}", point_text(&e))).unwrap_or_default();
                format!("[{sheet}.{}{end}]", point_text(&r.start))
            }
            Kind::Op(",") => ";".into(),
            _ => continue,
        };
        out.extend(&chars[at..t.from]);
        out.push_str(&text);
        at = t.to;
    }
    out.extend(&chars[at..]);
    out
}

/// One end of an OpenFormula reference: `$'My tab'.$A$1` -> (Some("My tab"), "$A$1").
fn ods_point(p: &str) -> (Option<String>, String) {
    let p = p.strip_prefix('$').unwrap_or(p);
    if let Some(rest) = p.strip_prefix('\'') {
        let mut name = String::new();
        let mut chars = rest.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\'' {
                if chars.peek() == Some(&'\'') {
                    chars.next();
                    name.push('\'');
                    continue;
                }
                break;
            }
            name.push(c);
        }
        let cell: String = chars.collect();
        return (Some(name), cell.trim_start_matches('.').to_string());
    }
    match p.rsplit_once('.') {
        Some(("", cell)) => (None, cell.to_string()),
        Some((sheet, cell)) => (Some(sheet.to_string()), cell.to_string()),
        None => (None, p.to_string()),
    }
}

/// Splits on `:` outside quotes.
fn split_range(s: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    let mut quoted = false;
    for c in s.chars() {
        if c == '\'' {
            quoted = !quoted;
        }
        if c == ':' && !quoted {
            parts.push(String::new());
        } else {
            parts.last_mut().unwrap().push(c);
        }
    }
    parts
}

/// OpenFormula back to a formula here. `of:=SUM([.A1:.B2];1)` -> `=SUM(A1:B2,1)`.
pub fn from_open_formula(f: &str) -> String {
    let body = f.split_once(':').filter(|(ns, _)| !ns.contains(['=', '(', '['])).map_or(f, |(_, b)| b);
    let body = body.strip_prefix('=').unwrap_or(body);
    let chars: Vec<char> = body.chars().collect();
    let mut out = String::from("=");
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            let start = i;
            i += 1;
            while i < chars.len() {
                if chars[i] == '"' {
                    if chars.get(i + 1) == Some(&'"') {
                        i += 2;
                        continue;
                    }
                    break;
                }
                i += 1;
            }
            out.extend(&chars[start..(i + 1).min(chars.len())]);
            i += 1;
            continue;
        }
        if c == '[' {
            let start = i + 1;
            let mut quoted = false;
            while i < chars.len() && (chars[i] != ']' || quoted) {
                if chars[i] == '\'' {
                    quoted = !quoted;
                }
                i += 1;
            }
            let inner: String = chars[start..i.min(chars.len())].iter().collect();
            let parts = split_range(&inner);
            let (sheet, first) = ods_point(&parts[0]);
            out.push_str(&sheet.map(|s| sheet_prefix(&s)).unwrap_or_default());
            out.push_str(&first);
            for p in &parts[1..] {
                out.push(':');
                out.push_str(&ods_point(p).1);
            }
            i += 1;
            continue;
        }
        out.push(if c == ';' { ',' } else { c });
        i += 1;
    }
    out
}

fn value_attrs(v: &Value) -> String {
    match v {
        Value::Num(n) => format!(" office:value-type=\"float\" office:value=\"{n}\""),
        Value::Bool(b) => format!(" office:value-type=\"boolean\" office:boolean-value=\"{b}\""),
        Value::Text(t) => format!(" office:value-type=\"string\" office:string-value=\"{}\"", esc(t)),
        Value::Err(_) | Value::Empty => String::new(),
    }
}

fn shown(v: &Value) -> String {
    match v {
        Value::Bool(true) => "TRUE".into(),
        Value::Bool(false) => "FALSE".into(),
        Value::Empty => String::new(),
        v => crate::formula::values::display(v),
    }
}

fn paragraphs(text: &str) -> String {
    text.split('\n').map(|l| format!("<text:p>{}</text:p>", esc(l))).collect()
}

fn cell_xml(cell: &Cell, value: Option<&Value>) -> String {
    let style = match (cell.bold, cell.italic) {
        (true, true) => " table:style-name=\"ceBI\"",
        (true, false) => " table:style-name=\"ceB\"",
        (false, true) => " table:style-name=\"ceI\"",
        _ => "",
    };
    match super::content(cell, value) {
        Content::Formula(f, v) => {
            format!("<table:table-cell{style} table:formula=\"{}\"{}>{}</table:table-cell>", esc(&to_open_formula(f)), value_attrs(v), paragraphs(&shown(v)))
        }
        Content::Plain(Value::Empty) => format!("<table:table-cell{style}/>"),
        Content::Plain(v) => {
            let attrs = if let Value::Text(_) = v { " office:value-type=\"string\"".to_string() } else { value_attrs(&v) };
            format!("<table:table-cell{style}{attrs}>{}</table:table-cell>", paragraphs(&shown(&v)))
        }
    }
}

pub fn export(wb: &Workbook) -> Vec<u8> {
    let values = all_values(wb);
    let mut body = String::new();
    for (i, tab) in wb.tabs.iter().enumerate() {
        body.push_str(&format!("<table:table table:name=\"{}\">", esc(&tab.name)));
        let mut rows: BTreeMap<u32, Vec<(u32, &Cell, u64)>> = BTreeMap::new();
        for (&k, c) in &tab.cells {
            rows.entry(key_row(k)).or_default().push((key_col(k), c, k));
        }
        let mut next_row = 0;
        for (r, cells) in rows {
            if r > next_row {
                body.push_str(&format!("<table:table-row table:number-rows-repeated=\"{}\"><table:table-cell/></table:table-row>", r - next_row));
            }
            body.push_str("<table:table-row>");
            let mut next_col = 0;
            for (c, cell, k) in cells {
                if c > next_col {
                    body.push_str(&format!("<table:table-cell table:number-columns-repeated=\"{}\"/>", c - next_col));
                }
                body.push_str(&cell_xml(cell, values[i].get(&k)));
                next_col = c + 1;
            }
            body.push_str("</table:table-row>");
            next_row = r + 1;
        }
        if next_row == 0 {
            body.push_str("<table:table-row><table:table-cell/></table:table-row>");
        }
        body.push_str("</table:table>");
    }
    let content = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<office:document-content {NS}><office:automatic-styles>\
         <style:style style:name=\"ceB\" style:family=\"table-cell\"><style:text-properties fo:font-weight=\"bold\"/></style:style>\
         <style:style style:name=\"ceI\" style:family=\"table-cell\"><style:text-properties fo:font-style=\"italic\"/></style:style>\
         <style:style style:name=\"ceBI\" style:family=\"table-cell\"><style:text-properties fo:font-weight=\"bold\" fo:font-style=\"italic\"/></style:style>\
         </office:automatic-styles><office:body><office:spreadsheet>{body}</office:spreadsheet></office:body></office:document-content>"
    );
    let manifest = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.3\">\
         <manifest:file-entry manifest:full-path=\"/\" manifest:media-type=\"{MIME}\"/>\
         <manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\"/></manifest:manifest>"
    );
    zip::write(&[("mimetype", MIME.as_bytes()), ("META-INF/manifest.xml", manifest.as_bytes()), ("content.xml", content.as_bytes())])
}

// ---- Reading ----

fn attr<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == name).map(|a| a.value())
}

fn named<'a, 'i>(n: Node<'a, 'i>, name: &'static str) -> impl Iterator<Item = Node<'a, 'i>> {
    n.children().filter(move |c| c.tag_name().name() == name)
}

/// The text of a `text:p`, with `text:s` spaces, tabs and line breaks.
fn para_text(n: Node, out: &mut String) {
    for c in n.children() {
        if c.is_text() {
            out.push_str(c.text().unwrap_or(""));
            continue;
        }
        match c.tag_name().name() {
            "s" => out.extend(std::iter::repeat_n(' ', attr(c, "c").and_then(|c| c.parse().ok()).unwrap_or(1))),
            "tab" => out.push('\t'),
            "line-break" => out.push('\n'),
            "annotation" => {}
            _ => para_text(c, out),
        }
    }
}

/// Rows of a table in order, also inside header and group wrappers.
fn rows<'a, 'i>(n: Node<'a, 'i>, out: &mut Vec<Node<'a, 'i>>) {
    for c in n.children().filter(Node::is_element) {
        match c.tag_name().name() {
            "table-row" => out.push(c),
            "table-header-rows" | "table-rows" | "table-row-group" => rows(c, out),
            _ => {}
        }
    }
}

fn cell_input(c: Node) -> String {
    if let Some(f) = attr(c, "formula") {
        return from_open_formula(f);
    }
    let paras: Vec<String> = named(c, "p")
        .map(|p| {
            let mut s = String::new();
            para_text(p, &mut s);
            s
        })
        .collect();
    let text = paras.join("\n");
    match attr(c, "value-type") {
        Some("float" | "percentage" | "currency") => attr(c, "value").and_then(|v| v.parse::<f64>().ok()).map(number_input).unwrap_or(text),
        Some("boolean") => if attr(c, "boolean-value") == Some("true") { "TRUE".into() } else { "FALSE".into() },
        Some("date") => attr(c, "date-value").map(|d| d.replacen('T', " ", 1).chars().take(16).collect()).unwrap_or(text),
        Some(_) => text_input(&text),
        None => text,
    }
}

pub fn import(bytes: &[u8]) -> Result<Vec<Sheet>, String> {
    let files = zip::read(bytes)?;
    let xml = files.get("content.xml").ok_or("This is not an OpenDocument spreadsheet (.ods).")?;
    let xml = std::str::from_utf8(xml).map_err(|_| "The .ods file has text that is not UTF-8.".to_string())?;
    let doc = Document::parse(xml).map_err(|_| "The .ods file does not read.".to_string())?;
    let mut styles: HashMap<&str, (bool, bool)> = HashMap::new();
    for s in doc.descendants().filter(|n| n.tag_name().name() == "style" && attr(*n, "family") == Some("table-cell")) {
        let Some(name) = attr(s, "name") else { continue };
        let props = named(s, "text-properties").next();
        let bold = props.and_then(|p| attr(p, "font-weight")).is_some_and(|w| w == "bold" || w.parse::<u32>().is_ok_and(|n| n >= 600));
        let italic = props.and_then(|p| attr(p, "font-style")).is_some_and(|s| s == "italic" || s == "oblique");
        styles.insert(name, (bold, italic));
    }
    let Some(sheet_root) = doc.descendants().find(|n| n.tag_name().name() == "spreadsheet") else { return Err("This is not an OpenDocument spreadsheet (.ods).".into()) };
    let mut out = Vec::new();
    for table in named(sheet_root, "table") {
        let mut cells = BTreeMap::new();
        let mut list = Vec::new();
        rows(table, &mut list);
        let mut r: u32 = 0;
        for row in list {
            let repeat: u32 = attr(row, "number-rows-repeated").and_then(|n| n.parse().ok()).unwrap_or(1).max(1);
            let mut c: u32 = 0;
            let mut found = Vec::new();
            for cell in row.children().filter(|n| matches!(n.tag_name().name(), "table-cell" | "covered-table-cell")) {
                let span: u32 = attr(cell, "number-columns-repeated").and_then(|n| n.parse().ok()).unwrap_or(1).max(1);
                let input = cell_input(cell);
                let (bold, italic) = attr(cell, "style-name").and_then(|s| styles.get(s).copied()).unwrap_or_default();
                if !input.is_empty() {
                    for k in 0..span.min(MAX_COLS.saturating_sub(c)) {
                        found.push((c + k, Cell { bold, italic, ..Cell::text(input.clone()) }));
                    }
                }
                c = c.saturating_add(span);
            }
            if !found.is_empty() {
                for k in 0..repeat.min(MAX_ROWS.saturating_sub(r)) {
                    for (col, cell) in &found {
                        cells.insert(key(r + k, *col), cell.clone());
                    }
                }
            }
            r = r.saturating_add(repeat);
        }
        out.push(Sheet { name: attr(table, "name").unwrap_or("Sheet").to_string(), cells });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_formulas_both_ways() {
        assert_eq!(to_open_formula("SUM(A1:B2,'My tab'!C3)&\"a,b\""), "of:=SUM([.A1:.B2];['My tab'.C3])&\"a,b\"");
        assert_eq!(from_open_formula("of:=SUM([.A1:.B2];[$'My tab'.$C$3])&\"a;b\""), "=SUM(A1:B2,'My tab'!$C$3)&\"a;b\"");
        assert_eq!(from_open_formula("of:=[Data.A1]+[.B:.B]"), "=Data!A1+B:B");
        assert_eq!(from_open_formula("=1+2"), "=1+2");
    }
}
