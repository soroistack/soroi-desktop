//! Splits a formula into tokens. Positions are char indexes, so references can be rewritten in place.

use super::address::{MAX_ROWS, col_index};
use super::values::ErrCode;

/// One end of a reference. A whole-column range has no row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RefPoint {
    pub row: Option<u32>,
    pub col: u32,
    pub row_abs: bool,
    pub col_abs: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RefTok {
    /// The tab name as written, without quotes. None means the formula's own tab.
    pub sheet: Option<String>,
    pub start: RefPoint,
    /// None for a single cell.
    pub end: Option<RefPoint>,
}

impl RefTok {
    pub fn is_range(&self) -> bool {
        self.end.is_some() || self.start.row.is_none()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Num(f64),
    Str(String),
    Bool(bool),
    Err(ErrCode),
    Func(String),
    Name(String),
    Op(&'static str),
    Ref(RefTok),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Token {
    pub kind: Kind,
    pub from: usize,
    pub to: usize,
}

const OPS: [&str; 18] = ["<>", "<=", ">=", "+", "-", "*", "/", "^", "&", "=", "<", ">", "%", "(", ")", ",", ";", ":"];

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '$'
}

/// `^(\$?)([A-Za-z]{1,3})(\$?)(\d{1,7})$`
fn cell_point(text: &str) -> Option<RefPoint> {
    let (col_abs, t) = match text.strip_prefix('$') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let split = t.find(|c: char| !c.is_ascii_alphabetic())?;
    let (letters, rest) = t.split_at(split);
    if letters.is_empty() || letters.len() > 3 {
        return None;
    }
    let (row_abs, digits) = match rest.strip_prefix('$') {
        Some(d) => (true, d),
        None => (false, rest),
    };
    if digits.is_empty() || digits.len() > 7 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let col = col_index(letters)?;
    let row: u32 = digits.parse().ok()?;
    if row == 0 || row > MAX_ROWS {
        return None;
    }
    Some(RefPoint { row: Some(row - 1), col, row_abs, col_abs })
}

/// `^(\$?)([A-Za-z]{1,3})$`
fn column_point(text: &str) -> Option<RefPoint> {
    let (col_abs, t) = match text.strip_prefix('$') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    if t.is_empty() || t.len() > 3 || !t.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    Some(RefPoint { row: None, col: col_index(t)?, row_abs: false, col_abs })
}

fn is_ident(word: &str) -> bool {
    let mut chars = word.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
}

struct Lexer {
    src: Vec<char>,
    at: usize,
}

impl Lexer {
    fn peek(&self) -> Option<char> {
        self.src.get(self.at).copied()
    }

    fn read_word(&mut self) -> String {
        let begin = self.at;
        while self.peek().is_some_and(is_word) {
            self.at += 1;
        }
        self.src[begin..self.at].iter().collect()
    }

    fn starts_with(&self, s: &str) -> bool {
        s.chars().enumerate().all(|(i, c)| self.src.get(self.at + i) == Some(&c))
    }

    /// A cell, cell range or column range after an optional tab name.
    fn read_ref(&mut self, sheet: Option<String>, from: usize) -> Result<Token, String> {
        let first = self.read_word();
        if let Some(cell) = cell_point(&first) {
            if self.peek() == Some(':') {
                let save = self.at;
                self.at += 1;
                let second = self.read_word();
                if let Some(end) = cell_point(&second) {
                    return Ok(Token { kind: Kind::Ref(RefTok { sheet, start: cell, end: Some(end) }), from, to: self.at });
                }
                self.at = save;
            }
            return Ok(Token { kind: Kind::Ref(RefTok { sheet, start: cell, end: None }), from, to: self.at });
        }
        if let Some(column) = column_point(&first)
            && self.peek() == Some(':')
        {
            self.at += 1;
            let second = self.read_word();
            if let Some(end) = column_point(&second) {
                return Ok(Token { kind: Kind::Ref(RefTok { sheet, start: column, end: Some(end) }), from, to: self.at });
            }
        }
        Err(format!("Not a reference at {from}"))
    }

    fn quoted(&mut self, quote: char, what: &str) -> Result<String, String> {
        let mut out = String::new();
        self.at += 1;
        loop {
            match self.peek() {
                None => return Err(format!("{what} without its closing quote")),
                Some(c) if c == quote => {
                    if self.src.get(self.at + 1) == Some(&quote) {
                        out.push(quote);
                        self.at += 2;
                        continue;
                    }
                    self.at += 1;
                    return Ok(out);
                }
                Some(c) => {
                    out.push(c);
                    self.at += 1;
                }
            }
        }
    }

    fn number(&mut self) -> Result<f64, String> {
        // `^(\d+\.?\d*|\.\d+)(e[+-]?\d+)?`, case-insensitive.
        let begin = self.at;
        let digits = |l: &mut Lexer| {
            let s = l.at;
            while l.peek().is_some_and(|c| c.is_ascii_digit()) {
                l.at += 1;
            }
            l.at - s
        };
        let ints = digits(self);
        if ints > 0 {
            if self.peek() == Some('.') {
                self.at += 1;
                digits(self);
            }
        } else {
            self.at += 1;
            if digits(self) == 0 {
                return Err(format!("Bad number at {begin}"));
            }
        }
        if matches!(self.peek(), Some('e' | 'E')) {
            let save = self.at;
            self.at += 1;
            if matches!(self.peek(), Some('+' | '-')) {
                self.at += 1;
            }
            if digits(self) == 0 {
                self.at = save;
            }
        }
        let text: String = self.src[begin..self.at].iter().collect();
        text.parse().map_err(|_| format!("Bad number at {begin}"))
    }
}

/// Splits a formula (without its "=") into tokens with their positions.
pub fn tokenize(source: &str) -> Result<Vec<Token>, String> {
    let mut l = Lexer { src: source.chars().collect(), at: 0 };
    let mut out = Vec::new();
    while let Some(c) = l.peek() {
        let from = l.at;
        if c.is_whitespace() {
            l.at += 1;
        } else if c.is_ascii_digit() || c == '.' {
            let v = l.number()?;
            out.push(Token { kind: Kind::Num(v), from, to: l.at });
        } else if c == '"' {
            let s = l.quoted('"', "Text")?;
            out.push(Token { kind: Kind::Str(s), from, to: l.at });
        } else if c == '\'' {
            let sheet = l.quoted('\'', "Tab name")?;
            if l.peek() != Some('!') {
                return Err("A quoted tab name needs ! and a cell".into());
            }
            l.at += 1;
            out.push(l.read_ref(Some(sheet), from)?);
        } else if c == '#' {
            let code = ErrCode::ALL.into_iter().find(|e| l.starts_with(e.text())).ok_or(format!("Unknown error at {from}"))?;
            l.at += code.text().chars().count();
            out.push(Token { kind: Kind::Err(code), from, to: l.at });
        } else if c.is_ascii_alphabetic() || c == '_' || c == '$' {
            let word = l.read_word();
            if l.peek() == Some('!') {
                l.at += 1;
                out.push(l.read_ref(Some(word), from)?);
            } else if l.peek() == Some('(') && is_ident(&word) {
                out.push(Token { kind: Kind::Func(word.to_uppercase()), from, to: l.at });
            } else if cell_point(&word).is_some() || (column_point(&word).is_some() && l.peek() == Some(':')) {
                l.at = from;
                out.push(l.read_ref(None, from)?);
            } else if word.eq_ignore_ascii_case("true") || word.eq_ignore_ascii_case("false") {
                out.push(Token { kind: Kind::Bool(word.eq_ignore_ascii_case("true")), from, to: l.at });
            } else {
                out.push(Token { kind: Kind::Name(word), from, to: l.at });
            }
        } else {
            let op = OPS.into_iter().find(|op| l.starts_with(op)).ok_or(format!("Unexpected \"{c}\" at {from}"))?;
            l.at += op.len();
            out.push(Token { kind: Kind::Op(if op == ";" { "," } else { op }), from, to: l.at });
        }
    }
    Ok(out)
}
