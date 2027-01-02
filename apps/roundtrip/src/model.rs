//! The description of an API. guide.md documents the format for agents.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

fn empty<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Api {
    pub name: String,
    #[serde(skip_serializing_if = "empty")]
    pub about: String,
    /// The main checkout of the project. Empty for the demo.
    #[serde(skip_serializing_if = "empty")]
    pub folder: String,
    #[serde(skip_serializing_if = "empty")]
    pub watch: Vec<String>,
    #[serde(skip_serializing_if = "empty")]
    pub servers: Vec<Server>,
    #[serde(skip_serializing_if = "empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "empty")]
    pub values: Vec<ValueInfo>,
    #[serde(skip_serializing_if = "empty")]
    pub endpoints: Vec<Endpoint>,
    #[serde(skip_serializing_if = "empty")]
    pub flows: Vec<Flow>,
    /// The versions of each file that the description covers.
    #[serde(skip_serializing_if = "empty")]
    pub known: BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Server {
    pub name: String,
    pub url: String,
    /// It has real users, so only reads go there without a question.
    #[serde(skip_serializing_if = "empty")]
    pub live: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ValueInfo {
    pub name: String,
    #[serde(skip_serializing_if = "empty")]
    pub about: String,
    #[serde(skip_serializing_if = "empty")]
    pub secret: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Endpoint {
    pub method: String,
    pub path: String,
    #[serde(skip_serializing_if = "empty")]
    pub name: String,
    #[serde(skip_serializing_if = "empty")]
    pub group: String,
    #[serde(skip_serializing_if = "empty")]
    pub about: String,
    #[serde(skip_serializing_if = "empty")]
    pub source: String,
    #[serde(skip_serializing_if = "empty")]
    pub auth: bool,
    #[serde(skip_serializing_if = "empty")]
    pub params: Vec<Param>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<Body>,
    #[serde(skip_serializing_if = "empty")]
    pub responses: Vec<Reply>,
    #[serde(skip_serializing_if = "empty")]
    pub cases: Vec<Case>,
    #[serde(skip_serializing_if = "empty")]
    pub save: BTreeMap<String, String>,
}

impl Endpoint {
    pub fn key(&self) -> String {
        format!("{} {}", self.method, self.path)
    }

    pub fn title(&self) -> &str {
        if self.name.is_empty() { &self.path } else { &self.name }
    }

    /// The file of `source`, without the line.
    pub fn file(&self) -> &str {
        match self.source.rsplit_once(':') {
            Some((file, line)) if line.parse::<u32>().is_ok() => file,
            _ => &self.source,
        }
    }

    /// A call that changes nothing on the server.
    pub fn reads(&self) -> bool {
        matches!(self.method.as_str(), "GET" | "HEAD" | "OPTIONS")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    Path,
    #[default]
    Query,
    Header,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Param {
    pub name: String,
    #[serde(rename = "in")]
    pub place: Place,
    #[serde(rename = "type", skip_serializing_if = "empty")]
    pub kind: String,
    #[serde(skip_serializing_if = "empty")]
    pub required: bool,
    #[serde(skip_serializing_if = "empty")]
    pub about: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub example: Option<Value>,
    #[serde(skip_serializing_if = "empty")]
    pub options: Vec<Value>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BodyKind {
    #[default]
    Json,
    Form,
    Multipart,
    Text,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Body {
    #[serde(rename = "type")]
    pub kind: BodyKind,
    #[serde(skip_serializing_if = "empty")]
    pub fields: Vec<Field>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub example: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Field {
    pub name: String,
    #[serde(rename = "type", skip_serializing_if = "empty")]
    pub kind: String,
    #[serde(skip_serializing_if = "empty")]
    pub required: bool,
    #[serde(skip_serializing_if = "empty")]
    pub about: String,
    #[serde(skip_serializing_if = "empty")]
    pub options: Vec<Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Reply {
    pub status: u16,
    #[serde(skip_serializing_if = "empty")]
    pub about: String,
    #[serde(skip_serializing_if = "empty")]
    pub fields: Vec<Field>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub example: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Case {
    pub name: String,
    #[serde(skip_serializing_if = "empty")]
    pub about: String,
    #[serde(skip_serializing_if = "empty")]
    pub params: BTreeMap<String, Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth: Option<bool>,
    pub expect: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Flow {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "empty")]
    pub about: String,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Step {
    pub call: String,
    #[serde(skip_serializing_if = "empty")]
    pub note: String,
    #[serde(skip_serializing_if = "empty")]
    pub params: BTreeMap<String, Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expect: Option<u16>,
    #[serde(skip_serializing_if = "empty")]
    pub save: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "empty")]
    pub inside: Vec<Hop>,
}

/// What the handler of a step does before it answers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Hop {
    pub to: String,
    pub does: String,
}

/// What `--save` takes: only the parts that changed.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Patch {
    pub name: Option<String>,
    pub about: Option<String>,
    pub watch: Option<Vec<String>>,
    pub servers: Option<Vec<Server>>,
    pub headers: Option<BTreeMap<String, String>>,
    pub values: Option<Vec<ValueInfo>>,
    pub endpoints: Vec<Endpoint>,
    pub flows: Vec<Flow>,
    pub remove: Vec<String>,
    pub seen: Vec<String>,
}

const METHODS: [&str; 7] = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

impl Api {
    pub fn endpoint(&self, key: &str) -> Option<&Endpoint> {
        self.endpoints.iter().find(|e| e.key() == key)
    }

    pub fn flow(&self, id: &str) -> Option<&Flow> {
        self.flows.iter().find(|f| f.id == id)
    }

    /// The values that sign a call in.
    pub fn header_values(&self) -> Vec<String> {
        self.headers.values().flat_map(|h| crate::values::names(h)).collect()
    }

    /// Another endpoint that fills a value.
    pub fn filler(&self, value: &str, not: &str) -> Option<&Endpoint> {
        self.endpoints.iter().find(|e| e.save.contains_key(value) && e.key() != not)
    }

    /// Adds the patch. Returns every mistake at once, and then the API must not be stored.
    pub fn merge(&mut self, p: Patch) -> Result<(), Vec<String>> {
        let mut bad = Vec::new();
        for (to, from) in [(&mut self.name, p.name), (&mut self.about, p.about)] {
            if let Some(v) = from {
                *to = v;
            }
        }
        if let Some(v) = p.watch {
            self.watch = v;
        }
        if let Some(v) = p.servers {
            for s in &v {
                if s.name.is_empty() || !(s.url.starts_with("http://") || s.url.starts_with("https://")) {
                    bad.push(format!(
                        "server \"{}\" needs a name and a url that starts with http:// or https://",
                        s.name
                    ));
                }
            }
            self.servers = v;
        }
        if let Some(v) = p.headers {
            self.headers = v;
        }
        if let Some(v) = p.values {
            self.values = v;
        }
        for r in &p.remove {
            let r = key(r);
            let before = (self.endpoints.len(), self.flows.len());
            self.endpoints.retain(|e| e.key() != r);
            self.flows.retain(|f| f.id != r);
            if before == (self.endpoints.len(), self.flows.len()) {
                bad.push(format!("remove: there is no endpoint or flow \"{r}\""));
            }
        }
        for mut e in p.endpoints {
            tidy(&mut e, &mut bad);
            match self.endpoints.iter_mut().find(|x| x.key() == e.key()) {
                Some(old) => *old = e,
                None => self.endpoints.push(e),
            }
        }
        for mut f in p.flows {
            for s in &mut f.steps {
                s.call = key(&s.call);
            }
            if f.id.is_empty() || f.name.is_empty() || f.steps.is_empty() {
                bad.push(format!("flow \"{}\" needs id, name and steps", f.id));
            }
            match self.flows.iter_mut().find(|x| x.id == f.id) {
                Some(old) => *old = f,
                None => self.flows.push(f),
            }
        }
        for f in &self.flows {
            for (i, s) in f.steps.iter().enumerate() {
                let at = format!("flow \"{}\" step {}", f.id, i + 1);
                match self.endpoint(&s.call) {
                    None => bad.push(format!("{at}: there is no endpoint \"{}\"", s.call)),
                    Some(e) => check_params(&at, e, &s.params, &mut bad),
                }
            }
        }
        if bad.is_empty() { Ok(()) } else { Err(bad) }
    }
}

/// "post orders/:id" becomes "POST /orders/{id}". A flow id stays as it is.
pub fn key(s: &str) -> String {
    match s.trim().split_once(char::is_whitespace) {
        Some((m, p)) if METHODS.contains(&m.to_uppercase().as_str()) => {
            format!("{} {}", m.to_uppercase(), clean_path(p.trim()))
        }
        _ => s.trim().to_string(),
    }
}

fn clean_path(p: &str) -> String {
    let parts = p.trim_start_matches('/').split('/').map(|x| match x.strip_prefix(':') {
        Some(name) if !name.is_empty() => format!("{{{name}}}"),
        _ => x.to_string(),
    });
    format!("/{}", parts.collect::<Vec<_>>().join("/"))
}

/// The names in `{}` of a path.
pub fn path_params(path: &str) -> Vec<String> {
    path.split('{').skip(1).filter_map(|s| s.split_once('}')).map(|(n, _)| n.to_string()).collect()
}

fn tidy(e: &mut Endpoint, bad: &mut Vec<String>) {
    e.method = e.method.to_uppercase();
    e.path = clean_path(&e.path);
    let at = e.key();
    if !METHODS.contains(&e.method.as_str()) {
        bad.push(format!("{at}: method must be one of {}", METHODS.join(", ")));
    }
    let named = path_params(&e.path);
    for (i, name) in named.iter().enumerate() {
        match e.params.iter_mut().find(|p| p.name == *name) {
            Some(p) => (p.place, p.required) = (Place::Path, true),
            None => {
                let p = Param { name: name.clone(), place: Place::Path, required: true, ..Param::default() };
                e.params.insert(i.min(e.params.len()), p);
            }
        }
    }
    let mut seen = Vec::new();
    for p in &e.params {
        if p.name.is_empty() || seen.contains(&&p.name) {
            bad.push(format!("{at}: param \"{}\" has no name or is there twice", p.name));
        }
        if p.place == Place::Path && !named.contains(&p.name) {
            bad.push(format!("{at}: param \"{}\" is not in the path", p.name));
        }
        seen.push(&p.name);
    }
    for c in &e.cases {
        let at = format!("{at} case \"{}\"", c.name);
        if c.name.is_empty() || c.expect == 0 {
            bad.push(format!("{at} needs name and expect"));
        }
        if c.body.is_some() && e.body.is_none() {
            bad.push(format!("{at} has a body, but the endpoint has none"));
        }
        check_params(&at, e, &c.params, bad);
    }
}

fn check_params(at: &str, e: &Endpoint, params: &BTreeMap<String, Value>, bad: &mut Vec<String>) {
    for name in params.keys().filter(|n| !e.params.iter().any(|p| p.name == **n)) {
        bad.push(format!("{at}: {} has no param \"{name}\"", e.key()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The guide is what agents learn the format from, so its example must be right.
    #[test]
    fn the_guide_example_is_valid() {
        let guide = include_str!("guide.md");
        let json = guide.split("```json").nth(1).unwrap().split("```").next().unwrap();
        let mut patch: Patch = serde_json::from_str(json).unwrap();
        patch.remove.clear();
        let mut api = Api::default();
        api.merge(patch).unwrap();
        assert_eq!(api.flows[0].steps[0].inside.len(), 2);
    }

    #[test]
    fn merge_replaces_by_key_and_names_every_mistake() {
        let patch = |s: &str| serde_json::from_str::<Patch>(s).unwrap();
        let mut api = Api::default();
        api.merge(patch(r#"{"endpoints":[{"method":"get","path":"users/:id"},{"method":"GET","path":"/a"}]}"#))
            .unwrap();
        api.merge(patch(r#"{"endpoints":[{"method":"GET","path":"/users/{id}","name":"One"}],"remove":["get /a"]}"#))
            .unwrap();
        assert_eq!(api.endpoints.len(), 1);
        assert_eq!((api.endpoints[0].name.as_str(), api.endpoints[0].params[0].place), ("One", Place::Path));
        let bad = patch(
            r#"{"flows":[{"id":"f","name":"F","steps":[{"call":"GET /nope"},{"call":"GET /users/:id","params":{"x":1}}]}]}"#,
        );
        assert_eq!(api.merge(bad).unwrap_err().len(), 2);
    }
}
