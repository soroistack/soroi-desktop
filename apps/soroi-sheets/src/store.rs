//! Workbooks on this computer: one JSON file each in ~/.local/share/soroi-sheets/books.
//! `deleted` lists synced workbooks deleted here, so the next sync deletes them on the server too.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::formula::Cell;
use crate::formula::format::{Align, Fill, NumberFormat};
use crate::formula::address::{MAX_COLS, MAX_ROWS, key, key_col, key_row};
use crate::model::{SyncState, Tab, Workbook};

pub fn default_dir() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("soroi-sheets"))
}

pub fn encode(wb: &Workbook) -> Value {
    json!({
        "id": wb.id,
        "title": wb.title,
        "updated": wb.updated,
        "base": wb.sync.base,
        "dirty": wb.sync.dirty,
        "shareId": wb.share_id,
        "tabs": wb.tabs.iter().map(|t| json!({
            "id": t.id,
            "name": t.name,
            "colWidths": t.col_widths.iter().map(|(c, w)| (c.to_string(), json!(w))).collect::<serde_json::Map<_, _>>(),
            "cells": t.cells.iter().map(|(&k, c)| {
                let mut a = json!([key_row(k), key_col(k), c.input, c.bold]);
                if c.italic || c.align.is_some() || c.number_format.is_some() || c.fill.is_some() {
                    a.as_array_mut().into_iter().for_each(|a| a.push(format_json(c)));
                }
                a
            }).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    })
}

fn str_of(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

pub fn decode(v: &Value) -> Option<Workbook> {
    let id = str_of(v, "id");
    if id.is_empty() {
        return None;
    }
    let tabs: Vec<Tab> = v["tabs"]
        .as_array()?
        .iter()
        .map(|t| Tab {
            id: str_of(t, "id"),
            name: str_of(t, "name"),
            col_widths: t["colWidths"]
                .as_object()
                .map(|m| m.iter().filter_map(|(c, w)| Some((c.parse().ok()?, w.as_f64()? as f32))).collect())
                .unwrap_or_default(),
            cells: cells_of(&t["cells"]),
        })
        .collect();
    if tabs.is_empty() {
        return None;
    }
    Some(Workbook {
        id,
        title: str_of(v, "title"),
        tabs,
        updated: v["updated"].as_u64().unwrap_or(0),
        rev: 0,
        sync: SyncState { base: v["base"].as_str().map(str::to_string), dirty: v["dirty"].as_bool().unwrap_or(true) },
        share_id: v["shareId"].as_str().map(str::to_string),
    })
}

/// The format fields beside bold, named as in the web app's API.
pub fn format_json(c: &Cell) -> Value {
    json!({
        "italic": c.italic,
        "align": c.align.map(Align::key),
        "numberFormat": c.number_format.map(NumberFormat::key),
        "fill": c.fill.map(Fill::key),
    })
}

fn read_format(v: &Value, cell: &mut Cell) {
    cell.italic = v["italic"].as_bool().unwrap_or(false);
    cell.align = v["align"].as_str().and_then(Align::from_key);
    cell.number_format = v["numberFormat"].as_str().and_then(NumberFormat::from_key);
    cell.fill = v["fill"].as_str().and_then(Fill::from_key);
}

/// Cells as `[row, col, input, bold, format?]` arrays, or the server's `{ row, col, input, bold, … }` objects.
pub fn cells_of(v: &Value) -> BTreeMap<u64, Cell> {
    let mut out = BTreeMap::new();
    for c in v.as_array().map(Vec::as_slice).unwrap_or_default() {
        let (row, col, input, bold, format) = if c.is_array() {
            (c[0].as_u64(), c[1].as_u64(), c[2].as_str(), c[3].as_bool(), &c[4])
        } else {
            (c["row"].as_u64(), c["col"].as_u64(), c["input"].as_str(), c["bold"].as_bool(), c)
        };
        let (Some(row), Some(col)) = (row, col) else { continue };
        if row >= u64::from(MAX_ROWS) || col >= u64::from(MAX_COLS) {
            continue;
        }
        let mut cell = Cell { bold: bold.unwrap_or(false), ..Cell::text(input.unwrap_or("")) };
        read_format(format, &mut cell);
        if !cell.is_empty() {
            out.insert(key(row as u32, col as u32), cell);
        }
    }
    out
}

/// Where workbooks live. Demo mode has no folder and keeps everything in memory.
pub struct Store {
    dir: Option<PathBuf>,
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, path)
}

impl Store {
    pub fn new(dir: Option<PathBuf>) -> Store {
        Store { dir }
    }

    fn books(&self) -> Option<PathBuf> {
        Some(self.dir.as_ref()?.join("books"))
    }

    /// Every workbook, the last changed first. Files that do not read are skipped and kept.
    pub fn load_all(&self) -> Vec<Workbook> {
        let Some(dir) = self.books() else { return Vec::new() };
        let Ok(entries) = std::fs::read_dir(&dir) else { return Vec::new() };
        let mut out: Vec<Workbook> = entries
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
            .filter_map(|e| {
                let text = std::fs::read_to_string(e.path()).ok()?;
                let wb = decode(&serde_json::from_str(&text).ok()?);
                if wb.is_none() {
                    eprintln!("soroi-sheets: cannot read {}", e.path().display());
                }
                wb
            })
            .collect();
        out.sort_by_key(|b| std::cmp::Reverse(b.updated));
        out
    }

    /// The workbook's file. None in demo mode, which keeps nothing on disk.
    pub fn path_of(&self, id: &str) -> Option<PathBuf> {
        Some(self.books()?.join(format!("{id}.json")))
    }

    pub fn save(&self, wb: &Workbook) -> Result<(), String> {
        let Some(path) = self.path_of(&wb.id) else { return Ok(()) };
        write_atomic(&path, encode(wb).to_string().as_bytes()).map_err(|e| {
            soroi_desktop_report::capture(&e);
            format!("Cannot save {}: {e}", path.display())
        })
    }

    /// Removes the file. A synced workbook is remembered, so sync deletes it on the server.
    pub fn remove(&self, wb: &Workbook) {
        let Some(path) = self.path_of(&wb.id) else { return };
        let _ = std::fs::remove_file(path);
        if wb.sync.base.is_some() {
            let mut ids = self.deleted();
            ids.push(wb.id.clone());
            self.set_deleted(&ids);
        }
    }

    pub fn deleted(&self) -> Vec<String> {
        let Some(dir) = &self.dir else { return Vec::new() };
        std::fs::read_to_string(dir.join("deleted"))
            .unwrap_or_default()
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect()
    }

    pub fn set_deleted(&self, ids: &[String]) {
        let Some(dir) = &self.dir else { return };
        let mut text = ids.join("\n");
        text.push('\n');
        if let Err(e) = write_atomic(&dir.join("deleted"), text.as_bytes()) {
            eprintln!("soroi-sheets: cannot save the deleted list: {e}");
            soroi_desktop_report::capture(&e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Change;

    #[test]
    fn saves_loads_and_remembers_synced_deletes() {
        let dir = std::env::temp_dir().join(format!("soroi-sheets-test-{}", crate::model::random_u64()));
        let store = Store::new(Some(dir.clone()));
        let mut wb = Workbook::new("Budget");
        let styled = Cell {
            italic: true,
            align: Some(Align::Center),
            number_format: Some(NumberFormat::Euro),
            fill: Some(Fill::Green),
            ..Cell::text("")
        };
        wb.set_cells(0, &[
            Change { row: 2, col: 3, cell: Cell { bold: true, ..Cell::text("=1+1") } },
            Change { row: 4, col: 0, cell: styled },
        ]);
        wb.set_width(0, 3, 150.0);
        wb.sync.base = Some("2026-12-03T10:00:00.000Z".into());
        wb.share_id = Some("abcdefghijkl".into());
        store.save(&wb).unwrap();
        let loaded = store.load_all();
        // The revision counts changes of one run only.
        wb.rev = 0;
        assert_eq!(loaded, vec![wb.clone()]);
        store.remove(&wb);
        assert!(store.load_all().is_empty());
        assert_eq!(store.deleted(), vec![wb.id.clone()]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn reads_server_cells_with_formats_and_drops_empty_ones() {
        let cells = cells_of(&json!([
            { "row": 0, "col": 0, "input": "5", "bold": false, "italic": false, "align": "right", "numberFormat": "percent", "fill": null },
            { "row": 1, "col": 0, "input": "", "bold": false, "italic": false, "align": null, "numberFormat": null, "fill": null },
            { "row": 2, "col": 0, "input": "", "bold": false, "italic": false, "align": null, "numberFormat": null, "fill": "red" },
        ]));
        assert_eq!(cells.len(), 2);
        assert_eq!(cells[&key(0, 0)].number_format, Some(NumberFormat::Percent));
        assert_eq!(cells[&key(0, 0)].align, Some(Align::Right));
        assert_eq!(cells[&key(2, 0)].fill, Some(Fill::Red));
    }
}
