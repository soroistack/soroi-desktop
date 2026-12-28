//! The commands without a window. Agents use them, straight or through soroi-mcp.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use serde_json::{Value, json};

use crate::format::count;
use crate::model::{Api, Endpoint, Patch, Server, key};
use crate::run::{self, Input, Problem, Session};
use crate::store::{Call, Store, slug};
use crate::{drift, openapi, values};

pub const COMMANDS: &[&str] = &[
    "--guide", "--list", "--show", "--save", "--import", "--check", "--cases", "--run", "--calls", "--forget", "--hook",
];

struct Args {
    command: String,
    rest: Vec<String>,
    project: Option<String>,
    server: Option<String>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut a = Args { command: String::new(), rest: Vec::new(), project: None, server: None };
    let mut it = args.iter();
    while let Some(x) = it.next() {
        match x.as_str() {
            "--project" => a.project = Some(it.next().ok_or("--project needs a name")?.clone()),
            "--server" => a.server = Some(it.next().ok_or("--server needs a name")?.clone()),
            c if COMMANDS.contains(&c) && a.command.is_empty() => a.command = c.into(),
            c if c.starts_with("--") && c != "--all" => return Err(format!("unknown argument {c}")),
            _ => a.rest.push(x.clone()),
        }
    }
    Ok(a)
}

pub fn run(store: &Store, args: &[String]) -> Result<String, String> {
    let a = parse(args)?;
    let first = a.rest.first().map(String::as_str);
    match a.command.as_str() {
        "--guide" => Ok(include_str!("guide.md").trim_end().into()),
        "--list" => Ok(list(store)),
        "--hook" => Ok(hook(store)),
        "--save" => save(store, &a, first),
        "--import" => import(store, &a, first.ok_or("--import needs a file or a URL")?),
        "--forget" => {
            let id = find(store, &Some(first.ok_or("--forget needs a project")?.to_string()), &here())?;
            store.remove(&id)?;
            Ok(format!("Forgot {id}."))
        }
        c => {
            let here = here();
            let id = find(store, &a.project, &here)?;
            let api = store.api(&id)?;
            match (c, first) {
                ("--show", None) => Ok(overview(store, &id, &api)),
                ("--show", Some("--all")) => Ok(json_text(&public(&api))),
                ("--show", Some(what)) => show(store, &id, &api, what),
                ("--check", _) => Ok(check(&api, &root_for(&api, &here))),
                ("--calls", n) => calls(store, &id, n),
                ("--cases", Some(what)) => cases(store, &id, &api, &a, what),
                ("--cases", None) => Err("--cases needs an endpoint, like \"POST /orders\"".into()),
                ("--run", Some(what)) => run_flow(store, &id, &api, &a, what),
                _ => Err("--run needs the id of a flow".into()),
            }
        }
    }
}

struct Here {
    /// The top folder of the checkout, which can be a worktree.
    root: PathBuf,
    /// The main checkout.
    main: PathBuf,
}

fn here() -> Here {
    checkout(&std::env::current_dir().unwrap_or_default())
}

fn checkout(dir: &Path) -> Here {
    let git = |args: &[&str]| {
        let out = Command::new("git").arg("-C").arg(dir).args(args).output().ok().filter(|o| o.status.success())?;
        Some(PathBuf::from(String::from_utf8_lossy(&out.stdout).trim()))
    };
    let root = git(&["rev-parse", "--show-toplevel"]).unwrap_or_else(|| dir.to_path_buf());
    let common = git(&["rev-parse", "--path-format=absolute", "--git-common-dir"]);
    let main = common.filter(|c| c.ends_with(".git")).and_then(|c| c.parent().map(Path::to_path_buf));
    Here { main: main.unwrap_or_else(|| root.clone()), root }
}

fn in_folder(store: &Store, here: &Here) -> Vec<String> {
    let mut ids = store.ids();
    ids.retain(|id| store.api(id).is_ok_and(|a| !a.folder.is_empty() && here.main.starts_with(&a.folder)));
    ids
}

fn find(store: &Store, name: &Option<String>, here: &Here) -> Result<String, String> {
    if let Some(n) = name {
        let by_name = |id: &String| *id == slug(n) || store.api(id).is_ok_and(|a| a.name == *n);
        return store.ids().into_iter().find(by_name).ok_or(format!("There is no project \"{n}\". See --list."));
    }
    let mut ids = in_folder(store, here);
    match ids.len() {
        1 => Ok(ids.remove(0)),
        0 => {
            Err(format!("No project covers {}. Name one with --project, or make it with --save.", here.main.display()))
        }
        _ => Err(format!("This folder has several projects: {}. Name one with --project.", ids.join(", "))),
    }
}

/// The checkout to compare with: the one the command runs in, when it belongs to the project.
fn root_for(api: &Api, here: &Here) -> PathBuf {
    if here.main.starts_with(&api.folder) { here.root.clone() } else { PathBuf::from(&api.folder) }
}

fn json_text(v: &impl serde::Serialize) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default()
}

fn public(api: &Api) -> Api {
    Api { known: BTreeMap::new(), ..api.clone() }
}

fn list(store: &Store) -> String {
    let ids = store.ids();
    if ids.is_empty() {
        return "No projects yet. Read --guide, then make one with --save.".into();
    }
    let line = |id: &String| match store.api(id) {
        Ok(a) => {
            let (e, f) = (a.endpoints.len(), a.flows.len());
            format!("{id}: {}, {}, {}, {}", a.name, count(e, "endpoint"), count(f, "flow"), a.folder)
        }
        Err(e) => format!("{id}: cannot be read. {e}"),
    };
    ids.iter().map(line).collect::<Vec<_>>().join("\n")
}

fn overview(store: &Store, id: &str, api: &Api) -> String {
    let local = store.local(id);
    let mut out = vec![format!("{} ({id}), {}", api.name, api.folder)];
    let current = local.current(api).map(|s| s.name).unwrap_or_default();
    for s in local.all_servers(api) {
        let mark = if s.name == current { ", in use" } else { "" };
        out.push(format!("server {}: {}{}{mark}", s.name, s.url, if s.live { ", live" } else { "" }));
    }
    let set = local.values_of(&current);
    for v in &api.values {
        let has = if values::missing(&format!("{{{{{}}}}}", v.name), &set).is_empty() { "set" } else { "not set" };
        out.push(format!("value {}: {has} on {current}", v.name));
    }
    out.push(String::new());
    for e in &api.endpoints {
        out.push(format!("{}  {}  [{}] {} cases  {}", e.key(), e.name, e.group, e.cases.len(), e.source));
    }
    out.push(String::new());
    out.extend(api.flows.iter().map(|f| format!("flow {}: {}, {} steps", f.id, f.name, f.steps.len())));
    out.join("\n").trim_end().into()
}

fn show(store: &Store, id: &str, api: &Api, what: &str) -> Result<String, String> {
    if let Some(f) = api.flow(what) {
        return Ok(json_text(f));
    }
    let e = endpoint(api, what)?;
    let mut v = json!(e);
    if let Some(own) = store.local(id).cases.get(&e.key()).filter(|c| !c.is_empty()) {
        v["casesOfThePerson"] = json!(own);
    }
    Ok(json_text(&v))
}

fn endpoint<'a>(api: &'a Api, what: &str) -> Result<&'a Endpoint, String> {
    api.endpoint(&key(what)).ok_or(format!("There is no endpoint or flow \"{what}\". See --show."))
}

fn check(api: &Api, root: &Path) -> String {
    let files = drift::changed(api, root);
    if files.is_empty() {
        return "Up to date. No route file changed since the description was written.".into();
    }
    let more = files.len().saturating_sub(40);
    let mut out = format!("Not described yet, or changed since then:\n- {}", files[..files.len() - more].join("\n- "));
    if more > 0 {
        out.push_str(&format!("\nand {more} more"));
    }
    out + "\nRead them and --save what changed. Name a file in \"seen\" when its endpoints stay the same."
}

fn save(store: &Store, a: &Args, file: Option<&str>) -> Result<String, String> {
    let mut text = String::new();
    match file.filter(|f| *f != "-") {
        Some(f) => text = std::fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))?,
        None => {
            std::io::stdin().read_to_string(&mut text).map_err(|e| e.to_string())?;
        }
    }
    let patch: Patch = serde_json::from_str(&text).map_err(|e| format!("Nothing was saved. The JSON is wrong: {e}"))?;
    store_patch(store, a, patch)
}

fn store_patch(store: &Store, a: &Args, patch: Patch) -> Result<String, String> {
    let here = here();
    let id = target(store, a, &here, patch.name.as_deref())?;
    let new = !store.ids().contains(&id);
    let api = store.merge(&id, patch, &here.root, &here.main)?;
    let what = if new { "Made" } else { "Saved" };
    let (e, f) = (api.endpoints.len(), api.flows.len());
    Ok(format!(
        "{what} {} ({id}): {}, {}.\n{}",
        api.name,
        count(e, "endpoint"),
        count(f, "flow"),
        check(&api, &root_for(&api, &here))
    ))
}

/// The project that a save goes to. A name that no project has makes a new one.
fn target(store: &Store, a: &Args, here: &Here, name: Option<&str>) -> Result<String, String> {
    if let Ok(id) = find(store, &a.project, here) {
        return Ok(id);
    }
    if a.project.is_none() && !in_folder(store, here).is_empty() {
        return find(store, &a.project, here);
    }
    let folder = here.main.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let id = slug(a.project.as_deref().or(name).unwrap_or(&folder));
    if store.ids().contains(&id) {
        return Err(format!("Another folder has a project \"{id}\". Give this one a name with --project."));
    }
    Ok(id)
}

fn import(store: &Store, a: &Args, from: &str) -> Result<String, String> {
    let doc = openapi::load(from)?;
    let title = doc["info"]["title"].as_str();
    let id = target(store, a, &here(), title)?;
    let old = store.api(&id).unwrap_or_default();
    store_patch(store, a, openapi::patch(&doc, &old, from)?)
}

fn calls(store: &Store, id: &str, n: Option<&str>) -> Result<String, String> {
    let n = n.map_or(Ok(1), str::parse::<usize>).map_err(|_| "--calls needs a number")?;
    let all = store.calls(id);
    if all.is_empty() {
        return Ok("No calls yet.".into());
    }
    Ok(all.iter().take(n).map(describe).collect::<Vec<_>>().join("\n\n"))
}

/// A call as text, for a terminal or for an agent.
pub fn describe(c: &Call) -> String {
    let mut out = format!("{} on {}, {}", c.key, c.server, crate::format::ago(c.at, crate::format::now()));
    if !c.part_of.is_empty() {
        out.push_str(&format!(", {}", c.part_of));
    }
    if !c.url.is_empty() {
        out.push_str(&format!("\n{}", c.url));
    }
    if !c.sent.is_empty() {
        out.push_str(&format!("\nSent: {}", c.sent));
    }
    if !c.error.is_empty() {
        return format!("{out}\nNo answer: {}", c.error);
    }
    let expect = c.expect.filter(|e| *e != c.status).map(|e| format!(", expected {e}")).unwrap_or_default();
    out.push_str(&format!("\nAnswer: {}{expect}, {} ms\n{}", c.status, c.ms, c.body));
    out
}

fn server(store: &Store, id: &str, api: &Api, a: &Args) -> Result<Server, String> {
    let local = store.local(id);
    match &a.server {
        Some(n) => {
            local.all_servers(api).into_iter().find(|s| s.name == *n).ok_or(format!("There is no server \"{n}\"."))
        }
        None => local.current(api).ok_or("The project has no server. Add one with --save.".into()),
    }
}

const LIVE: &str = "This changes data on a live server, so only the person can send it, from the window.";

fn cases(store: &Store, id: &str, api: &Api, a: &Args, what: &str) -> Result<String, String> {
    let e = endpoint(api, what)?;
    let s = server(store, id, api, a)?;
    if s.live && !e.reads() {
        return Err(LIVE.into());
    }
    let own = store.local(id).cases.get(&e.key()).cloned().unwrap_or_default();
    let only = a.rest.get(1);
    let list: Vec<_> = e.cases.iter().chain(&own).filter(|c| only.is_none_or(|n| c.name == *n)).collect();
    if list.is_empty() {
        return Err("There are no such cases.".into());
    }
    let mut session = Session { values: store.local(id).values_of(&s.name), sign_in: !s.live, ..Session::default() };
    let mut out = Vec::new();
    let mut all = true;
    for c in list {
        session.values.insert(values::RANDOM.into(), values::random());
        let r = run::call(api, e, &Input::case(e, c), &s.url, &BTreeMap::new(), &mut session);
        let ok = r.as_ref().is_ok_and(|d| d.answer.status == c.expect);
        all &= ok;
        out.push(line(ok, &c.name, Some(c.expect), &r));
        keep(store, id, api, &s, &session, Call::new(&e.key(), &s.name, &c.name, Some(c.expect), &r))?;
    }
    if all { Ok(out.join("\n")) } else { Err(out.join("\n")) }
}

fn run_flow(store: &Store, id: &str, api: &Api, a: &Args, what: &str) -> Result<String, String> {
    let f = api.flow(what).ok_or(format!("There is no flow \"{what}\". See --show."))?;
    let s = server(store, id, api, a)?;
    if s.live && f.steps.iter().any(|x| api.endpoint(&x.call).is_none_or(|e| !e.reads())) {
        return Err(LIVE.into());
    }
    let mut session = Session { values: store.local(id).values_of(&s.name), sign_in: !s.live, ..Session::default() };
    session.values.insert(values::RANDOM.into(), values::random());
    let mut out = Vec::new();
    let mut done = Vec::new();
    let ok = run::flow(api, f, &s.url, &mut session, &AtomicBool::new(false), |i, r| {
        let (Some(r), step) = (r, &f.steps[i]) else { return };
        let ok = r.as_ref().is_ok_and(|d| run::passes(step.expect, d.answer.status));
        out.push(line(ok, &step.call, step.expect, r));
        done.push(Call::new(&step.call, &s.name, &f.name, step.expect, r));
    });
    for c in done {
        keep(store, id, api, &s, &session, c)?;
    }
    out.push(if ok { "All steps passed.".into() } else { "Stopped at the step that failed.".to_string() });
    if ok { Ok(out.join("\n")) } else { Err(out.join("\n")) }
}

fn line(ok: bool, name: &str, expect: Option<u16>, r: &Result<run::Done, Problem>) -> String {
    let mark = if ok { "ok  " } else { "FAIL" };
    match r {
        Ok(d) if ok => format!("{mark} {name}: {}, {} ms", d.answer.status, d.answer.ms),
        Ok(d) => {
            let body: String = String::from_utf8_lossy(&d.answer.body).chars().take(600).collect();
            let want = expect.map_or("a status under 400".into(), |e| e.to_string());
            format!("{mark} {name}: {}, expected {want}\n     {body}", d.answer.status)
        }
        Err(e) => format!("{mark} {name}: {e}"),
    }
}

fn keep(store: &Store, id: &str, api: &Api, s: &Server, session: &Session, c: Call) -> Result<(), String> {
    let mut v = session.values.clone();
    v.remove(values::RANDOM);
    store.add_call(id, api, &v, c)?;
    store.change_local(id, |l| {
        l.values.insert(s.name.clone(), v);
    })?;
    Ok(())
}

/// A Stop hook of Claude Code. When the agent changed route files and did not update the description,
/// it asks the agent to do that before it ends its turn. Asks once per turn.
fn hook(store: &Store) -> String {
    let mut text = String::new();
    let _ = std::io::stdin().read_to_string(&mut text);
    let input: Value = serde_json::from_str(&text).unwrap_or_default();
    if input["stop_hook_active"] == true {
        return String::new();
    }
    let here = checkout(Path::new(input["cwd"].as_str().unwrap_or(".")));
    // Only files from this session: another task must not pay for old changes.
    let begin = input["transcript_path"].as_str().and_then(|p| std::fs::metadata(p).ok()?.created().ok());
    let fresh = |f: &String| {
        let at = std::fs::metadata(here.root.join(f)).and_then(|m| m.modified()).unwrap_or(SystemTime::now());
        begin.is_none_or(|b| at >= b)
    };
    for id in in_folder(store, &here) {
        let Ok(api) = store.api(&id) else { continue };
        let files: Vec<String> = drift::changed(&api, &here.root).into_iter().filter(fresh).take(20).collect();
        if !files.is_empty() {
            let reason = format!(
                "Roundtrip describes the API of this project, and these route files changed: {}. Update the endpoints \
                 that changed with `roundtrip --save --project {id}` (the format is in `roundtrip --guide`). When no \
                 endpoint changed, save {{\"seen\": [the files]}}.",
                files.join(", ")
            );
            return json!({ "decision": "block", "reason": reason }).to_string();
        }
    }
    String::new()
}
