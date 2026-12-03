//! A Pratt parser with the operator order of other spreadsheets: -2^2 is 4 and 2^3^2 is 64.

use super::tokens::{Kind, RefTok, Token, tokenize};
use super::values::ErrCode;

#[derive(Clone, Debug, PartialEq)]
pub enum Ast {
    Num(f64),
    Str(String),
    Bool(bool),
    Err(ErrCode),
    Ref(RefTok),
    Name,
    Call(String, Vec<Ast>),
    Neg(Box<Ast>),
    Pct(Box<Ast>),
    Bin(&'static str, Box<Ast>, Box<Ast>),
}

fn infix(op: &str) -> Option<u8> {
    Some(match op {
        "=" | "<>" | "<" | ">" | "<=" | ">=" => 1,
        "&" => 2,
        "+" | "-" => 3,
        "*" | "/" => 4,
        "^" => 5,
        _ => return None,
    })
}
const PREFIX: u8 = 6;
const POSTFIX: u8 = 7;

struct Parser {
    tokens: Vec<Token>,
    at: usize,
}

impl Parser {
    fn is_op(&self, op: &str) -> bool {
        matches!(self.tokens.get(self.at), Some(Token { kind: Kind::Op(o), .. }) if *o == op)
    }

    fn expect(&mut self, op: &str) -> Result<(), String> {
        if !self.is_op(op) {
            return Err(format!("Expected \"{op}\""));
        }
        self.at += 1;
        Ok(())
    }

    fn primary(&mut self) -> Result<Ast, String> {
        let token = self.tokens.get(self.at).cloned().ok_or("The formula ends too early")?;
        self.at += 1;
        Ok(match token.kind {
            Kind::Num(v) => Ast::Num(v),
            Kind::Str(s) => Ast::Str(s),
            Kind::Bool(b) => Ast::Bool(b),
            Kind::Err(e) => Ast::Err(e),
            Kind::Ref(r) => Ast::Ref(r),
            Kind::Name(_) => Ast::Name,
            Kind::Func(name) => {
                self.expect("(")?;
                let mut args = Vec::new();
                if !self.is_op(")") {
                    loop {
                        // An empty argument, like IF(A1,,2), counts as an empty value.
                        if self.is_op(",") || self.is_op(")") {
                            args.push(Ast::Str(String::new()));
                        } else {
                            args.push(self.expression(0)?);
                        }
                        if self.is_op(",") {
                            self.at += 1;
                            continue;
                        }
                        break;
                    }
                }
                self.expect(")")?;
                Ast::Call(name, args)
            }
            Kind::Op("(") => {
                let inner = self.expression(0)?;
                self.expect(")")?;
                inner
            }
            Kind::Op("-") => Ast::Neg(Box::new(self.expression(PREFIX)?)),
            Kind::Op("+") => self.expression(PREFIX)?,
            Kind::Op(op) => return Err(format!("Unexpected \"{op}\"")),
        })
    }

    fn expression(&mut self, min: u8) -> Result<Ast, String> {
        let mut left = self.primary()?;
        while let Some(Token { kind: Kind::Op(op), .. }) = self.tokens.get(self.at) {
            let op = *op;
            if op == "%" {
                if POSTFIX < min {
                    break;
                }
                self.at += 1;
                left = Ast::Pct(Box::new(left));
                continue;
            }
            let Some(power) = infix(op) else { break };
            if power <= min {
                break;
            }
            self.at += 1;
            let right = self.expression(power)?;
            left = Ast::Bin(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }
}

/// Parses a formula without its "=".
pub fn parse_formula(source: &str) -> Result<Ast, String> {
    let mut p = Parser { tokens: tokenize(source)?, at: 0 };
    let ast = p.expression(0)?;
    if p.at < p.tokens.len() {
        return Err("Text after the end of the formula".into());
    }
    Ok(ast)
}
