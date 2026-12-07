//! Rewrites the references of formulas: copy and paste, inserted or deleted rows and columns, renamed tabs.

use super::address::{MAX_COLS, MAX_ROWS, col_name};
use super::tokens::{Kind, RefPoint, RefTok, tokenize};
use super::values::is_formula;

pub fn point_text(p: &RefPoint) -> String {
    let col = format!("{}{}", if p.col_abs { "$" } else { "" }, col_name(p.col));
    match p.row {
        None => col,
        Some(row) => format!("{col}{}{}", if p.row_abs { "$" } else { "" }, row + 1),
    }
}

fn plain_name(sheet: &str) -> bool {
    let mut chars = sheet.chars();
    let ident = chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.');
    // A name like "AB12" reads as a cell, so it needs quotes.
    let letters = sheet.chars().take_while(char::is_ascii_alphabetic).count();
    let looks_like_cell = (1..=3).contains(&letters)
        && sheet.len() > letters
        && sheet[letters..].bytes().all(|b| b.is_ascii_digit());
    ident && !looks_like_cell
}

pub fn sheet_prefix(sheet: &str) -> String {
    if plain_name(sheet) { format!("{sheet}!") } else { format!("'{}'!", sheet.replace('\'', "''")) }
}

fn ref_text(r: &RefTok) -> String {
    let prefix = r.sheet.as_deref().map(sheet_prefix).unwrap_or_default();
    let end = r.end.map(|e| format!(":{}", point_text(&e))).unwrap_or_default();
    format!("{prefix}{}{end}", point_text(&r.start))
}

/// Rewrites every reference of a formula and keeps the rest of its text. None from `map` writes #REF!.
pub fn map_refs(input: &str, mut map: impl FnMut(&RefTok) -> Option<RefTok>) -> String {
    if !is_formula(input) {
        return input.to_string();
    }
    let source: Vec<char> = input[1..].chars().collect();
    let Ok(tokens) = tokenize(&input[1..]) else { return input.to_string() };
    let mut out = String::from("=");
    let mut at = 0;
    for t in tokens {
        let Kind::Ref(r) = &t.kind else { continue };
        out.extend(&source[at..t.from]);
        match map(r) {
            Some(next) => out.push_str(&ref_text(&next)),
            None => out.push_str("#REF!"),
        }
        at = t.to;
    }
    out.extend(&source[at..]);
    out
}

fn point(p: &RefPoint, row: Option<i64>, col: i64) -> Option<RefPoint> {
    let col_ok = (0..i64::from(MAX_COLS)).contains(&col);
    let row_ok = row.is_none_or(|r| (0..i64::from(MAX_ROWS)).contains(&r));
    (col_ok && row_ok).then(|| RefPoint { row: row.map(|r| r as u32), col: col as u32, ..*p })
}

/// The formula as it reads after a copy that moves it by rows and columns. $ parts stay.
pub fn shift_formula(input: &str, rows: i64, cols: i64) -> String {
    if rows == 0 && cols == 0 {
        return input.to_string();
    }
    let mv = |p: &RefPoint| {
        let row = p.row.map(|r| if p.row_abs { i64::from(r) } else { i64::from(r) + rows });
        let col = if p.col_abs { i64::from(p.col) } else { i64::from(p.col) + cols };
        point(p, row, col)
    };
    map_refs(input, |r| {
        let start = mv(&r.start)?;
        let end = match &r.end {
            Some(e) => Some(mv(e)?),
            None => None,
        };
        Some(RefTok { sheet: r.sheet.clone(), start, end })
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Row,
    Col,
}

/// Rows or columns inserted (count > 0) or deleted (count < 0) at `at`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edit {
    pub axis: Axis,
    pub at: u32,
    pub count: i64,
}

/// The formula after `edit` in tab `tab_name`. `own_tab` says whether the formula lives in that tab,
/// so its plain references count too.
pub fn adjust_for_edit(input: &str, edit: Edit, tab_name: &str, own_tab: bool) -> String {
    let wanted = tab_name.to_lowercase();
    let index = |p: &RefPoint| match edit.axis {
        Axis::Row => p.row,
        Axis::Col => Some(p.col),
    };
    let with = |p: &RefPoint, v: i64| match edit.axis {
        Axis::Row => RefPoint { row: Some(v as u32), ..*p },
        Axis::Col => RefPoint { col: v as u32, ..*p },
    };
    map_refs(input, |r| {
        let touched = match &r.sheet {
            None => own_tab,
            Some(s) => s.to_lowercase() == wanted,
        };
        if !touched {
            return Some(r.clone());
        }
        let start = index(&r.start);
        let end = r.end.as_ref().map_or(start, index);
        // Whole columns have no row to move.
        let (Some(start), Some(end)) = (start, end) else { return Some(r.clone()) };
        let (start, end) = (i64::from(start), i64::from(end));
        let (lo, hi) = (start.min(end), start.max(end));
        let at = i64::from(edit.at);
        let (new_lo, new_hi);
        if edit.count > 0 {
            new_lo = if lo >= at { lo + edit.count } else { lo };
            new_hi = if hi >= at { hi + edit.count } else { hi };
        } else {
            let gone = -edit.count;
            let last = at + gone - 1;
            let shift = |v: i64| if v > last { v - gone } else { v };
            if lo >= at && hi <= last {
                return None;
            }
            new_lo = if lo >= at && lo <= last { at } else { shift(lo) };
            new_hi = if hi >= at && hi <= last { at - 1 } else { shift(hi) };
        }
        let flipped = start > end;
        Some(RefTok {
            sheet: r.sheet.clone(),
            start: with(&r.start, if flipped { new_hi } else { new_lo }),
            end: r.end.as_ref().map(|e| with(e, if flipped { new_lo } else { new_hi })),
        })
    })
}

/// The formula after a tab was renamed. Only references that name the tab change.
pub fn rename_tab_refs(input: &str, from: &str, to: &str) -> String {
    let wanted = from.to_lowercase();
    map_refs(input, |r| {
        let mut next = r.clone();
        if r.sheet.as_ref().is_some_and(|s| s.to_lowercase() == wanted) {
            next.sheet = Some(to.to_string());
        }
        Some(next)
    })
}
