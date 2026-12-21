//! Skills and slash commands of a Claude Code login in a folder, for the `/` picker. A `claude -p`
//! process answers the `initialize` control request with every command and its description, and
//! the model each alias stands for, then ends. It never calls the model. `--strict-mcp-config` skips the MCP servers, so it takes well
//! under a second.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use eframe::egui;
use serde_json::{Value, json};

use crate::accounts::Account;

/// A list older than this loads again the next time a box asks for it, so new skills show up.
const FRESH: Duration = Duration::from_secs(120);
/// A Claude Code that has not answered in this time is ended.
const LOAD_WAIT: Duration = Duration::from_secs(30);

/// Opens Dispatch's own MCP window. Claude Code cannot show its `/mcp` screen here.
pub const MCP: &str = "mcp";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Skill {
    pub name: String,
    pub description: String,
    /// What goes after the name, like `[<target>]`. Often empty.
    pub hint: String,
    pub aliases: Vec<String>,
    /// Where it comes from: `user`, `project`, a plugin name, or `built-in`.
    pub source: String,
}

impl Skill {
    fn from(v: &Value) -> Skill {
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let mut description = s("description");
        let ending = s("descriptionEnding");
        let mut source = ending.trim().trim_start_matches('(').trim_end_matches(')').to_string();
        if !ending.is_empty() {
            description = description.strip_suffix(&ending).unwrap_or(&description).to_string();
        }
        // Plugin commands start their description with "(plugin) ".
        if source.is_empty()
            && let Some(rest) = description.strip_prefix('(')
            && let Some((plugin, tail)) = rest.split_once(") ")
        {
            source = plugin.to_string();
            description = tail.to_string();
        }
        if source.is_empty() && v.get("builtin").and_then(Value::as_bool) == Some(true) {
            source = "built-in".into();
        }
        if source.is_empty() && s("name").starts_with("mcp__") {
            source = "MCP".into();
        }
        Skill {
            name: s("name"),
            description: description.trim().to_string(),
            hint: s("argumentHint"),
            aliases: v
                .get("aliases")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect(),
            source,
        }
    }
}

/// Reads the commands from an `initialize` response. Names with `__` are Claude Code's own plumbing.
/// Dispatch's `/mcp` comes first, so `/mcp` picks it before the prompts of a server (`mcp__...`).
pub fn from_response(v: &Value) -> Vec<Skill> {
    let mcp = Skill {
        name: MCP.into(),
        description: "See your MCP servers, connect, sign in, add or remove one".into(),
        source: "Dispatch".into(),
        ..Skill::default()
    };
    let list = v.get("commands").and_then(Value::as_array).into_iter().flatten().map(Skill::from);
    std::iter::once(mcp)
        .chain(list.filter(|s| !s.name.is_empty() && !s.name.starts_with("__") && s.name != MCP))
        .collect()
}

/// Reads the model ids from an `initialize` response, by alias: `opus` gives `claude-opus-5-5`.
fn models_from(v: &Value) -> HashMap<String, String> {
    let list = v.get("models").and_then(Value::as_array).into_iter().flatten();
    list.filter_map(|m| Some((m.get("value")?.as_str()?.into(), m.get("resolvedModel")?.as_str()?.into()))).collect()
}

/// The word after `/` while you still type it: the text starts with `/` and has no space yet.
/// Claude Code runs a skill only when the message starts with it.
pub fn query(text: &str) -> Option<&str> {
    let q = text.strip_prefix('/')?;
    (!q.contains(char::is_whitespace)).then_some(q)
}

/// The skills that fit `q`, best first: name starts with it, a part after `:` or an alias does,
/// then the name holds it anywhere.
pub fn matching<'a>(skills: &'a [Skill], q: &str) -> Vec<&'a Skill> {
    let q = q.to_lowercase();
    let rank = |s: &Skill| {
        let name = s.name.to_lowercase();
        if name.starts_with(&q) {
            Some(0)
        } else if name.split(':').skip(1).any(|p| p.starts_with(&q)) || s.aliases.iter().any(|a| a.starts_with(&q)) {
            Some(1)
        } else if name.contains(&q) {
            Some(2)
        } else {
            None
        }
    };
    let mut out: Vec<(usize, usize, &Skill)> =
        skills.iter().enumerate().filter_map(|(i, s)| rank(s).map(|r| (r, i, s))).collect();
    out.sort_by_key(|&(r, i, _)| (r, i));
    out.into_iter().map(|(_, _, s)| s).collect()
}

pub enum List<'a> {
    Loading,
    Ready(&'a [Skill]),
    Failed(&'a str),
}

enum Entry {
    Loading,
    Ready(Vec<Skill>, Instant),
    Failed(String, Instant),
}

type Key = (String, PathBuf);
type Loaded = (Vec<Skill>, HashMap<String, String>);

/// Skill lists per login and folder. Each loads in its own thread.
pub struct Catalog {
    lists: HashMap<Key, Entry>,
    /// Model ids by alias, per login.
    models: HashMap<String, HashMap<String, String>>,
    tx: Sender<(Key, Result<Loaded, String>)>,
    rx: Receiver<(Key, Result<Loaded, String>)>,
}

impl Default for Catalog {
    fn default() -> Catalog {
        let (tx, rx) = mpsc::channel();
        Catalog { lists: HashMap::new(), models: HashMap::new(), tx, rx }
    }
}

impl Catalog {
    /// Starts loading the list when it is missing or old. An old list stays shown meanwhile.
    pub fn want(&mut self, program: &str, account: &Account, folder: &Path, ctx: &egui::Context) {
        let key = (account.name.clone(), folder.to_path_buf());
        let stale = match self.lists.get(&key) {
            None => true,
            Some(Entry::Loading) => false,
            Some(Entry::Ready(_, at) | Entry::Failed(_, at)) => at.elapsed() > FRESH,
        };
        if !stale {
            return;
        }
        // The new time keeps the next frames from starting the same reload again.
        if let Some(Entry::Ready(_, at)) = self.lists.get_mut(&key) {
            *at = Instant::now();
        } else {
            self.lists.insert(key.clone(), Entry::Loading);
        }
        let (tx, ctx, program, dir) = (self.tx.clone(), ctx.clone(), program.to_string(), account.dir.clone());
        std::thread::spawn(move || {
            let got = load(&program, dir.as_deref(), &key.1);
            let _ = tx.send((key, got));
            ctx.request_repaint();
        });
    }

    /// Takes in the lists that finished loading. Runs every frame.
    pub fn poll(&mut self) {
        while let Ok((key, got)) = self.rx.try_recv() {
            let entry = match got {
                Ok((list, models)) => {
                    self.models.insert(key.0.clone(), models);
                    Entry::Ready(list, Instant::now())
                }
                // A failed reload keeps the list you had.
                Err(_) if matches!(self.lists.get(&key), Some(Entry::Ready(..))) => continue,
                Err(e) => Entry::Failed(e, Instant::now()),
            };
            self.lists.insert(key, entry);
        }
    }

    /// The model id an alias stands for on this login. None until a list has loaded.
    pub fn model(&self, account: &str, alias: &str) -> Option<&str> {
        self.models.get(account)?.get(alias).map(String::as_str)
    }

    pub fn get(&self, account: &str, folder: &Path) -> List<'_> {
        match self.lists.get(&(account.to_string(), folder.to_path_buf())) {
            Some(Entry::Ready(list, _)) => List::Ready(list),
            Some(Entry::Failed(e, _)) => List::Failed(e),
            _ => List::Loading,
        }
    }
}

fn load(program: &str, config_dir: Option<&Path>, folder: &Path) -> Result<Loaded, String> {
    let mut child = crate::mcp::command(program, config_dir, folder)
        .args([
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--no-session-persistence",
            "--strict-mcp-config",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start {program}: {e}"))?;
    let ask = json!({ "type": "control_request", "request_id": "skills", "request": { "subtype": "initialize" } });
    let mut stdin = child.stdin.take();
    if let Some(w) = &mut stdin {
        let _ = writeln!(w, "{ask}");
        let _ = w.flush();
    }
    let out = child.stdout.take();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in out.map(BufReader::new).into_iter().flat_map(|r| r.lines().map_while(Result::ok)) {
            let v = serde_json::from_str::<Value>(&line).unwrap_or_default();
            if v.get("type").and_then(Value::as_str) == Some("control_response") {
                let _ = tx.send(v);
                return;
            }
        }
    });
    let got = rx.recv_timeout(LOAD_WAIT);
    drop(stdin);
    let _ = child.kill();
    let _ = child.wait();
    let v = got.map_err(|_| "Claude Code did not list its skills".to_string())?;
    let r = &v["response"];
    if r.get("subtype").and_then(Value::as_str) == Some("error") {
        return Err(r.get("error").and_then(Value::as_str).unwrap_or("Claude Code could not list its skills").into());
    }
    Ok((from_response(&r["response"]), models_from(&r["response"])))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Vec<Skill> {
        from_response(&json!({ "commands": [
            { "name": "before-after", "description": "Side-by-side review. (user)", "argumentHint": "", "descriptionEnding": " (user)" },
            { "name": "claude-hud:setup", "description": "(claude-hud) Configure claude-hud", "argumentHint": "" },
            { "name": "figma:figma-use", "description": "Use Figma. (figma)", "descriptionEnding": " (figma)" },
            { "name": "simplify", "description": "Clean up.", "argumentHint": "[<target>]", "builtin": true },
            { "name": "code-review", "description": "Review.", "aliases": ["review"], "builtin": true },
            { "name": "__remote-workflow", "description": "", "builtin": true },
            { "name": "mcp__linear__find", "description": "Find a file." },
            { "name": "mcp", "description": "Manage MCP servers", "builtin": true },
        ]}))
    }

    #[test]
    fn reads_the_commands() {
        let l = &list()[1..];
        assert_eq!(l.len(), 6);
        assert_eq!((l[0].description.as_str(), l[0].source.as_str()), ("Side-by-side review.", "user"));
        assert_eq!((l[1].description.as_str(), l[1].source.as_str()), ("Configure claude-hud", "claude-hud"));
        assert_eq!(l[2].source, "figma");
        assert_eq!((l[3].hint.as_str(), l[3].source.as_str()), ("[<target>]", "built-in"));
    }

    #[test]
    fn reads_the_model_of_an_alias() {
        let m = models_from(&json!({ "models": [{ "value": "opus", "resolvedModel": "claude-opus-5-5" }] }));
        assert_eq!(m.get("opus").map(String::as_str), Some("claude-opus-5-5"));
    }

    #[test]
    fn finds_the_word_after_the_slash() {
        assert_eq!(query("/sim"), Some("sim"));
        assert_eq!(query("/"), Some(""));
        assert_eq!(query("/simplify the diff"), None);
        assert_eq!(query("fix /sim"), None);
    }

    #[test]
    fn ranks_matches() {
        let l = list();
        let names = |q| matching(&l, q).iter().map(|s| s.name.clone()).collect::<Vec<_>>();
        assert_eq!(names("figma-u"), ["figma:figma-use"]);
        assert_eq!(names("rev"), ["code-review"]);
        assert_eq!(names("s"), ["simplify", "claude-hud:setup", "figma:figma-use"]);
        assert_eq!(names("mcp"), ["mcp", "mcp__linear__find"]);
        assert_eq!(matching(&l, "mcp")[0].source, "Dispatch");
        assert_eq!(names("").len(), 7);
    }
}
