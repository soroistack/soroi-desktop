//! Made-up workbooks for `--demo` and screenshots. The same data as the web app's seed.

use crate::formula::Cell;
use crate::formula::format::{Align, Fill, NumberFormat};
use crate::formula::address::{key, parse_cell_name};
use crate::model::{SyncState, Tab, Workbook, now_ms};

fn tab(name: &str, widths: &[(u32, f32)], bold: &[&str], rows: &[&[&str]]) -> Tab {
    let mut t = Tab::new(name);
    t.col_widths = widths.iter().copied().collect();
    for (r, row) in rows.iter().enumerate() {
        for (c, input) in row.iter().enumerate() {
            if !input.is_empty() {
                t.cells.insert(key(r as u32, c as u32), Cell::text((*input).to_string()));
            }
        }
    }
    for name in bold {
        if let Some((r, c)) = parse_cell_name(name) {
            t.cells.entry(key(r, c)).or_default().bold = true;
        }
    }
    t
}

/// Changes the look of every cell in a range like "B2:E8", empty ones too.
fn style(t: &mut Tab, range: &str, change: impl Fn(&mut Cell)) {
    let (a, b) = range.split_once(':').unwrap_or((range, range));
    let (Some(a), Some(b)) = (parse_cell_name(a), parse_cell_name(b)) else { return };
    for r in a.0..=b.0 {
        for c in a.1..=b.1 {
            change(t.cells.entry(key(r, c)).or_default());
        }
    }
}

fn book(title: &str, tabs: Vec<Tab>, minutes_ago: u64) -> Workbook {
    let mut wb = Workbook::new(title);
    wb.tabs = tabs;
    wb.updated = now_ms() - minutes_ago * 60_000;
    wb.sync = SyncState { base: Some("2026-12-03T10:00:00.000Z".into()), dirty: false };
    wb
}

pub fn books() -> Vec<Workbook> {
    let mut budget = tab(
        "Budget",
        &[(0, 180.0), (4, 120.0)],
        &["A1", "B1", "C1", "D1", "E1", "A10", "B10", "C10", "D10", "E10"],
        &[
            &["Item", "Q1", "Q2", "Q3", "Year"],
            &["Office rent", "4500", "4500", "4500", "=SUM(B2:D2)"],
            &["Servers", "620", "640", "700", "=SUM(B3:D3)"],
            &["Laptops", "3200", "", "1600", "=SUM(B4:D4)"],
            &["Team offsite", "", "2400", "", "=SUM(B5:D5)"],
            &["Software", "=Prices!B2*6", "=Prices!B2*6", "=Prices!B2*7", "=SUM(B6:D6)"],
            &["Coffee", "180", "180", "195", "=SUM(B7:D7)"],
            &["Training", "900", "", "1200", "=SUM(B8:D8)"],
            &[],
            &["Total", "=SUM(B2:B8)", "=SUM(C2:C8)", "=SUM(D2:D8)", "=SUM(E2:E8)"],
            &["Change", "", "=ROUND((C10-B10)/B10*100,1)&\"%\"", "=ROUND((D10-C10)/C10*100,1)&\"%\"", ""],
            &["Over 10 000?", "=IF(B10>10000,\"yes\",\"no\")", "=IF(C10>10000,\"yes\",\"no\")", "=IF(D10>10000,\"yes\",\"no\")"],
        ],
    );
    style(&mut budget, "A1:E1", |c| c.fill = Some(Fill::Gray));
    style(&mut budget, "B1:E1", |c| c.align = Some(Align::Right));
    style(&mut budget, "B2:E10", |c| c.number_format = Some(NumberFormat::Euro));
    style(&mut budget, "A10:E10", |c| c.fill = Some(Fill::Yellow));
    style(&mut budget, "A11:D11", |c| c.italic = true);
    let prices = tab(
        "Prices",
        &[(0, 160.0)],
        &["A1", "B1"],
        &[&["Licence", "Per month"], &["Design tools", "54"], &["Average", "=AVERAGE(B2:B2)"]],
    );
    let costs = tab(
        "Costs",
        &[(0, 140.0), (1, 90.0), (2, 90.0)],
        &["A1", "B1", "C1", "E1", "F1"],
        &[
            &["What", "Who paid", "Amount", "", "Person", "Paid"],
            &["Train tickets", "Mari", "42", "", "Mari", "=SUMIF(B2:B7,E2,C2:C7)"],
            &["Hotel", "Jaan", "236", "", "Jaan", "=SUMIF(B2:B7,E3,C2:C7)"],
            &["Dinner", "Liis", "88.40", "", "Liis", "=SUMIF(B2:B7,E4,C2:C7)"],
            &["Museum", "Mari", "36", "", "Each", "=ROUND(SUM(C2:C7)/3,2)"],
            &["Lunch", "Jaan", "51.20", "", "Rows", "=COUNTA(A2:A7)"],
            &["Taxi", "Liis", "18"],
        ],
    );
    let mut sales = tab("Bank export", &[(0, 110.0), (1, 220.0)], &["A1", "B1", "C1"], &[&["Date", "Description", "Amount"]]);
    let lines = [
        ("2026-11-02", "Hosting", "-49.00"),
        ("2026-11-04", "Client: Kask OU", "1200.00"),
        ("2026-11-11", "Office snacks", "-23.40"),
        ("2026-11-18", "Client: Rand AS", "860.00"),
        ("2026-11-25", "Train to Tartu", "-42.00"),
    ];
    for (i, (d, what, sum)) in lines.iter().enumerate() {
        let r = i as u32 + 1;
        for (c, v) in [d, what, sum].iter().enumerate() {
            sales.cells.insert(key(r, c as u32), Cell::text((*v).to_string()));
        }
    }
    let mut local = book("Bank export November", vec![sales], 60 * 26);
    local.sync = SyncState::default();
    vec![book("Team budget 2027", vec![budget, prices], 4), book("Trip to Tartu", vec![costs], 95), local]
}
