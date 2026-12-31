//! Turns inputs into a request, sends it and keeps the values the answer leaves.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::Value;

use crate::http::{self, Answer, Jar, Request, encode};
use crate::model::{Api, BodyKind, Case, Endpoint, Flow, Place, Step};
use crate::values::{self, Values, fill, plain};

/// What a call sends, as the person edits it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Input {
    /// A param that is empty is not sent.
    pub params: BTreeMap<String, String>,
    pub body: String,
    pub auth: bool,
}

impl Input {
    /// The examples: required params and the body.
    pub fn of(e: &Endpoint) -> Input {
        Input::with(e, &BTreeMap::new(), None, None)
    }

    pub fn case(e: &Endpoint, c: &Case) -> Input {
        Input::with(e, &c.params, c.body.as_ref(), c.auth)
    }

    pub fn step(e: &Endpoint, s: &Step) -> Input {
        Input::with(e, &s.params, s.body.as_ref(), s.auth)
    }

    fn with(e: &Endpoint, set: &BTreeMap<String, Value>, body: Option<&Value>, auth: Option<bool>) -> Input {
        let mut params = BTreeMap::new();
        for p in &e.params {
            let example = || p.required.then(|| p.example.as_ref().or(p.options.first())).flatten();
            if let Some(v) = set.get(&p.name).or_else(example) {
                params.insert(p.name.clone(), plain(v));
            }
        }
        let body = match (&e.body, body) {
            (None, _) => String::new(),
            (Some(b), v) => match v.or(b.example.as_ref()) {
                None => String::new(),
                Some(Value::String(s)) if b.kind == BodyKind::Text => s.clone(),
                Some(v) => serde_json::to_string_pretty(v).unwrap_or_default(),
            },
        };
        Input { params, body, auth: auth.unwrap_or(e.auth) }
    }

    /// The names of all values this call uses.
    pub fn uses(&self, api: &Api) -> Vec<String> {
        let headers = api.headers.values().filter(|_| self.auth);
        let mut all: Vec<String> =
            self.params.values().chain([&self.body]).chain(headers).flat_map(|s| values::names(s)).collect();
        all.sort();
        all.dedup();
        all.retain(|n| n != values::RANDOM);
        all
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    /// Values that nobody has given yet.
    Values(Vec<String>),
    /// The login endpoint, by key and title, and the values it lacks.
    Login(String, String, Vec<String>),
    Params(Vec<String>),
    Body(String),
    Send(String),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Problem::Values(v) => write!(f, "No value for {}", v.join(", ")),
            Problem::Login(_, title, v) => write!(f, "{title} needs {} first", v.join(", ")),
            Problem::Params(v) => write!(f, "The path needs {}", v.join(", ")),
            Problem::Body(e) => write!(f, "The body is not valid JSON. {e}"),
            Problem::Send(e) => f.write_str(e),
        }
    }
}

/// The address with the params in it. Values stay as `{{name}}` when they are not set.
pub fn address(e: &Endpoint, input: &Input, base: &str, values: &Values) -> String {
    let mut url = format!("{}{}", base.trim_end_matches('/'), e.path);
    let mut query = Vec::new();
    for p in &e.params {
        let v = fill(input.params.get(&p.name).map_or("", String::as_str), values, false);
        if v.is_empty() {
            continue;
        }
        match p.place {
            Place::Path => url = url.replace(&format!("{{{}}}", p.name), &encode(&v)),
            Place::Query => query.push(format!("{}={}", encode(&p.name), encode(&v))),
            Place::Header => {}
        }
    }
    if query.is_empty() { url } else { format!("{url}?{}", query.join("&")) }
}

pub fn build(api: &Api, e: &Endpoint, input: &Input, base: &str, values: &Values) -> Result<Request, Problem> {
    let mut missing: Vec<String> = input.uses(api);
    missing.retain(|n| !values::missing(&format!("{{{{{n}}}}}"), values).is_empty());
    if !missing.is_empty() {
        return Err(Problem::Values(missing));
    }
    let param = |name: &str| fill(input.params.get(name).map_or("", String::as_str), values, false);
    let path = e.params.iter().filter(|p| p.place == Place::Path && param(&p.name).is_empty());
    let path: Vec<String> = path.map(|p| p.name.clone()).collect();
    if !path.is_empty() {
        return Err(Problem::Params(path));
    }
    let mut headers: Vec<(String, String)> = vec![("Accept".into(), "application/json, */*".into())];
    let mut set = |k: &str, v: String| {
        headers.retain(|h| !h.0.eq_ignore_ascii_case(k));
        headers.push((k.to_string(), v));
    };
    let mut body = None;
    if let Some(b) = &e.body
        && !input.body.trim().is_empty()
    {
        let (kind, bytes) = encode_body(b.kind, &input.body, values)?;
        set("Content-Type", kind);
        body = Some(bytes);
    }
    if input.auth {
        for (k, v) in &api.headers {
            set(k, fill(v, values, false));
        }
    }
    for p in e.params.iter().filter(|p| p.place == Place::Header) {
        let v = param(&p.name);
        if !v.is_empty() {
            set(&p.name, v);
        }
    }
    Ok(Request { method: e.method.clone(), url: address(e, input, base, values), headers, body })
}

/// The line and the reason of a JSON mistake.
pub fn json_error(text: &str, values: &Values) -> Option<String> {
    let e = serde_json::from_str::<Value>(&fill(text, values, true)).err()?;
    let what = e.to_string();
    let what = what.split(" at line ").next().unwrap_or("").to_string();
    Some(format!("Line {}: {what}", e.line()))
}

fn encode_body(kind: BodyKind, text: &str, values: &Values) -> Result<(String, Vec<u8>), Problem> {
    if kind == BodyKind::Text {
        return Ok(("text/plain; charset=utf-8".into(), fill(text, values, false).into_bytes()));
    }
    if let Some(e) = json_error(text, values) {
        return Err(Problem::Body(e));
    }
    let filled = fill(text, values, true);
    if kind == BodyKind::Json {
        return Ok(("application/json".into(), filled.into_bytes()));
    }
    let mut pairs = Vec::new();
    flatten("", &serde_json::from_str(&filled).unwrap_or_default(), &mut pairs);
    if kind == BodyKind::Form {
        let all: Vec<String> = pairs.iter().map(|(k, v)| format!("{}={}", encode(k), encode(v))).collect();
        return Ok(("application/x-www-form-urlencoded".into(), all.join("&").into_bytes()));
    }
    let edge = format!("roundtrip-{}", values::random());
    let mut out = Vec::new();
    for (k, v) in pairs {
        out.extend(format!("--{edge}\r\nContent-Disposition: form-data; name=\"{k}\"").bytes());
        match v.strip_prefix('@') {
            Some(file) => {
                let data = std::fs::read(file).map_err(|e| Problem::Send(format!("Cannot read {file}: {e}")))?;
                let name = file.rsplit('/').next().unwrap_or(file);
                let kind = mime(name);
                out.extend(format!("; filename=\"{name}\"\r\nContent-Type: {kind}\r\n\r\n").bytes());
                out.extend(data);
            }
            None => out.extend(format!("\r\n\r\n{v}").bytes()),
        }
        out.extend(b"\r\n");
    }
    out.extend(format!("--{edge}--\r\n").bytes());
    Ok((format!("multipart/form-data; boundary={edge}"), out))
}

fn mime(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or("").to_lowercase().as_str() {
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "csv" => "text/csv",
        "txt" => "text/plain",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
}

fn flatten(name: &str, v: &Value, out: &mut Vec<(String, String)>) {
    match v {
        Value::Object(o) => {
            for (k, v) in o {
                let name = if name.is_empty() { k.clone() } else { format!("{name}[{k}]") };
                flatten(&name, v, out);
            }
        }
        Value::Array(a) => a.iter().for_each(|v| flatten(name, v, out)),
        v => out.push((name.to_string(), plain(v))),
    }
}

/// The same request for a terminal.
pub fn curl(r: &Request) -> String {
    let quote = |s: &str| format!("'{}'", s.replace('\'', "'\\''"));
    let mut out = format!("curl -X {} {}", r.method, quote(&r.url));
    for (k, v) in r.headers.iter().filter(|h| h.0 != "Accept") {
        out.push_str(&format!(" \\\n  -H {}", quote(&format!("{k}: {v}"))));
    }
    if let Some(b) = &r.body {
        out.push_str(&format!(" \\\n  --data-raw {}", quote(&String::from_utf8_lossy(b))));
    }
    out
}

/// The values and cookies that calls share.
#[derive(Clone, Debug, Default)]
pub struct Session {
    pub values: Values,
    pub jar: Jar,
    /// Calls the login endpoint when a header lacks its value.
    pub sign_in: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Done {
    pub request: Request,
    pub answer: Answer,
    /// The values the answer gave, by name.
    pub saved: Values,
}

pub fn passes(expect: Option<u16>, status: u16) -> bool {
    expect.map_or(status < 400, |e| e == status)
}

fn sign_in(api: &Api, e: &Endpoint, base: &str, session: &mut Session) -> Result<(), Problem> {
    let lacks = api.header_values().into_iter().find(|n| session.values.get(n).is_none_or(|v| plain(v).is_empty()));
    let Some(login) = lacks.and_then(|n| api.filler(&n, &e.key())).filter(|l| !l.auth) else { return Ok(()) };
    match call(api, login, &Input::of(login), base, &BTreeMap::new(), session) {
        Ok(d) if d.answer.status >= 400 => {
            Err(Problem::Send(format!("{} answered {}, so nobody is signed in.", login.title(), d.answer.status)))
        }
        Err(Problem::Values(v)) => Err(Problem::Login(login.key(), login.title().into(), v)),
        Err(e) => Err(e),
        Ok(_) => Ok(()),
    }
}

/// Sends one call. `save` comes from a flow step, on top of what the endpoint saves.
pub fn call(
    api: &Api,
    e: &Endpoint,
    input: &Input,
    base: &str,
    save: &BTreeMap<String, String>,
    session: &mut Session,
) -> Result<Done, Problem> {
    if session.sign_in && input.auth {
        sign_in(api, e, base, session)?;
    }
    let request = build(api, e, input, base, &session.values)?;
    let answer = http::send(&request, &mut session.jar).map_err(Problem::Send)?;
    let mut saved = Values::new();
    if answer.status < 400 {
        let body: Value = serde_json::from_slice(&answer.body).unwrap_or_default();
        for (name, from) in e.save.iter().chain(save) {
            let v = match from.split_once('.') {
                Some(("header", h)) => answer.header(h).map(Value::from),
                Some(("cookie", c)) => session.jar.get(&request.url, c).map(Value::from),
                Some(("body", path)) => values::at(&body, path).cloned(),
                _ if from == "body" => Some(body.clone()),
                _ => values::at(&body, from).cloned(),
            };
            if let Some(v) = v.filter(|v| !v.is_null()) {
                saved.insert(name.clone(), v);
            }
        }
    }
    session.values.extend(saved.clone());
    Ok(Done { request, answer, saved })
}

/// Runs the steps in order and stops at the first one that does not go as expected.
/// `on` hears about each step twice: before it (None) and after it.
pub fn flow(
    api: &Api,
    flow: &Flow,
    base: &str,
    session: &mut Session,
    cancel: &AtomicBool,
    mut on: impl FnMut(usize, Option<&Result<Done, Problem>>),
) -> bool {
    for (i, s) in flow.steps.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        on(i, None);
        let r = match api.endpoint(&s.call) {
            Some(e) => call(api, e, &Input::step(e, s), base, &s.save, session),
            None => Err(Problem::Send(format!("There is no endpoint {}", s.call))),
        };
        on(i, Some(&r));
        if !r.is_ok_and(|d| passes(s.expect, d.answer.status)) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn endpoint() -> Endpoint {
        serde_json::from_value(json!({
            "method": "POST", "path": "/a/{id}", "auth": true,
            "params": [
                {"name": "id", "in": "path", "required": true, "example": 5},
                {"name": "q", "in": "query", "example": "not sent"},
                {"name": "X-Shop", "in": "header"},
            ],
            "body": {"type": "json", "example": {"n": "{{n}}"}},
        }))
        .unwrap()
    }

    #[test]
    fn builds_the_request_and_names_what_is_missing() {
        let api = Api { headers: [("Authorization".into(), "Bearer {{token}}".into())].into(), ..Api::default() };
        let e = endpoint();
        let mut input = Input::of(&e);
        let mut v = Values::new();
        assert_eq!(build(&api, &e, &input, "http://x", &v), Err(Problem::Values(vec!["n".into(), "token".into()])));
        v.extend([("n".into(), json!(3)), ("token".into(), json!("t"))]);
        input.params.insert("q".into(), "a b&c".into());
        let r = build(&api, &e, &input, "http://x/", &v).unwrap();
        assert_eq!(r.url, "http://x/a/5?q=a%20b%26c");
        assert_eq!(r.headers.last().unwrap(), &("Authorization".to_string(), "Bearer t".to_string()));
        let sent: Value = serde_json::from_slice(&r.body.unwrap()).unwrap();
        assert_eq!(sent, json!({"n": 3}));
        input.params.insert("id".into(), String::new());
        assert_eq!(build(&api, &e, &input, "http://x", &v), Err(Problem::Params(vec!["id".into()])));
    }

    #[test]
    fn forms_and_curl() {
        let v = Values::new();
        let (kind, body) = encode_body(BodyKind::Form, r#"{"a":{"b":1},"c":["x","y z"]}"#, &v).unwrap();
        assert_eq!((kind.as_str(), &body[..]), ("application/x-www-form-urlencoded", &b"a%5Bb%5D=1&c=x&c=y%20z"[..]));
        assert!(encode_body(BodyKind::Json, "{\n\"a\":}", &v).is_err());
        let r =
            Request { method: "POST".into(), url: "http://x".into(), headers: vec![], body: Some(b"it's".to_vec()) };
        assert_eq!(curl(&r), "curl -X POST 'http://x' \\\n  --data-raw 'it'\\''s'");
    }
}
