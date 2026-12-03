//! The formula engine. The web app (soroi apps/sheets, features/formulas) has the same engine in
//! TypeScript. cases.json is the contract: change both engines and both copies of the file together.

pub mod address;
pub mod evaluate;
pub mod parse;
pub mod refs;
pub mod tokens;
pub mod values;

/// What a person typed in a cell, and whether it is bold.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    pub input: String,
    pub bold: bool,
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::Value as Json;

    use super::Cell;
    use super::address::{key, parse_cell_name};
    use super::evaluate::Evaluator;
    use super::refs::{Axis, Edit, adjust_for_edit, rename_tab_refs, shift_formula};
    use super::values::{Value, display, format_number};

    fn cases() -> Json {
        serde_json::from_str(include_str!("cases.json")).unwrap()
    }

    // serde_json sorts object keys. The expectations are for "Sheet1", so it goes first.
    fn tabs_of(spec: &Json) -> Vec<(String, BTreeMap<u64, Cell>)> {
        let mut tabs: Vec<(String, BTreeMap<u64, Cell>)> = spec
            .as_object()
            .unwrap()
            .iter()
            .map(|(name, cells)| {
                let cells = cells
                    .as_object()
                    .unwrap()
                    .iter()
                    .map(|(addr, input)| {
                        let (row, col) = parse_cell_name(addr).unwrap();
                        (key(row, col), Cell { input: input.as_str().unwrap().to_string(), bold: false })
                    })
                    .collect();
                (name.clone(), cells)
            })
            .collect();
        tabs.sort_by_key(|(name, _)| name != "Sheet1");
        tabs
    }

    #[test]
    fn books_show_the_expected_values() {
        for book in cases()["books"].as_array().unwrap() {
            let tabs = tabs_of(&book["tabs"]);
            let mut ev = Evaluator::new(tabs.iter().map(|(n, c)| (n.as_str(), c)).collect());
            for (addr, want) in book["expect"].as_object().unwrap() {
                let (row, col) = parse_cell_name(addr).unwrap();
                let got = display(&ev.value(0, row, col));
                assert_eq!(got, want.as_str().unwrap(), "{} {addr}", book["name"]);
            }
        }
    }

    #[test]
    fn shifts_references() {
        for c in cases()["shift"].as_array().unwrap() {
            let out = shift_formula(c["input"].as_str().unwrap(), c["rows"].as_i64().unwrap(), c["cols"].as_i64().unwrap());
            assert_eq!(out, c["out"].as_str().unwrap(), "{}", c["input"]);
        }
    }

    #[test]
    fn follows_inserted_and_deleted_lines() {
        for c in cases()["edits"].as_array().unwrap() {
            let axis = if c["axis"] == "row" { Axis::Row } else { Axis::Col };
            let edit = Edit { axis, at: c["at"].as_u64().unwrap() as u32, count: c["count"].as_i64().unwrap() };
            let out = adjust_for_edit(c["input"].as_str().unwrap(), edit, "Sheet1", true);
            assert_eq!(out, c["out"].as_str().unwrap(), "{}", c["input"]);
        }
    }

    #[test]
    fn formats_numbers() {
        for c in cases()["numbers"].as_array().unwrap() {
            assert_eq!(format_number(c[0].as_f64().unwrap()), c[1].as_str().unwrap(), "{}", c[0]);
        }
    }

    #[test]
    fn leaves_other_tabs_alone_and_renames_tabs() {
        let edit = Edit { axis: Axis::Row, at: 0, count: 1 };
        assert_eq!(adjust_for_edit("=A1+Data!A1", edit, "Data", false), "=A1+Data!A2");
        assert_eq!(rename_tab_refs("=Data!A1+data!B2+A1", "Data", "Costs 2027"), "='Costs 2027'!A1+'Costs 2027'!B2+A1");
    }

    #[test]
    fn long_chains_in_row_order_do_not_overflow() {
        let mut cells = BTreeMap::new();
        cells.insert(key(0, 0), Cell { input: "1".into(), bold: false });
        for row in 1..5000 {
            cells.insert(key(row, 0), Cell { input: format!("=A{row}+1"), bold: false });
        }
        let mut ev = Evaluator::new(vec![("Sheet1", &cells)]);
        let values = ev.tab_values(0);
        assert_eq!(values[&key(4999, 0)], Value::Num(5000.0));
    }
}
