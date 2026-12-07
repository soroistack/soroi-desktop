//! Excel workbooks. Writes inline strings and four styles (plain, bold, italic, both). Reads shared
//! strings, formulas, bold, italic and date formats. Other formats and styles are dropped.

use std::collections::{BTreeMap, HashMap};

use roxmltree::{Document, Node};

use super::{Content, Sheet, all_values, date_text, esc, number_input, text_input, zip};
use crate::formula::Cell;
use crate::formula::address::{MAX_COLS, MAX_ROWS, cell_name, key, key_col, key_row, parse_cell_name};
use crate::formula::values::Value;
use crate::model::Workbook;

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>{sheets}</Types>"#;

const ROOT_RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;

const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><fonts count="4"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font><font><i/><sz val="11"/><name val="Calibri"/></font><font><b/><i/><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="4"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/><xf numFmtId="0" fontId="2" fillId="0" borderId="0" xfId="0" applyFont="1"/><xf numFmtId="0" fontId="3" fillId="0" borderId="0" xfId="0" applyFont="1"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"#;

const MAIN: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

/// Excel allows 31 characters and none of []:*?/\ in a sheet name.
fn sheet_name(name: &str) -> String {
    name.chars().filter(|c| !"[]:*?/\\".contains(*c)).take(31).collect()
}

fn cell_xml(out: &mut String, at: &str, cell: &Cell, value: Option<&Value>) {
    let s = usize::from(cell.bold) + 2 * usize::from(cell.italic);
    let style = if s > 0 { format!(" s=\"{s}\"") } else { String::new() };
    let typed = |v: &Value| match v {
        Value::Num(n) => (String::new(), format!("<v>{n}</v>")),
        Value::Bool(b) => (" t=\"b\"".into(), format!("<v>{}</v>", u8::from(*b))),
        Value::Err(e) => (" t=\"e\"".into(), format!("<v>{}</v>", esc(e.text()))),
        Value::Text(t) => (" t=\"str\"".into(), format!("<v>{}</v>", esc(t))),
        Value::Empty => (String::new(), String::new()),
    };
    match super::content(cell, value) {
        Content::Formula(f, v) => {
            let (t, v) = typed(v);
            out.push_str(&format!("<c r=\"{at}\"{style}{t}><f>{}</f>{v}</c>", esc(f)));
        }
        Content::Plain(Value::Text(t)) => {
            out.push_str(&format!("<c r=\"{at}\"{style} t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>", esc(&t)));
        }
        Content::Plain(v) => {
            let (t, v) = typed(&v);
            out.push_str(&format!("<c r=\"{at}\"{style}{t}>{v}</c>"));
        }
    }
}

pub fn export(wb: &Workbook) -> Vec<u8> {
    let values = all_values(wb);
    let mut sheets = Vec::new();
    for (i, tab) in wb.tabs.iter().enumerate() {
        let mut x = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<worksheet xmlns=\"{MAIN}\"><sheetData>");
        let mut row = None;
        for (&k, cell) in &tab.cells {
            if cell.input.is_empty() && !cell.bold && !cell.italic {
                continue;
            }
            if row != Some(key_row(k)) {
                if row.is_some() {
                    x.push_str("</row>");
                }
                row = Some(key_row(k));
                x.push_str(&format!("<row r=\"{}\">", key_row(k) + 1));
            }
            cell_xml(&mut x, &cell_name(key_row(k), key_col(k)), cell, values[i].get(&k));
        }
        if row.is_some() {
            x.push_str("</row>");
        }
        x.push_str("</sheetData></worksheet>");
        sheets.push(x);
    }
    let names = wb.tabs.iter().enumerate().map(|(i, t)| format!("<sheet name=\"{}\" sheetId=\"{}\" r:id=\"rId{}\"/>", esc(&sheet_name(&t.name)), i + 1, i + 1));
    let workbook = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<workbook xmlns=\"{MAIN}\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\"><sheets>{}</sheets></workbook>",
        names.collect::<String>()
    );
    let n = sheets.len();
    let mut rels: String = (1..=n)
        .map(|i| format!("<Relationship Id=\"rId{i}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet\" Target=\"worksheets/sheet{i}.xml\"/>"))
        .collect();
    rels.push_str(&format!("<Relationship Id=\"rId{}\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>", n + 1));
    let rels = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{rels}</Relationships>");
    let overrides: String = (1..=n)
        .map(|i| format!("<Override PartName=\"/xl/worksheets/sheet{i}.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>"))
        .collect();
    let types = CONTENT_TYPES.replace("{sheets}", &overrides);
    let paths: Vec<String> = (1..=n).map(|i| format!("xl/worksheets/sheet{i}.xml")).collect();
    let mut entries: Vec<(&str, &[u8])> = vec![
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", ROOT_RELS.as_bytes()),
        ("xl/workbook.xml", workbook.as_bytes()),
        ("xl/_rels/workbook.xml.rels", rels.as_bytes()),
        ("xl/styles.xml", STYLES.as_bytes()),
    ];
    for (p, x) in paths.iter().zip(&sheets) {
        entries.push((p, x.as_bytes()));
    }
    zip::write(&entries)
}

// ---- Reading ----

fn kids<'a, 'i>(n: Node<'a, 'i>, name: &'static str) -> impl Iterator<Item = Node<'a, 'i>> {
    n.children().filter(move |c| c.tag_name().name() == name)
}

fn kid<'a, 'i>(n: Node<'a, 'i>, name: &'static str) -> Option<Node<'a, 'i>> {
    kids(n, name).next()
}

/// An attribute by local name, so `r:id` matches whatever the prefix is.
fn attr<'a>(n: Node<'a, '_>, name: &str) -> Option<&'a str> {
    n.attributes().find(|a| a.name() == name).map(|a| a.value())
}

/// All `t` text under a node, which joins the runs of rich text and skips phonetic hints.
fn all_text(n: Node) -> String {
    n.descendants()
        .filter(|d| d.tag_name().name() == "t" && !d.ancestors().any(|a| a.tag_name().name() == "rPh"))
        .filter_map(|d| d.text())
        .collect()
}

fn parse(bytes: &[u8]) -> Result<String, String> {
    String::from_utf8(bytes.to_vec()).map_err(|_| "The .xlsx file has text that is not UTF-8.".to_string())
}

/// Style index -> (bold, italic, date format, with time).
fn read_styles(xml: &str) -> Vec<(bool, bool, bool, bool)> {
    let Ok(doc) = Document::parse(xml) else { return Vec::new() };
    let root = doc.root_element();
    let fonts: Vec<(bool, bool)> = kid(root, "fonts")
        .map(|f| kids(f, "font").map(|f| (kid(f, "b").is_some_and(|b| attr(b, "val") != Some("0")), kid(f, "i").is_some_and(|i| attr(i, "val") != Some("0")))).collect())
        .unwrap_or_default();
    let mut custom = HashMap::new();
    if let Some(n) = kid(root, "numFmts") {
        for f in kids(n, "numFmt") {
            if let (Some(id), Some(code)) = (attr(f, "numFmtId").and_then(|i| i.parse::<u32>().ok()), attr(f, "formatCode")) {
                custom.insert(id, code.to_string());
            }
        }
    }
    let Some(xfs) = kid(root, "cellXfs") else { return Vec::new() };
    kids(xfs, "xf")
        .map(|x| {
            let font = attr(x, "fontId").and_then(|i| i.parse::<usize>().ok()).and_then(|i| fonts.get(i).copied()).unwrap_or_default();
            let fmt = attr(x, "numFmtId").and_then(|i| i.parse::<u32>().ok()).unwrap_or(0);
            let (date, time) = match fmt {
                14..=17 => (true, false),
                22 => (true, true),
                id => custom.get(&id).map_or((false, false), |code| {
                    // Quoted text and [colour] parts are not date letters.
                    let bare: String = code.split('"').step_by(2).collect::<String>().split('[').map(|p| p.split_once(']').map_or(p, |x| x.1)).collect();
                    let lower = bare.to_lowercase();
                    let date = lower.contains('y') || lower.contains('d');
                    (date, date && lower.contains('h'))
                }),
            };
            (font.0, font.1, date, time)
        })
        .collect()
}

fn read_sheet(xml: &str, shared: &[String], styles: &[(bool, bool, bool, bool)]) -> Result<BTreeMap<u64, Cell>, String> {
    let doc = Document::parse(xml).map_err(|_| "A sheet in the .xlsx file does not read.".to_string())?;
    let mut cells = BTreeMap::new();
    let Some(data) = kid(doc.root_element(), "sheetData") else { return Ok(cells) };
    let mut next_row = 0u32;
    for row in kids(data, "row") {
        let r = attr(row, "r").and_then(|r| r.parse::<u32>().ok()).map_or(next_row, |r| r.saturating_sub(1));
        next_row = r + 1;
        let mut next_col = 0u32;
        for c in kids(row, "c") {
            let (row_at, col) = attr(c, "r").and_then(parse_cell_name).unwrap_or((r, next_col));
            next_col = col + 1;
            if row_at >= MAX_ROWS || col >= MAX_COLS {
                continue;
            }
            let style = attr(c, "s").and_then(|s| s.parse::<usize>().ok()).and_then(|s| styles.get(s).copied()).unwrap_or_default();
            let v = kid(c, "v").and_then(|v| v.text()).unwrap_or("");
            let formula = kid(c, "f").and_then(|f| f.text()).filter(|f| !f.trim().is_empty());
            let input = match (formula, attr(c, "t").unwrap_or("n")) {
                (Some(f), _) => format!("={f}"),
                (None, "s") => v.parse::<usize>().ok().and_then(|i| shared.get(i)).map(|s| text_input(s)).unwrap_or_default(),
                (None, "inlineStr") => kid(c, "is").map(|n| text_input(&all_text(n))).unwrap_or_default(),
                (None, "str") => text_input(v),
                (None, "b") => if v == "1" { "TRUE".into() } else { "FALSE".into() },
                (None, "e") => v.to_string(),
                (None, _) => match v.parse::<f64>() {
                    Ok(n) if style.2 => date_text(n, style.3),
                    Ok(n) => number_input(n),
                    Err(_) => String::new(),
                },
            };
            if input.is_empty() && !style.0 && !style.1 {
                continue;
            }
            cells.insert(key(row_at, col), Cell { bold: style.0, italic: style.1, ..Cell::text(input) });
        }
    }
    Ok(cells)
}

pub fn import(bytes: &[u8]) -> Result<Vec<Sheet>, String> {
    let files = zip::read(bytes)?;
    let text = |name: &str| files.get(name).map(|b| parse(b)).transpose();
    let workbook = text("xl/workbook.xml")?.ok_or("This is not an Excel workbook (.xlsx).")?;
    let rels_xml = text("xl/_rels/workbook.xml.rels")?.unwrap_or_default();
    let rels: HashMap<String, String> = Document::parse(&rels_xml)
        .map(|d| d.root_element().children().filter_map(|r| Some((attr(r, "Id")?.to_string(), attr(r, "Target")?.to_string()))).collect())
        .unwrap_or_default();
    let shared: Vec<String> = match text("xl/sharedStrings.xml")? {
        Some(xml) => {
            let doc = Document::parse(&xml).map_err(|_| "The shared text of the .xlsx file does not read.".to_string())?;
            kids(doc.root_element(), "si").map(all_text).collect()
        }
        None => Vec::new(),
    };
    let styles = text("xl/styles.xml")?.map(|x| read_styles(&x)).unwrap_or_default();
    let doc = Document::parse(&workbook).map_err(|_| "The .xlsx workbook does not read.".to_string())?;
    let mut out = Vec::new();
    for s in kid(doc.root_element(), "sheets").into_iter().flat_map(|n| kids(n, "sheet")) {
        let name = attr(s, "name").unwrap_or("Sheet").to_string();
        let Some(target) = attr(s, "id").and_then(|id| rels.get(id)) else { continue };
        let path = target.strip_prefix('/').map_or_else(|| format!("xl/{target}"), str::to_string);
        // Chart sheets and missing parts are skipped.
        let Some(xml) = text(&path)? else { continue };
        if !xml.contains("sheetData") {
            continue;
        }
        out.push(Sheet { name, cells: read_sheet(&xml, &shared, &styles)? });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_shared_strings_dates_and_cells_without_addresses() {
        let styles = vec![(false, false, false, false), (true, false, true, false)];
        let xml = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="2"><c t="s"><v>0</v></c><c s="1"><v>46363</v></c><c r="D2"><f>B2+1</f><v>46364</v></c></row><row><c t="s"><v>1</v></c></row></sheetData></worksheet>"#;
        let cells = read_sheet(xml, &["Name".into(), "12".into()], &styles).unwrap();
        assert_eq!(cells[&key(1, 0)].input, "Name");
        assert_eq!(cells[&key(1, 1)].input, "2026-12-07");
        assert!(cells[&key(1, 1)].bold);
        assert_eq!(cells[&key(1, 3)].input, "=B2+1");
        assert_eq!(cells[&key(2, 0)].input, "'12");
    }
}
