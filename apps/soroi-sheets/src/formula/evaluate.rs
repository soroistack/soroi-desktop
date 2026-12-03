//! Computes cell values. The web app has the same engine in TypeScript (features/formulas/evaluate.ts).

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use super::Cell;
use super::address::{MAX_COLS, key, key_col, key_row};
use super::parse::{Ast, parse_formula};
use super::tokens::RefTok;
use super::values::{
    ErrCode, Value, compare, is_formula, literal_value, to_bool, to_number, to_precision, to_text,
};

// JavaScript turns a stack overflow into #CYCLE!. Rust cannot catch one, so deep chains stop here.
// Values computed in row order (tab_values) stay shallow, so only odd sheets reach it.
const MAX_DEPTH: usize = 700;

#[derive(Clone, Copy)]
struct Range {
    tab: usize,
    top: u32,
    left: u32,
    bottom: u32,
    right: u32,
}

/// One value of a function's arguments. Ranges skip text and TRUE/FALSE in sums, plain arguments do not.
struct Item {
    value: Value,
    from_range: bool,
}

type Res<T> = Result<T, ErrCode>;

pub struct Evaluator<'a> {
    tabs: Vec<(&'a str, &'a BTreeMap<u64, Cell>)>,
    parsed: HashMap<&'a str, Option<Rc<Ast>>>,
    memo: Vec<HashMap<u64, Value>>,
    busy: HashSet<(usize, u64)>,
    depth: usize,
}

impl<'a> Evaluator<'a> {
    /// The tabs of a workbook in order: their names and cells.
    pub fn new(tabs: Vec<(&'a str, &'a BTreeMap<u64, Cell>)>) -> Evaluator<'a> {
        let memo = tabs.iter().map(|_| HashMap::new()).collect();
        Evaluator { tabs, parsed: HashMap::new(), memo, busy: HashSet::new(), depth: 0 }
    }

    pub fn value(&mut self, tab: usize, row: u32, col: u32) -> Value {
        let k = key(row, col);
        if let Some(v) = self.memo[tab].get(&k) {
            return v.clone();
        }
        let Some(cell) = self.tabs[tab].1.get(&k) else { return Value::Empty };
        let input: &'a str = &cell.input;
        if !is_formula(input) {
            let v = literal_value(input);
            self.memo[tab].insert(k, v.clone());
            return v;
        }
        if self.busy.contains(&(tab, k)) || self.depth >= MAX_DEPTH {
            return Value::Err(ErrCode::Cycle);
        }
        self.busy.insert((tab, k));
        self.depth += 1;
        let ast = self.parsed.entry(input).or_insert_with(|| parse_formula(&input[1..]).ok().map(Rc::new)).clone();
        let v = match ast {
            Some(ast) => self.scalar(&ast, tab),
            None => Value::Err(ErrCode::Error),
        };
        self.depth -= 1;
        self.busy.remove(&(tab, k));
        self.memo[tab].insert(k, v.clone());
        v
    }

    /// Every non-empty cell of a tab with its value. Row order keeps chains like A2=A1+1 shallow.
    pub fn tab_values(&mut self, tab: usize) -> HashMap<u64, Value> {
        let keys: Vec<u64> = self.tabs[tab].1.keys().copied().collect();
        keys.into_iter().map(|k| (k, self.value(tab, key_row(k), key_col(k)))).collect()
    }

    fn tab_of(&self, sheet: &Option<String>, current: usize) -> Option<usize> {
        match sheet {
            None => Some(current),
            Some(name) => {
                let wanted = name.to_lowercase();
                self.tabs.iter().position(|(n, _)| n.to_lowercase() == wanted)
            }
        }
    }

    fn range_of(&self, r: &RefTok, current: usize) -> Res<Range> {
        let tab = self.tab_of(&r.sheet, current).ok_or(ErrCode::Ref)?;
        let end = r.end.unwrap_or(r.start);
        let (a, b) = match (r.start.row, end.row) {
            (Some(a), Some(b)) => (a, b),
            _ => (0, self.tabs[tab].1.keys().next_back().map_or(0, |&k| key_row(k))),
        };
        Ok(Range { tab, top: a.min(b), bottom: a.max(b), left: r.start.col.min(end.col), right: r.start.col.max(end.col) })
    }

    fn range_cells(&mut self, r: Range) -> Vec<(u32, u32, Value)> {
        let keys: Vec<u64> = self.tabs[r.tab]
            .1
            .range(key(r.top, 0)..=key(r.bottom, MAX_COLS - 1))
            .map(|(&k, _)| k)
            .filter(|&k| (r.left..=r.right).contains(&key_col(k)))
            .collect();
        keys.into_iter()
            .map(|k| {
                let (row, col) = (key_row(k), key_col(k));
                (row, col, self.value(r.tab, row, col))
            })
            .collect()
    }

    fn arg_range(&self, ast: &Ast, tab: usize) -> Res<Range> {
        match ast {
            Ast::Ref(r) => self.range_of(r, tab),
            _ => Err(ErrCode::Value),
        }
    }

    fn items(&mut self, args: &[Ast], tab: usize) -> Res<Vec<Item>> {
        let mut out = Vec::new();
        for arg in args {
            match arg {
                Ast::Ref(r) if r.is_range() => {
                    let range = self.range_of(r, tab)?;
                    for (_, _, value) in self.range_cells(range) {
                        out.push(Item { value, from_range: true });
                    }
                }
                Ast::Ref(r) => {
                    let range = self.range_of(r, tab)?;
                    // A single referenced cell behaves like a range: empty and text cells do not break SUM.
                    let value = self.value(range.tab, range.top, range.left);
                    if value != Value::Empty {
                        out.push(Item { value, from_range: true });
                    }
                }
                _ => {
                    let value = self.scalar(arg, tab);
                    out.push(Item { value, from_range: false });
                }
            }
        }
        Ok(out)
    }

    fn cells(&mut self, ast: &Ast, tab: usize) -> Res<Vec<(u32, u32, Value)>> {
        let range = self.arg_range(ast, tab)?;
        Ok(self.range_cells(range).into_iter().map(|(r, c, v)| (r - range.top, c - range.left, v)).collect())
    }

    fn cell_at(&mut self, ast: &Ast, dr: u32, dc: u32, tab: usize) -> Value {
        match self.arg_range(ast, tab) {
            Ok(range) => self.value(range.tab, range.top + dr, range.left + dc),
            Err(e) => Value::Err(e),
        }
    }

    fn scalar(&mut self, ast: &Ast, tab: usize) -> Value {
        match ast {
            Ast::Num(v) => Value::Num(*v),
            Ast::Str(s) => Value::Text(s.clone()),
            Ast::Bool(b) => Value::Bool(*b),
            Ast::Err(e) => Value::Err(*e),
            Ast::Name => Value::Err(ErrCode::Name),
            Ast::Ref(r) => match self.range_of(r, tab) {
                Err(e) => Value::Err(e),
                // A formula shows one value. A range in a cell's own formula is an error.
                Ok(_) if r.is_range() => Value::Err(ErrCode::Value),
                Ok(range) => self.value(range.tab, range.top, range.left),
            },
            Ast::Neg(arg) => num_or_err(to_number(&self.scalar(arg, tab)).map(|x| -x)),
            Ast::Pct(arg) => num_or_err(to_number(&self.scalar(arg, tab)).map(|x| x / 100.0)),
            Ast::Call(name, args) => self.call(name, args, tab),
            Ast::Bin(op, left, right) => {
                let a = self.scalar(left, tab);
                let b = self.scalar(right, tab);
                binary(op, a, b)
            }
        }
    }

    fn numbers(&mut self, args: &[Ast], tab: usize) -> Res<Vec<f64>> {
        let mut out = Vec::new();
        for item in self.items(args, tab)? {
            if let Value::Err(e) = item.value {
                return Err(e);
            }
            if item.from_range {
                if let Value::Num(n) = item.value {
                    out.push(n);
                }
                continue;
            }
            out.push(to_number(&item.value)?);
        }
        Ok(out)
    }

    fn logic(&mut self, args: &[Ast], tab: usize, all: bool) -> Res<Value> {
        let mut result = all;
        let mut seen = false;
        for item in self.items(args, tab)? {
            if let Value::Err(e) = item.value {
                return Err(e);
            }
            if item.from_range && matches!(item.value, Value::Text(_)) {
                continue;
            }
            let b = to_bool(&item.value)?;
            result = if all { result && b } else { result || b };
            seen = true;
        }
        if seen { Ok(Value::Bool(result)) } else { Err(ErrCode::Value) }
    }

    fn num_arg(&mut self, args: &[Ast], i: usize, tab: usize) -> Res<f64> {
        let v = self.scalar(&args[i], tab);
        to_number(&v)
    }

    fn text_arg(&mut self, args: &[Ast], i: usize, tab: usize) -> Res<String> {
        let v = self.scalar(&args[i], tab);
        to_text(&v)
    }

    fn call(&mut self, name: &str, args: &[Ast], tab: usize) -> Value {
        let Some((min, max)) = arity(name) else { return Value::Err(ErrCode::Name) };
        if args.len() < min || args.len() > max {
            return Value::Err(ErrCode::NA);
        }
        match self.run(name, args, tab) {
            Ok(v) => v,
            Err(e) => Value::Err(e),
        }
    }

    fn run(&mut self, name: &str, args: &[Ast], tab: usize) -> Res<Value> {
        let num = |v: f64| Ok(Value::Num(v));
        match name {
            "SUM" => num(self.numbers(args, tab)?.iter().sum()),
            "AVERAGE" => {
                let v = self.numbers(args, tab)?;
                if v.is_empty() { Err(ErrCode::Div0) } else { num(v.iter().sum::<f64>() / v.len() as f64) }
            }
            "MIN" => num(self.numbers(args, tab)?.into_iter().reduce(f64::min).unwrap_or(0.0)),
            "MAX" => num(self.numbers(args, tab)?.into_iter().reduce(f64::max).unwrap_or(0.0)),
            "COUNT" => {
                let items = self.items(args, tab)?;
                let n = items
                    .iter()
                    .filter(|i| {
                        if i.from_range {
                            matches!(i.value, Value::Num(_))
                        } else {
                            !i.value.is_err() && to_number(&i.value).is_ok() && i.value != Value::Empty
                        }
                    })
                    .count();
                num(n as f64)
            }
            "COUNTA" => {
                let items = self.items(args, tab)?;
                num(items.iter().filter(|i| i.value != Value::Empty && i.value != Value::Text(String::new())).count() as f64)
            }
            "IF" => {
                let test = self.scalar(&args[0], tab);
                if to_bool(&test)? {
                    Ok(self.scalar(&args[1], tab))
                } else if let Some(other) = args.get(2) {
                    Ok(self.scalar(other, tab))
                } else {
                    Ok(Value::Bool(false))
                }
            }
            "IFERROR" => {
                let v = self.scalar(&args[0], tab);
                Ok(if v.is_err() { self.scalar(&args[1], tab) } else { v })
            }
            "AND" => self.logic(args, tab, true),
            "OR" => self.logic(args, tab, false),
            "NOT" => {
                let v = self.scalar(&args[0], tab);
                Ok(Value::Bool(!to_bool(&v)?))
            }
            "ROUND" => {
                let x = self.num_arg(args, 0, tab);
                let digits = if args.len() > 1 { self.num_arg(args, 1, tab) } else { Ok(0.0) };
                num(round_half_away(x?, digits?))
            }
            "INT" => num(self.num_arg(args, 0, tab)?.floor()),
            "ABS" => num(self.num_arg(args, 0, tab)?.abs()),
            "SQRT" => {
                let x = self.num_arg(args, 0, tab)?;
                if x < 0.0 { Err(ErrCode::Num) } else { num(x.sqrt()) }
            }
            "MOD" => {
                let a = self.num_arg(args, 0, tab);
                let b = self.num_arg(args, 1, tab);
                let (a, b) = (a?, b?);
                if b == 0.0 { Err(ErrCode::Div0) } else { num(a - b * (a / b).floor()) }
            }
            "POWER" => {
                let a = self.num_arg(args, 0, tab);
                let b = self.num_arg(args, 1, tab);
                power(a?, b?)
            }
            "CONCAT" | "CONCATENATE" => {
                let mut out = String::new();
                for item in self.items(args, tab)? {
                    out.push_str(&to_text(&item.value)?);
                }
                Ok(Value::Text(out))
            }
            "LEN" => num(self.text_arg(args, 0, tab)?.chars().count() as f64),
            "UPPER" => Ok(Value::Text(self.text_arg(args, 0, tab)?.to_uppercase())),
            "LOWER" => Ok(Value::Text(self.text_arg(args, 0, tab)?.to_lowercase())),
            "TRIM" => {
                let t = self.text_arg(args, 0, tab)?;
                let mut out = String::new();
                for c in t.trim().chars() {
                    if !(c == ' ' && out.ends_with(' ')) {
                        out.push(c);
                    }
                }
                Ok(Value::Text(out))
            }
            "LEFT" | "RIGHT" => {
                let text = self.text_arg(args, 0, tab);
                let count = if args.len() > 1 { self.num_arg(args, 1, tab) } else { Ok(1.0) };
                let (text, count) = (text?, count?);
                if count < 0.0 {
                    return Err(ErrCode::Value);
                }
                let chars: Vec<char> = text.chars().collect();
                let n = (count.floor() as usize).min(chars.len());
                let part = if name == "LEFT" { &chars[..n] } else { &chars[chars.len() - n..] };
                Ok(Value::Text(part.iter().collect()))
            }
            "SUMIF" => {
                let cells = self.cells(&args[0], tab)?;
                let c = self.scalar(&args[1], tab);
                let test = Criterion::new(&c);
                let mut sum = 0.0;
                for (dr, dc, value) in cells {
                    if !test.matches(&value) {
                        continue;
                    }
                    let v = match args.get(2) {
                        Some(sum_range) => self.cell_at(sum_range, dr, dc, tab),
                        None => value,
                    };
                    match v {
                        Value::Err(e) => return Err(e),
                        Value::Num(n) => sum += n,
                        _ => {}
                    }
                }
                num(sum)
            }
            "COUNTIF" => {
                let cells = self.cells(&args[0], tab)?;
                let c = self.scalar(&args[1], tab);
                let test = Criterion::new(&c);
                num(cells.iter().filter(|(_, _, v)| test.matches(v)).count() as f64)
            }
            _ => Err(ErrCode::Name),
        }
    }
}

/// The names the engine knows, with their smallest and largest argument count.
pub const FUNCTIONS: [(&str, usize, usize); 27] = [
    ("SUM", 1, 255),
    ("AVERAGE", 1, 255),
    ("MIN", 1, 255),
    ("MAX", 1, 255),
    ("COUNT", 1, 255),
    ("COUNTA", 1, 255),
    ("IF", 2, 3),
    ("IFERROR", 2, 2),
    ("AND", 1, 255),
    ("OR", 1, 255),
    ("NOT", 1, 1),
    ("ROUND", 1, 2),
    ("INT", 1, 1),
    ("ABS", 1, 1),
    ("SQRT", 1, 1),
    ("MOD", 2, 2),
    ("POWER", 2, 2),
    ("CONCAT", 1, 255),
    ("CONCATENATE", 1, 255),
    ("LEN", 1, 1),
    ("UPPER", 1, 1),
    ("LOWER", 1, 1),
    ("TRIM", 1, 1),
    ("LEFT", 1, 2),
    ("RIGHT", 1, 2),
    ("SUMIF", 2, 3),
    ("COUNTIF", 2, 2),
];

fn arity(name: &str) -> Option<(usize, usize)> {
    FUNCTIONS.iter().find(|(n, _, _)| *n == name).map(|&(_, a, b)| (a, b))
}

fn num_or_err(r: Res<f64>) -> Value {
    match r {
        Ok(v) => Value::Num(v),
        Err(e) => Value::Err(e),
    }
}

fn finite(v: f64) -> Value {
    if v.is_finite() { Value::Num(v) } else { Value::Err(ErrCode::Num) }
}

fn power(a: f64, b: f64) -> Res<Value> {
    if a == 0.0 && b < 0.0 {
        return Err(ErrCode::Div0);
    }
    let r = a.powf(b);
    if r.is_finite() { Ok(Value::Num(r)) } else { Err(ErrCode::Num) }
}

/// Half away from zero, after the float noise is gone: ROUND(1.005, 2) is 1.01.
pub fn round_half_away(v: f64, digits: f64) -> f64 {
    let factor = 10f64.powf(digits.trunc());
    let scaled = to_precision(v.abs() * factor, 15);
    let sign = if v > 0.0 { 1.0 } else if v < 0.0 { -1.0 } else { 0.0 };
    sign * scaled.round() / factor
}

fn binary(op: &str, left: Value, right: Value) -> Value {
    if op == "&" {
        return match (to_text(&left), to_text(&right)) {
            (Err(e), _) | (_, Err(e)) => Value::Err(e),
            (Ok(a), Ok(b)) => Value::Text(a + &b),
        };
    }
    if matches!(op, "=" | "<>" | "<" | ">" | "<=" | ">=") {
        if let Value::Err(e) = left {
            return Value::Err(e);
        }
        if let Value::Err(e) = right {
            return Value::Err(e);
        }
        let o = compare(&left, &right);
        return Value::Bool(match op {
            "=" => o == Ordering::Equal,
            "<>" => o != Ordering::Equal,
            "<" => o == Ordering::Less,
            ">" => o == Ordering::Greater,
            "<=" => o != Ordering::Greater,
            _ => o != Ordering::Less,
        });
    }
    let (a, b) = match (to_number(&left), to_number(&right)) {
        (Err(e), _) | (_, Err(e)) => return Value::Err(e),
        (Ok(a), Ok(b)) => (a, b),
    };
    match op {
        "+" => finite(a + b),
        "-" => finite(a - b),
        "*" => finite(a * b),
        "/" if b == 0.0 => Value::Err(ErrCode::Div0),
        "/" => finite(a / b),
        _ => match power(a, b) {
            Ok(v) => v,
            Err(e) => Value::Err(e),
        },
    }
}

/// A COUNTIF criterion like 5, ">3", "<>done" or "apple" as a test of one cell.
struct Criterion {
    op: &'static str,
    target: Value,
}

impl Criterion {
    fn new(value: &Value) -> Criterion {
        if let Value::Text(s) = value {
            for op in ["<=", ">=", "<>", "<", ">", "="] {
                if let Some(rest) = s.strip_prefix(op) {
                    return Criterion { op, target: literal_value(rest) };
                }
            }
        }
        Criterion { op: "=", target: value.clone() }
    }

    fn matches(&self, cell: &Value) -> bool {
        if cell.is_err() || self.target.is_err() {
            return false;
        }
        let empty = |v: &Value| *v == Value::Empty || *v == Value::Text(String::new());
        if empty(&self.target) {
            return if self.op == "<>" { !empty(cell) } else { empty(cell) };
        }
        if std::mem::discriminant(cell) != std::mem::discriminant(&self.target) {
            return self.op == "<>";
        }
        let o = compare(cell, &self.target);
        match self.op {
            "=" => o == Ordering::Equal,
            "<>" => o != Ordering::Equal,
            "<" => o == Ordering::Less,
            ">" => o == Ordering::Greater,
            "<=" => o != Ordering::Greater,
            _ => o != Ordering::Less,
        }
    }
}
