//! The files of the projects, one folder each:
//!
//! - `api.json`: the description. Agents write it.
//! - `local.json`: the person's servers, values, inputs and cases. It can hold passwords and never leaves this computer.
//! - `calls.json`: the last calls.

use std::collections::BTreeMap;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::SystemTime;

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::model::{Api, Case, Patch, Server};
use crate::run::{Done, Input, Problem};
use crate::values::Values;

const CALLS: usize = 40;
/// Longer answers are cut in calls.json.
const KEEP_BODY: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub struct Store {
    pub root: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Local {
    /// The name of the server that calls go to.
    pub server: String,
    /// Servers of the person. One with the name of a described server stands in for it.
    pub servers: Vec<Server>,
    /// By server name: the token of one server is no use on another.
    pub values: BTreeMap<String, Values>,
    /// The person's own cases, by endpoint.
    pub cases: BTreeMap<String, Vec<Case>>,
    /// Inputs that were typed, by endpoint.
    pub drafts: BTreeMap<String, Draft>,
    /// The endpoint or flow that was open.
    pub at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Draft {
    pub params: BTreeMap<String, String>,
    pub body: String,
    pub auth: bool,
}

impl From<&Input> for Draft {
    fn from(i: &Input) -> Draft {
        Draft { params: i.params.clone(), body: i.body.clone(), auth: i.auth }
    }
}

impl From<&Draft> for Input {
    fn from(d: &Draft) -> Input {
        Input { params: d.params.clone(), body: d.body.clone(), auth: d.auth }
    }
}

impl Local {
    pub fn all_servers(&self, api: &Api) -> Vec<Server> {
        let own = |s: &Server| self.servers.iter().find(|x| x.name == s.name).unwrap_or(s).clone();
        let mut all: Vec<Server> = api.servers.iter().map(own).collect();
        all.extend(self.servers.iter().filter(|s| !api.servers.iter().any(|x| x.name == s.name)).cloned());
        all
    }

    /// The picked server, else the first one.
    pub fn current(&self, api: &Api) -> Option<Server> {
        let all = self.all_servers(api);
        all.iter().find(|s| s.name == self.server).or(all.first()).cloned()
    }

    pub fn values_of(&self, server: &str) -> Values {
        self.values.get(server).cloned().unwrap_or_default()
    }
}

/// One call, as calls.json keeps it. Secret values are not in it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Call {
    /// It never left this computer, so there is nothing to keep.
    #[serde(skip)]
    pub unsent: bool,
    pub at: i64,
    pub key: String,
    pub server: String,
    /// The flow or case it was a part of.
    pub part_of: String,
    pub url: String,
    pub sent: String,
    pub expect: Option<u16>,
    pub status: u16,
    pub ms: u64,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub error: String,
}

impl Call {
    pub fn new(key: &str, server: &str, part_of: &str, expect: Option<u16>, r: &Result<Done, Problem>) -> Call {
        let mut c = Call {
            at: crate::format::now(),
            key: key.into(),
            server: server.into(),
            part_of: part_of.into(),
            expect,
            ..Call::default()
        };
        match r {
            Ok(d) => {
                c.url = d.request.url.clone();
                c.sent = text(d.request.body.as_deref().unwrap_or_default());
                c.status = d.answer.status;
                c.ms = d.answer.ms;
                c.headers = d.answer.headers.clone();
                for h in c.headers.iter_mut().filter(|h| h.0.eq_ignore_ascii_case("set-cookie")) {
                    h.1 = format!("{}=\u{2026}", h.1.split('=').next().unwrap_or(""));
                }
                c.body = text(&d.answer.body);
            }
            Err(e) => {
                c.error = e.to_string();
                c.unsent = !matches!(e, Problem::Send(_));
            }
        }
        c
    }

    /// Puts `{{name}}` in the place of secret values.
    pub fn hide(&mut self, api: &Api, values: &Values) {
        for v in api.values.iter().filter(|v| v.secret) {
            let Some(secret) = values.get(&v.name).map(crate::values::plain).filter(|s| s.len() >= 4) else { continue };
            let name = format!("{{{{{}}}}}", v.name);
            let escaped = serde_json::Value::from(secret.as_str()).to_string();
            let escaped = &escaped[1..escaped.len() - 1];
            for s in [&mut self.url, &mut self.sent, &mut self.body, &mut self.error] {
                *s = s.replace(&secret, &name).replace(escaped, &name).replace(&crate::http::encode(&secret), &name);
            }
            for h in &mut self.headers {
                h.1 = h.1.replace(&secret, &name);
            }
        }
    }
}

fn text(b: &[u8]) -> String {
    let cut = &b[..b.len().min(KEEP_BODY)];
    match std::str::from_utf8(cut) {
        Ok(s) => s.to_string(),
        // The cut can go through a letter.
        Err(e) if e.valid_up_to() + 4 > cut.len() => String::from_utf8_lossy(&cut[..e.valid_up_to()]).to_string(),
        Err(_) => format!("({} of binary data)", crate::format::size(b.len())),
    }
}

impl Store {
    pub fn open() -> Option<Store> {
        Some(Store { root: dirs::data_dir()?.join("roundtrip") })
    }

    pub fn ids(&self) -> Vec<String> {
        let dirs = std::fs::read_dir(&self.root).into_iter().flatten().flatten();
        let mut ids: Vec<String> = dirs
            .filter(|d| d.path().join("api.json").is_file())
            .filter_map(|d| d.file_name().into_string().ok())
            .collect();
        ids.sort();
        ids
    }

    pub fn path(&self, id: &str, file: &str) -> PathBuf {
        self.root.join(id).join(file)
    }

    pub fn stamp(&self, id: &str, file: &str) -> Option<SystemTime> {
        std::fs::metadata(self.path(id, file)).and_then(|m| m.modified()).ok()
    }

    fn read<T: DeserializeOwned>(&self, id: &str, file: &str) -> Result<T, String> {
        let p = self.path(id, file);
        let s = std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        serde_json::from_str(&s).map_err(|e| format!("{}: {e}", p.display()))
    }

    fn write<T: Serialize>(&self, id: &str, file: &str, v: &T) -> Result<(), String> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let p = self.path(id, file);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let new = p.with_extension(format!("{}-{n}.tmp", std::process::id()));
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(self.root.join(id))?;
            let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&new)?;
            f.write_all(&serde_json::to_vec_pretty(v)?)?;
            std::fs::rename(&new, &p)
        };
        write().map_err(|e| format!("Cannot write {}: {e}", p.display()))
    }

    pub fn api(&self, id: &str) -> Result<Api, String> {
        self.read(id, "api.json")
    }

    pub fn save_api(&self, id: &str, api: &Api) -> Result<(), String> {
        self.write(id, "api.json", api)
    }

    pub fn local(&self, id: &str) -> Local {
        self.read(id, "local.json").unwrap_or_default()
    }

    /// Changes local.json. The window and the command line both write it, so every change starts from the file.
    pub fn change_local(&self, id: &str, f: impl FnOnce(&mut Local)) -> Result<Local, String> {
        let mut l = if self.path(id, "local.json").exists() { self.read(id, "local.json")? } else { Local::default() };
        f(&mut l);
        self.write(id, "local.json", &l)?;
        Ok(l)
    }

    /// Newest first.
    pub fn calls(&self, id: &str) -> Vec<Call> {
        self.read(id, "calls.json").unwrap_or_default()
    }

    pub fn add_call(&self, id: &str, api: &Api, values: &Values, mut c: Call) -> Result<(), String> {
        if c.unsent {
            return Ok(());
        }
        c.hide(api, values);
        let mut all = self.calls(id);
        all.insert(0, c);
        all.truncate(CALLS);
        self.write(id, "calls.json", &all)
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        std::fs::remove_dir_all(self.root.join(id)).map_err(|e| e.to_string())
    }

    /// Merges a patch that was written after a look at the files under `root`, and makes the project when it is new.
    pub fn merge(&self, id: &str, patch: Patch, root: &Path, main: &Path) -> Result<Api, String> {
        let mut api = if self.path(id, "api.json").exists() { self.api(id)? } else { Api::default() };
        if api.name.is_empty() && patch.name.is_none() {
            api.name = id.to_string();
        }
        if api.folder.is_empty() {
            api.folder = main.display().to_string();
        }
        let mut seen = patch.seen.clone();
        seen.extend(patch.endpoints.iter().map(|e| e.file().to_string()));
        api.merge(patch).map_err(|bad| format!("Nothing was saved.\n- {}", bad.join("\n- ")))?;
        crate::drift::mark(&mut api, root, &seen);
        self.save_api(id, &api)?;
        Ok(api)
    }
}

/// "Kohvik API" becomes "kohvik-api".
pub fn slug(name: &str) -> String {
    let words: Vec<String> =
        name.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect();
    if words.is_empty() { "api".into() } else { words.join("-") }
}
