//! Cell values. The web app has the same rules in TypeScript (features/formulas/values.ts); cases.json tests both.

use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrCode {
    Div0,
    Ref,
    Value,
    Name,
    Num,
    NA,
    Cycle,
    Error,
}

impl ErrCode {
    pub const ALL: [ErrCode; 8] =
        [ErrCode::Div0, ErrCode::Ref, ErrCode::Value, ErrCode::Name, ErrCode::Num, ErrCode::NA, ErrCode::Cycle, ErrCode::Error];

    pub fn text(self) -> &'static str {
        match self {
            ErrCode::Div0 => "#DIV/0!",
            ErrCode::Ref => "#REF!",
            ErrCode::Value => "#VALUE!",
            ErrCode::Name => "#NAME?",
            ErrCode::Num => "#NUM!",
            ErrCode::NA => "#N/A",
            ErrCode::Cycle => "#CYCLE!",
            ErrCode::Error => "#ERROR!",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Empty,
    Num(f64),
    Text(String),
    Bool(bool),
    Err(ErrCode),
}

impl Value {
    pub fn is_err(&self) -> bool {
        matches!(self, Value::Err(_))
    }
}

/// `^[+-]?(\d+\.?\d*|\.\d+)(e[+-]?\d+)?$`, case-insensitive.
fn is_number_text(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let int_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let ints = i - int_start;
    let mut fracs = 0;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let f = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        fracs = i - f;
    }
    if ints == 0 && fracs == 0 {
        return false;
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let e = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        if i == e {
            return false;
        }
    }
    i == b.len()
}

/// A number written by a person, like "12", "-3.5", "1e3" or "15%".
pub fn parse_number(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    let (body, percent) = match trimmed.strip_suffix('%') {
        Some(rest) => (rest.trim_end(), true),
        None => (trimmed, false),
    };
    if !is_number_text(body) {
        return None;
    }
    let v: f64 = body.parse().ok()?;
    if !v.is_finite() {
        return None;
    }
    Some(if percent { v / 100.0 } else { v })
}

/// The value of a cell that is not a formula. A leading apostrophe keeps the rest as text.
pub fn literal_value(input: &str) -> Value {
    if input.is_empty() {
        return Value::Empty;
    }
    if let Some(rest) = input.strip_prefix('\'') {
        return Value::Text(rest.to_string());
    }
    if let Some(n) = parse_number(input) {
        return Value::Num(n);
    }
    match input.trim().to_uppercase().as_str() {
        "TRUE" => Value::Bool(true),
        "FALSE" => Value::Bool(false),
        _ => Value::Text(input.to_string()),
    }
}

pub fn is_formula(input: &str) -> bool {
    input.starts_with('=') && input.len() > 1
}

/// Like JavaScript's `toPrecision`, as a number.
pub fn to_precision(v: f64, digits: usize) -> f64 {
    format!("{:.*e}", digits - 1, v).parse().unwrap_or(v)
}

fn trim_fraction(s: &str) -> &str {
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.') } else { s }
}

/// Numbers with at most 12 significant digits, so 0.1 + 0.2 shows 0.3.
pub fn format_number(v: f64) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let rounded = to_precision(v, 12);
    let size = rounded.abs();
    if size >= 1e15 || size < 1e-9 {
        let s = format!("{rounded:.11e}");
        let (mantissa, exp) = s.split_once('e').unwrap_or((&s, "0"));
        let power: i32 = exp.parse().unwrap_or(0);
        let sign = if power < 0 { '-' } else { '+' };
        return format!("{}E{sign}{:02}", trim_fraction(mantissa), power.abs());
    }
    let digits = (11 - size.log10().floor() as i32).clamp(0, 20) as usize;
    let fixed = format!("{rounded:.digits$}");
    trim_fraction(&fixed).to_string()
}

/// The text a cell shows for its value.
pub fn display(v: &Value) -> String {
    match v {
        Value::Empty => String::new(),
        Value::Num(n) => format_number(*n),
        Value::Bool(b) => (if *b { "TRUE" } else { "FALSE" }).into(),
        Value::Text(s) => s.clone(),
        Value::Err(e) => e.text().into(),
    }
}

pub fn to_number(v: &Value) -> Result<f64, ErrCode> {
    match v {
        Value::Empty => Ok(0.0),
        Value::Num(n) => Ok(*n),
        Value::Bool(b) => Ok(if *b { 1.0 } else { 0.0 }),
        Value::Text(s) if s.trim().is_empty() => Ok(0.0),
        Value::Text(s) => parse_number(s).ok_or(ErrCode::Value),
        Value::Err(e) => Err(*e),
    }
}

pub fn to_text(v: &Value) -> Result<String, ErrCode> {
    match v {
        Value::Err(e) => Err(*e),
        _ => Ok(display(v)),
    }
}

pub fn to_bool(v: &Value) -> Result<bool, ErrCode> {
    match v {
        Value::Empty => Ok(false),
        Value::Bool(b) => Ok(*b),
        Value::Num(n) => Ok(*n != 0.0),
        Value::Text(s) => match s.trim().to_uppercase().as_str() {
            "TRUE" => Ok(true),
            "FALSE" => Ok(false),
            _ => Err(ErrCode::Value),
        },
        Value::Err(e) => Err(*e),
    }
}

// Sort order across types, like other spreadsheets: numbers, then text, then TRUE/FALSE.
fn rank(v: &Value) -> u8 {
    match v {
        Value::Text(_) => 1,
        Value::Bool(_) => 2,
        _ => 0,
    }
}

/// Text compares without case. An empty cell counts as 0, "" or FALSE, like the other side.
/// Errors never reach here.
pub fn compare(left: &Value, right: &Value) -> Ordering {
    let blank = |other: &Value| match other {
        Value::Text(_) => Value::Text(String::new()),
        Value::Bool(_) => Value::Bool(false),
        _ => Value::Num(0.0),
    };
    let a = if *left == Value::Empty { blank(right) } else { left.clone() };
    let b = if *right == Value::Empty { blank(&a) } else { right.clone() };
    if rank(&a) != rank(&b) {
        return rank(&a).cmp(&rank(&b));
    }
    match (&a, &b) {
        (Value::Text(x), Value::Text(y)) => x.to_lowercase().cmp(&y.to_lowercase()),
        _ => {
            let x = to_number(&a).unwrap_or(0.0);
            let y = to_number(&b).unwrap_or(0.0);
            x.partial_cmp(&y).unwrap_or(Ordering::Equal)
        }
    }
}
