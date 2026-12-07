//! A workbook on this computer: tabs with sparse cells, and the edits the app makes to them.

use std::collections::BTreeMap;

use crate::formula::Cell;
use crate::formula::address::{MAX_COLS, MAX_ROWS, key, key_col, key_row};
use crate::formula::evaluate::Evaluator;
use crate::formula::refs::{Axis, Edit, adjust_for_edit, rename_tab_refs};
use crate::formula::values::Value;

pub const DEFAULT_TITLE: &str = "Untitled sheet";
pub const MAX_TABS: usize = 50;
pub const DEFAULT_COL_W: f32 = 100.0;
pub const MIN_COL_W: f32 = 24.0;
pub const MAX_COL_W: f32 = 1200.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub id: String,
    pub name: String,
    pub col_widths: BTreeMap<u32, f32>,
    pub cells: BTreeMap<u64, Cell>,
}

impl Tab {
    pub fn new(name: &str) -> Tab {
        Tab { id: new_id(), name: name.to_string(), col_widths: BTreeMap::new(), cells: BTreeMap::new() }
    }

    #[cfg(test)]
    pub fn width(&self, col: u32) -> f32 {
        self.col_widths.get(&col).copied().unwrap_or(DEFAULT_COL_W)
    }

    pub fn cell(&self, row: u32, col: u32) -> Option<&Cell> {
        self.cells.get(&key(row, col))
    }

    /// The last filled row and column, or (0, 0).
    pub fn extent(&self) -> (u32, u32) {
        let row = self.cells.keys().next_back().map_or(0, |&k| key_row(k));
        let col = self.cells.keys().map(|&k| key_col(k)).max().unwrap_or(0);
        (row, col)
    }
}

/// Sync state with the Soroi web app. A workbook never synced has no base.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SyncState {
    /// The server's `updatedAt` at the last sync.
    pub base: Option<String>,
    /// Changed here since the last sync.
    pub dirty: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Workbook {
    pub id: String,
    pub title: String,
    pub tabs: Vec<Tab>,
    /// Milliseconds since the epoch of the last change here.
    pub updated: u64,
    /// Counts changes in this run of the app. Sync uses it to see edits made while it ran.
    pub rev: u64,
    pub sync: SyncState,
    /// The id of the public read-only link on the server, as last seen here.
    pub share_id: Option<String>,
}

/// One cell change: where, and the cell after it. An empty input without a format removes the cell.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub row: u32,
    pub col: u32,
    pub cell: Cell,
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// Milliseconds since 1970 of a UTC time like `2026-12-06T19:09:34.195Z`.
pub fn ms_of_iso(s: &str) -> Option<u64> {
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (n(0..4)?, n(5..7)?, n(8..10)?);
    let (hh, mm, ss) = (n(11..13)?, n(14..16)?, n(17..19)?);
    let ms = s.get(19..).and_then(|r| r.strip_prefix('.')).map_or(0, |r| r.chars().take_while(char::is_ascii_digit).collect::<String>().get(..3).and_then(|v| v.parse().ok()).unwrap_or(0));
    // Days from civil date, Howard Hinnant's algorithm.
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(((days * 24 + hh) * 60 + mm) * 60 + ss).ok().map(|t| t * 1000 + ms)
}

pub fn random_u64() -> u64 {
    use std::io::Read;
    let mut buf = [0u8; 8];
    if std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut buf)).is_ok() {
        return u64::from_le_bytes(buf);
    }
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
    h.finish()
}

/// A random UUID v4. The web app keeps the same ids, so a synced sheet has one id everywhere.
pub fn new_id() -> String {
    let (a, b) = (random_u64(), random_u64());
    let hi = (a & 0xffff_ffff_ffff_0fff) | 0x4000;
    let lo = (b & 0x3fff_ffff_ffff_ffff) | 0x8000_0000_0000_0000;
    format!(
        "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
        hi >> 32,
        (hi >> 16) & 0xffff,
        hi & 0xffff,
        lo >> 48,
        lo & 0xffff_ffff_ffff
    )
}

pub fn unique_name(wanted: &str, taken: &[&str]) -> String {
    let lower: Vec<String> = taken.iter().map(|n| n.to_lowercase()).collect();
    if !lower.contains(&wanted.to_lowercase()) {
        return wanted.to_string();
    }
    (2..).map(|n| format!("{wanted} {n}")).find(|name| !lower.contains(&name.to_lowercase())).unwrap_or_default()
}

impl Workbook {
    pub fn new(title: &str) -> Workbook {
        Workbook {
            id: new_id(),
            title: title.to_string(),
            tabs: vec![Tab::new("Sheet1")],
            updated: now_ms(),
            rev: 0,
            sync: SyncState::default(),
            share_id: None,
        }
    }

    fn touch(&mut self) {
        self.updated = now_ms();
        self.rev += 1;
        self.sync.dirty = true;
    }

    pub fn tab_index(&self, id: &str) -> Option<usize> {
        self.tabs.iter().position(|t| t.id == id)
    }

    /// The shown values of one tab.
    pub fn values(&self, tab: usize) -> std::collections::HashMap<u64, Value> {
        let mut ev = Evaluator::new(self.tabs.iter().map(|t| (t.name.as_str(), &t.cells)).collect());
        ev.tab_values(tab)
    }

    pub fn rename(&mut self, title: &str) {
        let title = title.trim();
        let title = if title.is_empty() { DEFAULT_TITLE } else { title };
        if self.title != title {
            self.title = title.chars().take(200).collect();
            self.touch();
        }
    }

    /// Writes cells and returns the changes that undo them.
    pub fn set_cells(&mut self, tab: usize, changes: &[Change]) -> Vec<Change> {
        let mut undo = Vec::with_capacity(changes.len());
        let cells = &mut self.tabs[tab].cells;
        for ch in changes {
            let k = key(ch.row, ch.col);
            let before = cells.get(&k).cloned().unwrap_or_default();
            if before == ch.cell {
                continue;
            }
            undo.push(Change { row: ch.row, col: ch.col, cell: before });
            if ch.cell.is_empty() {
                cells.remove(&k);
            } else {
                cells.insert(k, ch.cell.clone());
            }
        }
        if !undo.is_empty() {
            undo.reverse();
            self.touch();
        }
        undo
    }

    pub fn set_width(&mut self, tab: usize, col: u32, width: f32) {
        let width = width.clamp(MIN_COL_W, MAX_COL_W).round();
        let widths = &mut self.tabs[tab].col_widths;
        if (width - DEFAULT_COL_W).abs() < 0.5 {
            widths.remove(&col);
        } else {
            widths.insert(col, width);
        }
        self.touch();
    }

    /// Inserts (count > 0) or deletes (count < 0) rows or columns at `at` of a tab. Formulas in every
    /// tab follow, so they keep pointing at the same cells.
    pub fn edit_lines(&mut self, tab: usize, axis: Axis, at: u32, count: i64) {
        let limit = i64::from(if axis == Axis::Row { MAX_ROWS } else { MAX_COLS });
        let index = |k: u64| i64::from(if axis == Axis::Row { key_row(k) } else { key_col(k) });
        let at_i = i64::from(at);
        let moved: BTreeMap<u64, Cell> = std::mem::take(&mut self.tabs[tab].cells)
            .into_iter()
            .filter_map(|(k, c)| {
                let i = index(k);
                let next = if i < at_i {
                    i
                } else if count > 0 {
                    i + count
                } else if i < at_i - count {
                    return None;
                } else {
                    i + count
                };
                if next >= limit {
                    return None;
                }
                let (r, col) = (key_row(k), key_col(k));
                let nk = if axis == Axis::Row { key(next as u32, col) } else { key(r, next as u32) };
                Some((nk, c))
            })
            .collect();
        self.tabs[tab].cells = moved;
        if axis == Axis::Col {
            let widths = std::mem::take(&mut self.tabs[tab].col_widths);
            self.tabs[tab].col_widths = widths
                .into_iter()
                .filter_map(|(c, w)| {
                    let i = i64::from(c);
                    let next = if i < at_i {
                        i
                    } else if count < 0 && i < at_i - count {
                        return None;
                    } else {
                        i + count
                    };
                    (next < limit).then_some((next as u32, w))
                })
                .collect();
        }
        let edit = Edit { axis, at, count };
        let name = self.tabs[tab].name.clone();
        for (i, t) in self.tabs.iter_mut().enumerate() {
            for c in t.cells.values_mut() {
                if c.input.starts_with('=') {
                    c.input = adjust_for_edit(&c.input, edit, &name, i == tab);
                }
            }
        }
        self.touch();
    }

    pub fn add_tab(&mut self) -> Option<usize> {
        if self.tabs.len() >= MAX_TABS {
            return None;
        }
        let taken: Vec<&str> = self.tabs.iter().map(|t| t.name.as_str()).collect();
        let name = unique_name(&format!("Sheet{}", self.tabs.len() + 1), &taken);
        self.tabs.push(Tab::new(&name));
        self.touch();
        Some(self.tabs.len() - 1)
    }

    /// Renames a tab and every formula that names it. Returns the name it got, or an error to show.
    pub fn rename_tab(&mut self, tab: usize, wanted: &str) -> Result<String, String> {
        let name: String = wanted.trim().chars().take(80).collect();
        if name.is_empty() {
            return Err("Give the tab a name.".into());
        }
        let old = self.tabs[tab].name.clone();
        if old == name {
            return Ok(name);
        }
        let taken = self
            .tabs
            .iter()
            .enumerate()
            .any(|(i, t)| i != tab && t.name.to_lowercase() == name.to_lowercase());
        if taken {
            return Err("Another tab has this name.".into());
        }
        for t in &mut self.tabs {
            for c in t.cells.values_mut() {
                if c.input.starts_with('=') {
                    c.input = rename_tab_refs(&c.input, &old, &name);
                }
            }
        }
        self.tabs[tab].name = name.clone();
        self.touch();
        Ok(name)
    }

    /// Keeps the last tab: a workbook always has one.
    pub fn delete_tab(&mut self, tab: usize) -> bool {
        if self.tabs.len() <= 1 {
            return false;
        }
        self.tabs.remove(tab);
        self.touch();
        true
    }

    pub fn move_tab(&mut self, from: usize, to: usize) {
        let to = to.min(self.tabs.len() - 1);
        if from == to {
            return;
        }
        let t = self.tabs.remove(from);
        self.tabs.insert(to, t);
        self.touch();
    }

    /// A new workbook from CSV text, as one tab named after the file. Empty fields make no cells.
    pub fn from_delimited(name: &str, text: &str, sep: char) -> Workbook {
        let rows = crate::csv::parse(text, sep);
        let mut wb = Workbook::new(name);
        let tab = &mut wb.tabs[0];
        tab.name = name.chars().take(80).collect();
        for (r, row) in rows.iter().enumerate().take(MAX_ROWS as usize) {
            for (c, field) in row.iter().enumerate().take(MAX_COLS as usize) {
                if !field.is_empty() {
                    tab.cells.insert(key(r as u32, c as u32), Cell::text(field.clone()));
                }
            }
        }
        wb
    }

    /// The shown values of a tab as CSV.
    pub fn to_csv(&self, tab: usize) -> String {
        self.to_delimited(tab, ',')
    }

    /// The shown values of a tab with `sep` between fields.
    pub fn to_delimited(&self, tab: usize, sep: char) -> String {
        let values = self.values(tab);
        let (rows, cols) = self.tabs[tab].extent();
        let grid: Vec<Vec<String>> = (0..=rows)
            .map(|r| {
                (0..=cols)
                    .map(|c| values.get(&key(r, c)).map(crate::formula::values::display).unwrap_or_default())
                    .collect()
            })
            .collect();
        if self.tabs[tab].cells.is_empty() { String::new() } else { crate::csv::write(&grid, sep) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(wb: &mut Workbook, tab: usize, row: u32, col: u32, input: &str) {
        wb.set_cells(tab, &[Change { row, col, cell: Cell::text(input) }]);
    }

    fn input(wb: &Workbook, tab: usize, row: u32, col: u32) -> String {
        wb.tabs[tab].cell(row, col).map(|c| c.input.clone()).unwrap_or_default()
    }

    #[test]
    fn ids_are_uuid_v4() {
        let id = new_id();
        assert_eq!(id.len(), 36);
        assert_eq!(&id[14..15], "4");
        assert!(matches!(&id[19..20], "8" | "9" | "a" | "b"));
    }

    #[test]
    fn undo_restores_cells() {
        let mut wb = Workbook::new("t");
        put(&mut wb, 0, 0, 0, "1");
        let undo = wb.set_cells(0, &[Change { row: 0, col: 0, cell: Cell { bold: true, ..Cell::text("2") } }]);
        wb.set_cells(0, &undo);
        assert_eq!(wb.tabs[0].cell(0, 0), Some(&Cell::text("1")));
    }

    #[test]
    fn rows_move_cells_and_formulas_in_every_tab() {
        let mut wb = Workbook::new("t");
        let other = wb.add_tab().unwrap();
        put(&mut wb, 0, 0, 0, "1");
        put(&mut wb, 0, 1, 0, "2");
        put(&mut wb, 0, 2, 0, "=SUM(A1:A2)");
        put(&mut wb, other, 0, 0, "=Sheet1!A3*2");
        wb.edit_lines(0, Axis::Row, 1, 1);
        assert_eq!(input(&wb, 0, 3, 0), "=SUM(A1:A3)");
        assert_eq!(input(&wb, other, 0, 0), "=Sheet1!A4*2");
        wb.edit_lines(0, Axis::Row, 0, -1);
        assert_eq!(input(&wb, 0, 2, 0), "=SUM(A1:A2)");
        assert_eq!(input(&wb, other, 0, 0), "=Sheet1!A3*2");
        assert_eq!(crate::formula::values::display(&wb.values(other)[&key(0, 0)]), "4");
    }

    #[test]
    fn columns_move_widths() {
        let mut wb = Workbook::new("t");
        wb.set_width(0, 1, 180.0);
        wb.edit_lines(0, Axis::Col, 0, 2);
        assert_eq!(wb.tabs[0].width(3), 180.0);
        wb.edit_lines(0, Axis::Col, 3, -1);
        assert_eq!(wb.tabs[0].col_widths.len(), 0);
    }

    #[test]
    fn tab_rename_rewrites_formulas_and_refuses_duplicates() {
        let mut wb = Workbook::new("t");
        let other = wb.add_tab().unwrap();
        put(&mut wb, 0, 0, 0, "=Sheet2!A1");
        assert_eq!(wb.rename_tab(other, "Extra costs"), Ok("Extra costs".into()));
        assert_eq!(input(&wb, 0, 0, 0), "='Extra costs'!A1");
        assert!(wb.rename_tab(0, "extra COSTS").is_err());
        assert!(wb.delete_tab(1));
        assert!(!wb.delete_tab(0));
    }

    #[test]
    fn csv_in_and_out() {
        let wb = Workbook::from_delimited("bank", "Date;Sum\n2026-12-01;12,5\n;=1+1\n", ';');
        assert_eq!(wb.tabs[0].name, "bank");
        assert_eq!(input(&wb, 0, 1, 1), "12,5");
        assert_eq!(wb.tabs[0].cell(2, 0), None);
        assert_eq!(wb.to_csv(0), "Date,Sum\n2026-12-01,\"12,5\"\n,2");
    }

    #[test]
    fn reads_server_times() {
        assert_eq!(ms_of_iso("1970-01-01T00:00:00.000Z"), Some(0));
        assert_eq!(ms_of_iso("2026-12-06T19:09:34.195Z"), Some(1_796_584_174_195));
        assert_eq!(ms_of_iso("2024-02-29T00:00:01Z"), Some(1_709_164_801_000));
        assert_eq!(ms_of_iso("soon"), None);
    }
}
