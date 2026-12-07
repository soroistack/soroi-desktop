//! Spreadsheet files in and out: Excel (.xlsx), OpenDocument (.ods), CSV and TSV.
//! CSV and TSV hold the shown values of one tab. The other formats hold every tab, formulas, bold
//! and italic. The web app reads and writes the same files.

mod ods;
mod xlsx;
mod zip;

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use crate::formula::Cell;
use crate::formula::values::{Value, literal_value};
use crate::model::{MAX_TABS, Tab, Workbook, unique_name};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Xlsx,
    Ods,
    Csv,
    Tsv,
}

impl Format {
    pub const ALL: [Format; 4] = [Format::Xlsx, Format::Ods, Format::Csv, Format::Tsv];

    pub fn ext(self) -> &'static str {
        match self {
            Format::Xlsx => "xlsx",
            Format::Ods => "ods",
            Format::Csv => "csv",
            Format::Tsv => "tsv",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Format::Xlsx => "Excel (.xlsx)",
            Format::Ods => "OpenDocument (.ods)",
            Format::Csv => "CSV, this tab (.csv)",
            Format::Tsv => "TSV, this tab (.tsv)",
        }
    }

    /// The format of a file name. Unknown endings read as CSV, like a bank export named .txt.
    pub fn of_path(path: &Path) -> Format {
        match path.extension().map(|e| e.to_string_lossy().to_lowercase()).as_deref() {
            Some("xlsx" | "xlsm") => Format::Xlsx,
            Some("ods") => Format::Ods,
            Some("tsv" | "tab") => Format::Tsv,
            _ => Format::Csv,
        }
    }
}

/// One imported tab.
pub struct Sheet {
    pub name: String,
    pub cells: BTreeMap<u64, Cell>,
}

/// Reads a file into a new workbook named `title`.
pub fn import(title: &str, bytes: &[u8], format: Format) -> Result<Workbook, String> {
    let sheets = match format {
        Format::Xlsx => xlsx::import(bytes)?,
        Format::Ods => ods::import(bytes)?,
        Format::Csv | Format::Tsv => {
            let text = String::from_utf8_lossy(bytes);
            let text = text.trim_start_matches('\u{feff}');
            let sep = if format == Format::Tsv { '\t' } else { crate::csv::guess_separator(text) };
            return Ok(Workbook::from_delimited(title, text, sep));
        }
    };
    let mut wb = Workbook::new(title);
    let mut tabs: Vec<Tab> = Vec::new();
    for s in sheets.into_iter().take(MAX_TABS) {
        let taken: Vec<&str> = tabs.iter().map(|t| t.name.as_str()).collect();
        let wanted: String = s.name.trim().chars().take(80).collect();
        let mut tab = Tab::new(&unique_name(if wanted.is_empty() { "Sheet1" } else { &wanted }, &taken));
        tab.cells = s.cells;
        tabs.push(tab);
    }
    if tabs.is_empty() {
        return Err("The file has no sheets.".into());
    }
    wb.tabs = tabs;
    Ok(wb)
}

/// The file bytes of a workbook. CSV and TSV hold only `tab`.
pub fn export(wb: &Workbook, tab: usize, format: Format) -> Vec<u8> {
    match format {
        Format::Xlsx => xlsx::export(wb),
        Format::Ods => ods::export(wb),
        Format::Csv => wb.to_csv(tab).into_bytes(),
        Format::Tsv => wb.to_delimited(tab, '\t').into_bytes(),
    }
}

/// The values of every tab, for the cached results that other apps show before they recalculate.
fn all_values(wb: &Workbook) -> Vec<HashMap<u64, Value>> {
    (0..wb.tabs.len()).map(|t| wb.values(t)).collect()
}

/// Cell text from a file's text value. Text that would read as a number, a formula or TRUE/FALSE gets
/// the leading apostrophe that keeps it text.
fn text_input(s: &str) -> String {
    let plain = !s.starts_with(['=', '\'']) && matches!(literal_value(s), Value::Text(_));
    if plain || s.is_empty() { s.to_string() } else { format!("'{s}") }
}

/// Cell text for a number read from a file. Rust prints the shortest form that reads back the same.
fn number_input(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 { format!("{}", v as i64) } else { format!("{v}") }
}

/// What a cell holds when written to a file: a formula with its cached value, or a plain value.
enum Content<'a> {
    Formula(&'a str, &'a Value),
    Plain(Value),
}

fn content<'a>(cell: &'a Cell, value: Option<&'a Value>) -> Content<'a> {
    static EMPTY: Value = Value::Empty;
    if crate::formula::values::is_formula(&cell.input) {
        Content::Formula(&cell.input[1..], value.unwrap_or(&EMPTY))
    } else {
        Content::Plain(literal_value(&cell.input))
    }
}

fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\n' => out.push_str("&#10;"),
            '\t' => out.push_str("&#9;"),
            c if (c as u32) < 0x20 => {}
            c => out.push(c),
        }
    }
    out
}

/// "2026-12-07" (and " 13:30" with a time part) from a spreadsheet date serial (days since 1899-12-30).
fn date_text(serial: f64, with_time: bool) -> String {
    let days = serial.floor() as i64 - 25_569;
    // Civil date from days since 1970-01-01, after Howard Hinnant.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let date = format!("{y:04}-{m:02}-{d:02}");
    let mins = ((serial - serial.floor()) * 1440.0).round() as i64;
    if with_time && mins > 0 { format!("{date} {:02}:{:02}", mins / 60, mins % 60) } else { date }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::formula::address::key;

    fn book() -> Workbook {
        let mut wb = Workbook::new("Budget");
        wb.tabs[0].name = "Main".into();
        let c = &mut wb.tabs[0].cells;
        c.insert(key(0, 0), Cell { bold: true, ..Cell::text("Item & co") });
        c.insert(key(0, 1), Cell::text("12.5"));
        c.insert(key(1, 0), Cell { italic: true, ..Cell::text("'007") });
        c.insert(key(1, 1), Cell::text("=B1*2+'Other tab'!A1"));
        c.insert(key(2, 0), Cell::text("TRUE"));
        c.insert(key(2, 1), Cell::text("=SUM(B1:B2)"));
        c.insert(key(3, 0), Cell::text("two\nlines"));
        let mut other = Tab::new("Other tab");
        other.cells.insert(key(0, 0), Cell::text("3"));
        wb.tabs.push(other);
        wb
    }

    fn inputs(wb: &Workbook, tab: usize) -> Vec<(u64, String, bool, bool)> {
        wb.tabs[tab].cells.iter().map(|(k, c)| (*k, c.input.clone(), c.bold, c.italic)).collect()
    }

    #[test]
    fn xlsx_and_ods_keep_tabs_formulas_and_styles() {
        let wb = book();
        for f in [Format::Xlsx, Format::Ods] {
            let back = import("Budget", &export(&wb, 0, f), f).unwrap();
            assert_eq!(back.tabs.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Main", "Other tab"], "{f:?}");
            assert_eq!(inputs(&back, 0), inputs(&wb, 0), "{f:?}");
            assert_eq!(inputs(&back, 1), inputs(&wb, 1), "{f:?}");
        }
    }

    #[test]
    fn csv_and_tsv_hold_shown_values() {
        let wb = book();
        let tsv = String::from_utf8(export(&wb, 0, Format::Tsv)).unwrap();
        assert!(tsv.starts_with("Item & co\t12.5\n007\t28\nTRUE\t40.5\n"), "{tsv}");
        let back = import("x", tsv.as_bytes(), Format::Tsv).unwrap();
        assert_eq!(back.tabs[0].cells[&key(1, 1)].input, "28");
    }

    #[test]
    fn reads_dates_and_keeps_number_like_text() {
        assert_eq!(date_text(46_363.0, false), "2026-12-07");
        assert_eq!(date_text(46_363.562_5, true), "2026-12-07 13:30");
        assert_eq!(text_input("007"), "'007");
        assert_eq!(text_input("=x"), "'=x");
        assert_eq!(text_input("hello"), "hello");
        assert_eq!(number_input(3.0), "3");
        assert_eq!(number_input(0.1), "0.1");
        assert_eq!(Format::of_path(Path::new("a.XLSX")), Format::Xlsx);
        assert_eq!(Format::of_path(Path::new("bank.txt")), Format::Csv);
    }
}
