//! Inline calculator. The root list shows its result as a card above everything else.

use crate::items::{Accent, Action, Item, Run, Visual};
use crate::theme::parts::Icon;

pub const ID: &str = "calc";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Tok {
    Num(f64),
    /// A clock time like 15:35, in minutes.
    Time(f64),
    Op(char),
    Open,
    Close,
    Comma,
    Ident(&'static str),
}

const IDENTS: [&str; 25] = [
    "sqrt", "cbrt", "abs", "sin", "cos", "tan", "asin", "acos", "atan", "ln", "log", "log2", "log10", "exp", "floor",
    "ceil", "round", "min", "max", "pow", "pi", "e", "tau", "deg", "mod",
];

fn lex(q: &str) -> Option<Vec<Tok>> {
    let chars: Vec<char> = q.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' | '\t' | '_' => i += 1,
            '0'..='9' | '.' => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                // 1e3 and 2.5e-4. A plain "e" after a number is the constant, as in 2e.
                if i + 1 < chars.len() && chars[i] == 'e' {
                    let j = if matches!(chars[i + 1], '+' | '-') { i + 2 } else { i + 1 };
                    if j < chars.len() && chars[j].is_ascii_digit() {
                        i = j;
                        while i < chars.len() && chars[i].is_ascii_digit() {
                            i += 1;
                        }
                    }
                }
                let n: f64 = chars[start..i].iter().collect::<String>().parse().ok()?;
                if i + 2 < chars.len()
                    && chars[i] == ':'
                    && chars[i + 1].is_ascii_digit()
                    && chars[i + 2].is_ascii_digit()
                {
                    let m: f64 = chars[i + 1..i + 3].iter().collect::<String>().parse().ok()?;
                    out.push(Tok::Time(n * 60.0 + m));
                    i += 3;
                } else {
                    out.push(Tok::Num(n));
                }
            }
            '+' | '-' | '*' | '/' | '^' | '%' | '!' => {
                out.push(Tok::Op(c));
                i += 1;
            }
            '×' | '·' => {
                out.push(Tok::Op('*'));
                i += 1;
            }
            '÷' => {
                out.push(Tok::Op('/'));
                i += 1;
            }
            '−' => {
                out.push(Tok::Op('-'));
                i += 1;
            }
            '(' => {
                out.push(Tok::Open);
                i += 1;
            }
            ')' => {
                out.push(Tok::Close);
                i += 1;
            }
            ',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            '=' if i == chars.len() - 1 => i += 1,
            c if c.is_ascii_alphabetic() => {
                let start = i;
                while i < chars.len() && chars[i].is_ascii_alphanumeric() {
                    i += 1;
                }
                let word = chars[start..i].iter().collect::<String>().to_lowercase();
                // "20% of 150" and "3 x 4" multiply.
                if word == "of" || word == "x" {
                    out.push(Tok::Op('*'));
                } else {
                    out.push(Tok::Ident(IDENTS.iter().find(|w| **w == word)?));
                }
            }
            _ => return None,
        }
    }
    Some(out)
}

struct Parser {
    toks: Vec<Tok>,
    i: usize,
    /// Operators and function calls seen. A lone number or constant is not a calculation.
    ops: usize,
    time: bool,
}

type R<T> = Result<T, ()>;

impl Parser {
    fn peek(&self) -> Option<Tok> {
        self.toks.get(self.i).copied()
    }

    fn eat(&mut self, t: Tok) -> bool {
        if self.peek() == Some(t) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn sum(&mut self) -> R<f64> {
        let (mut acc, _) = self.term()?;
        loop {
            let sign = if self.eat(Tok::Op('+')) {
                1.0
            } else if self.eat(Tok::Op('-')) {
                -1.0
            } else {
                return Ok(acc);
            };
            self.ops += 1;
            let (v, pct) = self.term()?;
            // 50 + 10% is 55, as on a desk calculator.
            acc = if pct && !self.time { acc * (1.0 + sign * v) } else { acc + sign * v };
        }
    }

    /// A product. The flag says the term is a bare percentage, like the 10% in 50 + 10%.
    fn term(&mut self) -> R<(f64, bool)> {
        let (mut acc, mut pct) = self.unary()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Op('*')) => '*',
                Some(Tok::Op('/')) => '/',
                Some(Tok::Ident("mod")) => '%',
                Some(Tok::Open) | Some(Tok::Ident(_)) => 'i',
                _ => return Ok((acc, pct)),
            };
            if op != 'i' {
                self.i += 1;
            }
            self.ops += 1;
            pct = false;
            let (v, _) = self.unary()?;
            acc = match op {
                '/' if v == 0.0 => return Err(()),
                '/' => acc / v,
                '%' => acc.rem_euclid(v),
                _ => acc * v,
            };
        }
    }

    fn unary(&mut self) -> R<(f64, bool)> {
        if self.eat(Tok::Op('-')) {
            let (v, p) = self.unary()?;
            return Ok((-v, p));
        }
        if self.eat(Tok::Op('+')) {
            return self.unary();
        }
        self.power()
    }

    fn power(&mut self) -> R<(f64, bool)> {
        let (base, pct) = self.postfix()?;
        if self.eat(Tok::Op('^')) {
            self.ops += 1;
            let (exp, _) = self.unary()?;
            return Ok((base.powf(exp), false));
        }
        Ok((base, pct))
    }

    fn postfix(&mut self) -> R<(f64, bool)> {
        let mut v = self.primary()?;
        let mut pct = false;
        loop {
            if self.eat(Tok::Op('!')) {
                self.ops += 1;
                if v < 0.0 || v.fract() != 0.0 || v > 170.0 {
                    return Err(());
                }
                v = (1..=v as u64).map(|n| n as f64).product();
            } else if self.eat(Tok::Op('%')) {
                self.ops += 1;
                v /= 100.0;
                pct = true;
            } else {
                return Ok((v, pct));
            }
        }
    }

    fn primary(&mut self) -> R<f64> {
        match self.peek().ok_or(())? {
            Tok::Num(n) => {
                self.i += 1;
                Ok(n)
            }
            Tok::Time(m) => {
                self.i += 1;
                self.time = true;
                Ok(m)
            }
            Tok::Open => {
                self.i += 1;
                let v = self.sum()?;
                self.eat(Tok::Close);
                Ok(v)
            }
            Tok::Ident(name) => {
                self.i += 1;
                match name {
                    "pi" => Ok(std::f64::consts::PI),
                    "e" => Ok(std::f64::consts::E),
                    "tau" => Ok(std::f64::consts::TAU),
                    "deg" => Ok(std::f64::consts::PI / 180.0),
                    _ => self.call(name),
                }
            }
            _ => Err(()),
        }
    }

    fn call(&mut self, name: &str) -> R<f64> {
        if !self.eat(Tok::Open) {
            return Err(());
        }
        self.ops += 1;
        let mut args = vec![self.sum()?];
        while self.eat(Tok::Comma) {
            args.push(self.sum()?);
        }
        self.eat(Tok::Close);
        let x = args[0];
        let two = || args.get(1).copied().ok_or(());
        Ok(match name {
            "sqrt" => x.sqrt(),
            "cbrt" => x.cbrt(),
            "abs" => x.abs(),
            "sin" => x.sin(),
            "cos" => x.cos(),
            "tan" => x.tan(),
            "asin" => x.asin(),
            "acos" => x.acos(),
            "atan" => x.atan(),
            "ln" => x.ln(),
            "log" | "log10" => x.log10(),
            "log2" => x.log2(),
            "exp" => x.exp(),
            "floor" => x.floor(),
            "ceil" => x.ceil(),
            "round" => x.round(),
            "min" => args.iter().copied().fold(f64::INFINITY, f64::min),
            "max" => args.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            "pow" => x.powf(two()?),
            _ => return Err(()),
        })
    }
}

/// The result of `q` as text, or None when `q` is not a calculation.
pub fn eval(q: &str) -> Option<String> {
    let toks = lex(q.trim())?;
    if toks.is_empty() {
        return None;
    }
    let mut p = Parser { toks, i: 0, ops: 0, time: false };
    let v = p.sum().ok()?;
    if p.i != p.toks.len() || p.ops == 0 || !v.is_finite() {
        return None;
    }
    Some(if p.time { clock(v) } else { number(v) })
}

fn clock(minutes: f64) -> String {
    let m = minutes.round() as i64;
    let sign = if m < 0 { "-" } else { "" };
    format!("{sign}{}:{:02}", m.abs() / 60, m.abs() % 60)
}

pub fn number(v: f64) -> String {
    let a = v.abs();
    if a != 0.0 && !(1e-9..1e15).contains(&a) {
        let s = format!("{v:.6e}");
        let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
        let m = m.trim_end_matches('0').trim_end_matches('.');
        return format!("{m}e{e}");
    }
    let s = format!("{v:.10}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

pub fn item(q: &str) -> Option<Item> {
    let result = eval(q)?;
    let expr = q.trim().trim_end_matches('=').trim().to_string();
    Some(Item {
        id: ID.into(),
        title: result.clone(),
        subtitle: expr.clone(),
        keywords: Vec::new(),
        visual: Visual::Glyph(Icon::Calculator, Accent::Gold),
        kind: "Calculator",
        actions: vec![
            Action::new("Copy Result", Icon::Copy, Run::Copy(result.clone())).hint("Enter"),
            Action::new("Copy Calculation", Icon::Copy, Run::Copy(format!("{expr} = {result}"))),
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(q: &str) -> Option<String> {
        eval(q)
    }

    #[test]
    fn arithmetic_follows_precedence() {
        assert_eq!(ev("1+2*3").as_deref(), Some("7"));
        assert_eq!(ev("(1+2)*3").as_deref(), Some("9"));
        assert_eq!(ev("2^3^2").as_deref(), Some("512"));
        assert_eq!(ev("-2^2").as_deref(), Some("-4"));
        assert_eq!(ev("10 / 4").as_deref(), Some("2.5"));
        assert_eq!(ev("7 mod 3").as_deref(), Some("1"));
        assert_eq!(ev("5!").as_deref(), Some("120"));
        assert_eq!(ev("0.1+0.2").as_deref(), Some("0.3"));
        assert_eq!(ev("3 × 4 ÷ 2").as_deref(), Some("6"));
    }

    #[test]
    fn functions_constants_and_implicit_products() {
        assert_eq!(ev("sqrt(16)").as_deref(), Some("4"));
        assert_eq!(ev("2pi").as_deref(), Some("6.2831853072"));
        assert_eq!(ev("2(3+4)").as_deref(), Some("14"));
        assert_eq!(ev("sin(90deg)").as_deref(), Some("1"));
        assert_eq!(ev("max(1, 5, 3)").as_deref(), Some("5"));
        assert_eq!(ev("1e3 + 1").as_deref(), Some("1001"));
    }

    #[test]
    fn percentages_work_like_a_desk_calculator() {
        assert_eq!(ev("50 + 10%").as_deref(), Some("55"));
        assert_eq!(ev("50 - 10%").as_deref(), Some("45"));
        assert_eq!(ev("20% of 150").as_deref(), Some("30"));
        assert_eq!(ev("15%").as_deref(), Some("0.15"));
    }

    #[test]
    fn clock_times_add_up() {
        assert_eq!(ev("15:35 + 01:44=").as_deref(), Some("17:19"));
        assert_eq!(ev("9:00 - 10:30").as_deref(), Some("-1:30"));
    }

    #[test]
    fn plain_words_and_numbers_are_not_calculations() {
        for q in ["firefox", "42", "pi", "e", "", "1/0", "sqrt(-1)", "kill port", "2 +"] {
            assert_eq!(ev(q), None, "{q}");
        }
    }

    #[test]
    fn big_and_small_numbers_use_exponents() {
        assert_eq!(number(1e20), "1e20");
        assert_eq!(number(1.5e-12), "1.5e-12");
        assert_eq!(number(-0.0), "0");
    }
}
