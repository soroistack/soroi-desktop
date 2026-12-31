//! Colors for JSON text, and answers as lines.

use eframe::egui::text::{LayoutJob, TextFormat};
use serde_json::Value;

use crate::theme::{Theme, W, font};

/// A longer line slows the layout down, and nobody reads it.
const MAX_LINE: usize = 4000;

/// An answer body, ready to draw line by line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub lines: Vec<String>,
    pub json: bool,
    /// The whole text, for the clipboard. Empty for binary data.
    pub text: String,
}

impl View {
    pub fn new(body: &[u8]) -> View {
        let Ok(s) = std::str::from_utf8(body) else {
            let line = format!("{} of binary data", crate::format::size(body.len()));
            return View { lines: vec![line], ..View::default() };
        };
        let json = serde_json::from_str::<Value>(s).ok();
        let text = json.as_ref().and_then(|v| serde_json::to_string_pretty(v).ok()).unwrap_or_else(|| s.to_string());
        let short = |l: &str| match l.char_indices().nth(MAX_LINE) {
            Some((i, _)) => format!("{}\u{2026}", &l[..i]),
            None => l.replace('\t', "    "),
        };
        View { lines: text.lines().map(short).collect(), json: json.is_some(), text }
    }

    pub fn of(v: &Value) -> View {
        match v {
            Value::String(s) => View { lines: s.lines().map(String::from).collect(), json: false, text: s.clone() },
            v => View::new(v.to_string().as_bytes()),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Plain,
    Key,
    Text,
    Number,
    Word,
    Value,
}

/// Splits a line of JSON into colored runs. It also takes text that is not valid yet.
fn runs(line: &str) -> Vec<(&str, Kind)> {
    let b = line.as_bytes();
    let mut out: Vec<(&str, Kind)> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let from = i;
        let kind = match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i = (i + 1).min(b.len());
                while !line.is_char_boundary(i) {
                    i += 1;
                }
                if line[i..].trim_start().starts_with(':') { Kind::Key } else { Kind::Text }
            }
            b'0'..=b'9' | b'-' => {
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b"+-.".contains(&b[i])) {
                    i += 1;
                }
                Kind::Number
            }
            c if c.is_ascii_alphabetic() => {
                while i < b.len() && b[i].is_ascii_alphabetic() {
                    i += 1;
                }
                if ["true", "false", "null"].contains(&&line[from..i]) { Kind::Word } else { Kind::Plain }
            }
            _ => {
                i += 1;
                while !line.is_char_boundary(i) {
                    i += 1;
                }
                Kind::Plain
            }
        };
        push(&mut out, &line[from..i], kind);
    }
    out
}

/// Adds a run, with `{{name}}` in it as a run of its own.
fn push<'a>(out: &mut Vec<(&'a str, Kind)>, s: &'a str, kind: Kind) {
    if let Some(open) = s.find("{{")
        && let Some(len) = s[open..].find("}}")
    {
        let end = open + len + 2;
        for (part, k) in [(&s[..open], kind), (&s[open..end], Kind::Value)] {
            if !part.is_empty() {
                out.push((part, k));
            }
        }
        return push(out, &s[end..], kind);
    }
    if !s.is_empty() {
        out.push((s, kind));
    }
}

pub fn line_height(size: f32) -> f32 {
    (size * 1.45).round()
}

pub fn add(job: &mut LayoutJob, line: &str, json: bool, t: &Theme, size: f32) {
    let look = |c| TextFormat {
        font_id: font(W::Mono, size),
        color: c,
        line_height: Some(line_height(size)),
        ..TextFormat::default()
    };
    if !json {
        return job.append(line, 0.0, look(t.text));
    }
    for (s, k) in runs(line) {
        let c = match k {
            Kind::Plain => t.subtle,
            Kind::Key => t.text,
            Kind::Text => t.foam,
            Kind::Number => t.gold,
            Kind::Word => t.rose,
            Kind::Value => t.iris,
        };
        job.append(s, 0.0, look(t.readable(c, t.base)));
    }
}

/// The colored text of an editor.
pub fn job(text: &str, json: bool, t: &Theme, size: f32, width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    for line in text.split_inclusive('\n') {
        add(&mut job, line, json, t, size);
    }
    // An empty job has no height, and then the cursor has none.
    if text.is_empty() {
        add(&mut job, "", false, t, size);
    }
    job
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_cover_the_line_also_when_it_is_broken() {
        for line in [r#"  "a": [1, true, "x{{id}}y"],"#, r#""õ \"q\": -1.5e3 nul"#, "\"\\", "õ{{", "{{a}}{{b}}"] {
            assert_eq!(runs(line).iter().map(|r| r.0).collect::<String>(), line);
        }
        let r = runs(r#""id": "{{id}}""#);
        assert!(r[0].1 == Kind::Key && r.iter().any(|x| x.0 == "{{id}}" && x.1 == Kind::Value));
    }
}
