//! Reads an OpenAPI 3 file into a patch.

use serde_json::{Map, Value, json};

use crate::model::{Api, Body, BodyKind, Endpoint, Field, Param, Patch, Place, Reply, Server, ValueInfo};

const DEEP: usize = 5;

/// A file, or an address that starts with http.
pub fn load(from: &str) -> Result<Value, String> {
    let text = if from.starts_with("http://") || from.starts_with("https://") {
        let r = crate::http::Request {
            method: "GET".into(),
            url: from.into(),
            headers: vec![("Accept".into(), "application/json".into())],
            body: None,
        };
        let a = crate::http::send(&r, &mut Default::default())?;
        if a.status != 200 {
            return Err(format!("{from} answered {}", a.status));
        }
        String::from_utf8_lossy(&a.body).to_string()
    } else {
        std::fs::read_to_string(from).map_err(|e| format!("{from}: {e}"))?
    };
    serde_json::from_str(&text).map_err(|e| match text.trim_start().starts_with('{') {
        true => format!("{from} is not valid JSON: {e}"),
        false => format!("{from} is not JSON. Turn a YAML file into JSON first."),
    })
}

/// The patch for `old`. What OpenAPI does not know stays: cases, sources, and values to keep.
pub fn patch(doc: &Value, old: &Api, from: &str) -> Result<Patch, String> {
    if !doc["openapi"].as_str().is_some_and(|v| v.starts_with('3')) {
        return Err("This is not an OpenAPI 3 file.".into());
    }
    let (headers, values) = security(doc);
    let mut endpoints = Vec::new();
    for (path, item) in object(&doc["paths"]) {
        let item = resolve(doc, item);
        for method in ["get", "post", "put", "patch", "delete", "head", "options"] {
            let op = &item[method];
            if op.is_object() {
                endpoints.push(endpoint(doc, path, method, item, op, old));
            }
        }
    }
    if endpoints.is_empty() {
        return Err("The file has no paths.".into());
    }
    let origin = from.find("://").and_then(|i| from[i + 3..].find('/').map(|j| &from[..i + 3 + j]));
    let mut servers = Vec::new();
    for s in array(&doc["servers"]) {
        let url = text(&s["url"]);
        let url = match (url.starts_with('/'), origin) {
            (true, Some(o)) => format!("{o}{}", url.trim_end_matches('/')),
            _ => url,
        };
        if url.starts_with("http") {
            let name = text(&s["description"]);
            let host = crate::http::host(&url).to_string();
            let live = !["localhost", "127.0.0.1", ".test", "staging", "dev"].iter().any(|x| host.contains(x));
            servers.push(Server { name: if name.is_empty() { host } else { name }, url, live });
        }
    }
    if let (true, Some(o)) = (servers.is_empty(), origin) {
        servers.push(Server { name: "Local".into(), url: o.into(), live: false });
    }
    let about = text(&doc["info"]["description"]);
    let new = old.endpoints.is_empty();
    Ok(Patch {
        name: Some(text(&doc["info"]["title"])).filter(|n| new && !n.is_empty()),
        about: new.then(|| about.lines().next().unwrap_or("").to_string()),
        servers: (old.servers.is_empty() && !servers.is_empty()).then_some(servers),
        headers: (old.headers.is_empty() && !headers.is_empty()).then_some(headers),
        values: (old.values.is_empty() && !values.is_empty()).then_some(values),
        endpoints,
        ..Patch::default()
    })
}

fn security(doc: &Value) -> (std::collections::BTreeMap<String, String>, Vec<ValueInfo>) {
    let mut headers = std::collections::BTreeMap::new();
    for (_, s) in object(&doc["components"]["securitySchemes"]) {
        let s = resolve(doc, s);
        let bearer = s["scheme"].as_str().is_some_and(|x| x.eq_ignore_ascii_case("bearer"));
        match s["type"].as_str() {
            Some("http") if bearer => headers.insert("Authorization".to_string(), "Bearer {{token}}".to_string()),
            Some("oauth2" | "openIdConnect") => headers.insert("Authorization".into(), "Bearer {{token}}".into()),
            Some("apiKey") if s["in"] == "header" => headers.insert(text(&s["name"]), "{{apiKey}}".into()),
            _ => None,
        };
    }
    let values = headers
        .values()
        .flat_map(|h| crate::values::names(h))
        .map(|name| ValueInfo { name, secret: true, ..ValueInfo::default() })
        .collect();
    (headers, values)
}

fn endpoint(doc: &Value, path: &str, method: &str, item: &Value, op: &Value, old: &Api) -> Endpoint {
    let was = old.endpoint(&format!("{} {path}", method.to_uppercase()));
    let mut params: Vec<Param> = Vec::new();
    for p in array(&item["parameters"]).iter().chain(array(&op["parameters"])) {
        let p = resolve(doc, p);
        let place = match p["in"].as_str() {
            Some("path") => Place::Path,
            Some("header") => Place::Header,
            Some("query") => Place::Query,
            _ => continue,
        };
        let schema = resolve(doc, &p["schema"]);
        let name = text(&p["name"]);
        params.retain(|x| x.name != name);
        params.push(Param {
            name,
            place,
            kind: kind(schema),
            required: p["required"] == true,
            about: text(&p["description"]),
            example: [&p["example"], &schema["example"], &schema["default"]]
                .into_iter()
                .find(|v| !v.is_null())
                .cloned(),
            options: array(&schema["enum"]).to_vec(),
        });
    }
    let secured = if op["security"].is_array() { &op["security"] } else { &doc["security"] };
    let mut e = Endpoint {
        method: method.into(),
        path: path.into(),
        name: text(&op["summary"]).trim_end_matches('.').into(),
        group: op["tags"][0].as_str().unwrap_or("").into(),
        about: text(&op["description"]),
        auth: !array(secured).is_empty(),
        params,
        body: body(doc, resolve(doc, &op["requestBody"])),
        ..Endpoint::default()
    };
    for (status, r) in object(&op["responses"]) {
        let r = resolve(doc, r);
        let Ok(status) = status.parse() else { continue };
        let media = object(&r["content"]).next().map(|m| m.1);
        let example = media.map(|m| media_example(doc, m)).filter(|v| !v.is_null());
        e.responses.push(Reply { status, about: text(&r["description"]), example, ..Default::default() });
    }
    if let Some(w) = was {
        (e.source, e.cases, e.save) = (w.source.clone(), w.cases.clone(), w.save.clone());
        for (new, old) in [(&mut e.name, &w.name), (&mut e.about, &w.about), (&mut e.group, &w.group)] {
            if new.is_empty() {
                *new = old.clone();
            }
        }
        if e.body.is_none() {
            e.cases.iter_mut().for_each(|c| c.body = None);
        }
        let params = &e.params;
        e.cases.iter_mut().for_each(|c| c.params.retain(|n, _| params.iter().any(|p| p.name == *n)));
    }
    e
}

fn body(doc: &Value, b: &Value) -> Option<Body> {
    let (media, m) = object(&b["content"])
        .find(|(k, _)| k.contains("json"))
        .or_else(|| object(&b["content"]).next())
        .map(|(k, v)| (k.as_str(), v))?;
    let kind = match media {
        "application/x-www-form-urlencoded" => BodyKind::Form,
        "multipart/form-data" => BodyKind::Multipart,
        m if m.contains("json") => BodyKind::Json,
        _ => BodyKind::Text,
    };
    let mut fields = Vec::new();
    list_fields(doc, &m["schema"], "", 0, &mut fields);
    Some(Body { kind, fields, example: Some(media_example(doc, m)).filter(|v| !v.is_null()) })
}

fn media_example(doc: &Value, m: &Value) -> Value {
    if !m["example"].is_null() {
        return m["example"].clone();
    }
    if let Some((_, e)) = object(&m["examples"]).next() {
        return resolve(doc, e)["value"].clone();
    }
    example(doc, &m["schema"], 0)
}

fn resolve<'a>(doc: &'a Value, v: &'a Value) -> &'a Value {
    let mut v = v;
    for _ in 0..DEEP {
        match v["$ref"].as_str().and_then(|r| doc.pointer(r.trim_start_matches('#'))) {
            Some(to) => v = to,
            None => break,
        }
    }
    v
}

/// The properties and the required names, with those of `allOf`. Of `oneOf` and `anyOf` it takes the first.
fn shape(doc: &Value, schema: &Value, deep: usize) -> (Map<String, Value>, Vec<String>) {
    let s = resolve(doc, schema);
    let mut props = s["properties"].as_object().cloned().unwrap_or_default();
    let mut required: Vec<String> = array(&s["required"]).iter().map(text).collect();
    if deep < DEEP {
        let first = array(&s["oneOf"]).first().or(array(&s["anyOf"]).first());
        for part in array(&s["allOf"]).iter().chain(first) {
            let (p, r) = shape(doc, part, deep + 1);
            props.extend(p);
            required.extend(r);
        }
    }
    (props, required)
}

fn list_fields(doc: &Value, schema: &Value, before: &str, deep: usize, out: &mut Vec<Field>) {
    let s = resolve(doc, schema);
    if deep > DEEP {
        return;
    }
    if s["type"] == "array" {
        return list_fields(doc, &s["items"], &format!("{before}[]"), deep + 1, out);
    }
    let (props, required) = shape(doc, s, 0);
    for (name, p) in &props {
        let p = resolve(doc, p);
        let full = if before.is_empty() { name.clone() } else { format!("{before}.{name}") };
        out.push(Field {
            name: full.clone(),
            kind: kind(p),
            required: required.contains(name),
            about: text(&p["description"]),
            options: array(&p["enum"]).to_vec(),
        });
        list_fields(doc, p, &full, deep + 1, out);
    }
}

fn kind(s: &Value) -> String {
    // OpenAPI 3.1 writes a value that can be null as ["string", "null"].
    match &s["type"] {
        Value::Array(a) => a.iter().filter_map(Value::as_str).find(|t| *t != "null").unwrap_or("").into(),
        t => text(t),
    }
}

fn example(doc: &Value, schema: &Value, deep: usize) -> Value {
    let s = resolve(doc, schema);
    for v in [&s["example"], &s["default"], &s["examples"][0], &s["enum"][0], &s["const"]] {
        if !v.is_null() {
            return v.clone();
        }
    }
    let (props, _) = shape(doc, s, 0);
    if !props.is_empty() {
        if deep > DEEP {
            return json!({});
        }
        return Value::Object(props.iter().map(|(k, v)| (k.clone(), example(doc, v, deep + 1))).collect());
    }
    match (kind(s).as_str(), s["format"].as_str()) {
        ("integer", _) => s["minimum"].as_i64().unwrap_or(1).into(),
        ("number", _) => json!(1.5),
        ("boolean", _) => true.into(),
        ("array", _) if deep <= DEEP => json!([example(doc, &s["items"], deep + 1)]),
        ("array", _) => json!([]),
        ("object", _) => json!({}),
        ("string", Some("date")) => "2026-01-31".into(),
        ("string", Some("date-time")) => "2026-01-31T12:00:00Z".into(),
        ("string", Some("email")) => "mari@example.com".into(),
        ("string", Some("uuid")) => "3f2504e0-4f89-41d3-9a0c-0305e82c3301".into(),
        ("string", Some("uri" | "url")) => "https://example.com".into(),
        ("string", _) => "text".into(),
        _ => Value::Null,
    }
}

fn object(v: &Value) -> impl Iterator<Item = (&String, &Value)> {
    v.as_object().into_iter().flatten()
}

fn array(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_refs_and_keeps_what_an_agent_added() {
        let doc = json!({
            "openapi": "3.1.0",
            "info": {"title": "Shop"},
            "servers": [{"url": "/v1"}],
            "security": [{"b": []}],
            "components": {
                "securitySchemes": {"b": {"type": "http", "scheme": "bearer"}},
                "schemas": {
                    "Node": {"type": "object", "required": ["name"], "properties": {
                        "name": {"type": "string"}, "next": {"$ref": "#/components/schemas/Node"}}}
                }
            },
            "paths": {"/nodes/{id}": {
                "parameters": [{"name": "id", "in": "path", "required": true, "schema": {"type": ["integer", "null"]}}],
                "put": {"tags": ["Nodes"], "summary": "Change",
                    "requestBody": {"content": {"application/json": {"schema": {"$ref": "#/components/schemas/Node"}}}},
                    "responses": {"200": {"description": "Ok"}, "default": {"description": "?"}}}
            }}
        });
        let old: Api =
            serde_json::from_value(json!({"name": "X", "endpoints": [{"method": "PUT", "path": "/nodes/{id}",
            "source": "a.rs:1", "cases": [{"name": "c", "expect": 200, "params": {"id": 1, "old": 2}}]}]}))
            .unwrap();
        let p = patch(&doc, &old, "http://localhost:8000/openapi.json").unwrap();
        assert_eq!(p.servers.as_ref().unwrap()[0].url, "http://localhost:8000/v1");
        let e = &p.endpoints[0];
        assert_eq!((e.source.as_str(), e.auth, e.params[0].kind.as_str()), ("a.rs:1", true, "integer"));
        assert_eq!(e.cases[0].params.len(), 1);
        let b = e.body.as_ref().unwrap();
        assert!(b.fields[0].required && b.fields.iter().any(|f| f.name == "next.name"));
        assert_eq!(b.example.as_ref().unwrap()["next"]["name"], "text");
        let mut api = old;
        api.merge(p).unwrap();
        assert_eq!(api.endpoints.len(), 1);
    }
}
