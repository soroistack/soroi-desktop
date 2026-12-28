//! `{{name}}` in inputs, and the values that answers leave behind.

use std::collections::BTreeMap;

use serde_json::Value;

pub type Values = BTreeMap<String, Value>;

/// New for every call, and the same in all steps of one flow run.
pub const RANDOM: &str = "$random";

pub fn random() -> Value {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    Value::from(10_000_000 + (nanos / 1000 % 90_000_000) as u64)
}

fn is_name(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || "_-.$".contains(c))
}

/// The text split at its placeholders: plain text, then the name after it.
fn parts(text: &str) -> Vec<(&str, Option<&str>)> {
    let mut out = Vec::new();
    let (mut from, mut look) = (0, 0);
    while let Some(open) = text[look..].find("{{").map(|i| i + look) {
        let Some(close) = text[open..].find("}}").map(|i| i + open) else { break };
        let name = text[open + 2..close].trim();
        if is_name(name) {
            out.push((&text[from..open], Some(name)));
            from = close + 2;
            look = from;
        } else {
            look = open + 1;
        }
    }
    out.push((&text[from..], None));
    out
}

pub fn names(text: &str) -> Vec<String> {
    parts(text).into_iter().filter_map(|p| p.1).map(String::from).collect()
}

pub fn plain(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        v => v.to_string(),
    }
}

fn is_set(v: Option<&Value>) -> bool {
    v.is_some_and(|v| !matches!(v, Value::Null) && v.as_str() != Some(""))
}

pub fn missing(text: &str, values: &Values) -> Vec<String> {
    names(text).into_iter().filter(|n| !is_set(values.get(n))).collect()
}

/// Puts the values in. In JSON a number that stands alone in quotes loses them: `"{{id}}"` becomes `118`.
pub fn fill(text: &str, values: &Values, json: bool) -> String {
    let mut out = String::new();
    let mut skip_quote = false;
    let all = parts(text);
    for (i, (plain_text, name)) in all.iter().enumerate() {
        out.push_str(if skip_quote { &plain_text[1..] } else { plain_text });
        skip_quote = false;
        let Some(name) = name else { break };
        match values.get(*name) {
            None => out.push_str(&format!("{{{{{name}}}}}")),
            Some(v) if json => {
                if !v.is_string() && out.ends_with('"') && all[i + 1].0.starts_with('"') {
                    out.pop();
                    skip_quote = true;
                    out.push_str(&v.to_string());
                } else {
                    let quoted = Value::String(plain(v)).to_string();
                    out.push_str(&quoted[1..quoted.len() - 1]);
                }
            }
            Some(v) => out.push_str(&plain(v)),
        }
    }
    out
}

/// `data.items[0].id` in a JSON value.
pub fn at<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    let mut v = root;
    for part in path.split('.').filter(|p| !p.is_empty()) {
        let (name, rest) = part.split_at(part.find('[').unwrap_or(part.len()));
        if !name.is_empty() {
            v = match v {
                Value::Array(a) => a.get(name.parse::<usize>().ok()?)?,
                v => v.get(name)?,
            };
        }
        for i in rest.split('[').skip(1) {
            v = v.get(i.trim_end_matches(']').parse::<usize>().ok()?)?;
        }
    }
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fills_text_and_json() {
        let v: Values = [("id".into(), json!(118)), ("name".into(), json!("A \"B\""))].into();
        assert_eq!(fill("/x/{{ id }}?n={{name}}", &v, false), "/x/118?n=A \"B\"");
        let body = r#"{"id":"{{id}}","s":"no {{id}}","n":"{{name}}","o":{"a":{}}}"#;
        let out: Value = serde_json::from_str(&fill(body, &v, true)).unwrap();
        assert_eq!(out, json!({"id": 118, "s": "no 118", "n": "A \"B\"", "o": {"a": {}}}));
        assert_eq!(missing("{{id}} {{nope}} {{}}", &v), ["nope"]);
        assert_eq!(fill("{{nope}} {{ {{id}}", &v, false), "{{nope}} {{ 118");
    }

    #[test]
    fn finds_a_value_by_path() {
        let v = json!({"data": {"items": [{"id": 7}, {"id": 8}]}});
        assert_eq!(at(&v, "data.items[1].id"), Some(&json!(8)));
        assert_eq!(at(&v, "data.items.0.id"), Some(&json!(7)));
        assert_eq!(at(&v, ""), Some(&v));
        assert_eq!(at(&v, "data.nope.id"), None);
    }
}
