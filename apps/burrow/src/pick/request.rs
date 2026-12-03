//! What an app asks the picker for, and what it gets back. The portal service sends it to the picker as JSON.

use std::path::PathBuf;

use serde_json::{Value, json};

use super::filter::Filter;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Open,
    Folder,
    Save,
    /// Several files with fixed names, saved in one folder.
    SaveMany,
}

impl Mode {
    pub fn key(self) -> &'static str {
        match self {
            Mode::Open => "open",
            Mode::Folder => "folder",
            Mode::Save => "save",
            Mode::SaveMany => "save-many",
        }
    }

    fn from_key(k: &str) -> Option<Mode> {
        [Mode::Open, Mode::Folder, Mode::Save, Mode::SaveMany].into_iter().find(|m| m.key() == k)
    }

    pub fn saves(self) -> bool {
        matches!(self, Mode::Save | Mode::SaveMany)
    }

    /// True when the answer is a folder, so files are left out.
    pub fn picks_folder(self) -> bool {
        matches!(self, Mode::Folder | Mode::SaveMany)
    }
}

/// An extra control that the app adds to the picker. No options means a checkbox.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    pub id: String,
    pub label: String,
    pub options: Vec<(String, String)>,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    pub mode: Mode,
    pub multiple: bool,
    pub title: String,
    pub accept: String,
    /// The window that asks, as the portal names it.
    pub parent: String,
    pub folder: Option<PathBuf>,
    pub name: String,
    pub names: Vec<String>,
    pub filters: Vec<Filter>,
    pub filter: usize,
    pub choices: Vec<Choice>,
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

fn list<T>(v: &Value, f: impl Fn(&Value) -> T) -> Vec<T> {
    v.as_array().map(|a| a.iter().map(f).collect()).unwrap_or_default()
}

fn strings(v: &Value) -> Vec<String> {
    list(v, |x| x.as_str().unwrap_or_default().to_string())
}

impl Request {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn to_json(&self) -> String {
        json!({
            "mode": self.mode.key(),
            "multiple": self.multiple,
            "title": self.title,
            "accept": self.accept,
            "parent": self.parent,
            // A URI keeps folder names that are not UTF-8.
            "folder": self.folder.as_deref().map(crate::fs::uri),
            "name": self.name,
            "names": self.names,
            "filters": self.filters.iter().map(|f| json!({ "name": f.name, "globs": f.globs, "mimes": f.mimes })).collect::<Vec<_>>(),
            "filter": self.filter,
            "choices": self.choices.iter().map(|c| json!({ "id": c.id, "label": c.label, "options": c.options, "value": c.value })).collect::<Vec<_>>(),
        })
        .to_string()
    }

    pub fn from_json(s: &str) -> Result<Request, String> {
        let v: Value = serde_json::from_str(s).map_err(|e| format!("bad request: {e}"))?;
        let mode = v["mode"].as_str().unwrap_or("open");
        let pair = |x: &Value| (x[0].as_str().unwrap_or_default().to_string(), x[1].as_str().unwrap_or_default().to_string());
        Ok(Request {
            mode: Mode::from_key(mode).ok_or(format!("unknown mode {mode}"))?,
            multiple: v["multiple"].as_bool().unwrap_or(false),
            title: text(&v, "title"),
            accept: text(&v, "accept"),
            parent: text(&v, "parent"),
            folder: v["folder"].as_str().map(|s| crate::fs::from_uri(s).unwrap_or_else(|| PathBuf::from(s))),
            name: text(&v, "name"),
            names: strings(&v["names"]),
            filters: list(&v["filters"], |f| Filter { name: text(f, "name"), globs: strings(&f["globs"]), mimes: strings(&f["mimes"]) }),
            filter: v["filter"].as_u64().unwrap_or(0) as usize,
            choices: list(&v["choices"], |c| Choice { id: text(c, "id"), label: text(c, "label"), options: list(&c["options"], pair), value: text(c, "value") }),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    pub uris: Vec<String>,
    pub filter: Option<usize>,
    pub choices: Vec<(String, String)>,
}

impl Answer {
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn to_json(&self) -> String {
        json!({ "uris": self.uris, "filter": self.filter, "choices": self.choices }).to_string()
    }

    /// `None` when the picker closed without an answer.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn from_json(s: &str) -> Option<Answer> {
        let v: Value = serde_json::from_str(s.trim()).ok()?;
        let pair = |x: &Value| (x[0].as_str().unwrap_or_default().to_string(), x[1].as_str().unwrap_or_default().to_string());
        Some(Answer { uris: strings(&v["uris"]), filter: v["filter"].as_u64().map(|n| n as usize), choices: list(&v["choices"], pair) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_and_answers_round_trip() {
        let r = Request {
            mode: Mode::Save,
            multiple: true,
            title: "Save image".into(),
            accept: "Save".into(),
            parent: "wayland:abc".into(),
            folder: Some("/tmp/a b".into()),
            name: "x.png".into(),
            names: vec!["a".into(), "b".into()],
            filters: vec![Filter { name: "Images".into(), globs: vec!["*.png".into()], mimes: vec!["image/*".into()] }],
            filter: 0,
            choices: vec![Choice { id: "enc".into(), label: "Encoding".into(), options: vec![("u".into(), "UTF-8".into())], value: "u".into() }],
        };
        assert_eq!(Request::from_json(&r.to_json()), Ok(r));
        let a = Answer { uris: vec!["file:///x".into()], filter: Some(1), choices: vec![("enc".into(), "u".into())] };
        assert_eq!(Answer::from_json(&a.to_json()), Some(a));
        assert_eq!(Answer::from_json(""), None);
        assert!(Request::from_json(r#"{"mode":"print"}"#).is_err());
    }
}
