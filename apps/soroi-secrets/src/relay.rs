//! The MCP relay. While the app is open, unlocked and connected, it answers the person's AI
//! agents through the server: find and save at once, trash and undo after the person allows
//! them. Field values never leave this computer; `find_items` gives names and ids only.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use eframe::egui;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::{Api, ApiError, Pushed, Remote};
use crate::cloud::Connection;
use crate::model::{Field, ItemData, Kind, VersionRow};
use crate::sync::Report;
use crate::vault::{Entry, Session};

pub const DECLINED: &str = "The person declined.";

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub request_id: String,
    pub tool: String,
    #[serde(default)]
    pub input: Value,
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub source: String,
}

enum Heard {
    Request(Request),
    /// Another device answered.
    Done(String),
    Stopped(String),
}

/// Results of the worker threads.
enum Back {
    Pushed(Vec<(String, Pushed)>),
    Histories(Request, BTreeMap<String, Vec<VersionRow>>),
    Failed(Request, String),
}

/// A trash or undo request that waits for the person.
pub struct Asked {
    pub req: Request,
    pub summary: String,
}

#[derive(Default)]
pub struct Relay {
    heard: Option<Receiver<Heard>>,
    stop: Option<Arc<AtomicBool>>,
    back_tx: Option<Sender<Back>>,
    back: Option<Receiver<Back>>,
    pub waiting: Vec<Asked>,
    /// Set when the stream stopped for good, like a removed device.
    pub problem: Option<String>,
    /// Something changed and the Soroi sync should run.
    pub changed: bool,
}

impl Relay {
    pub fn running(&self) -> bool {
        self.heard.is_some()
    }

    /// Stops listening. Waiting requests get no answer; the server ends them on its own.
    pub fn stop(&mut self) {
        if let Some(s) = self.stop.take() {
            s.store(true, Ordering::Relaxed);
        }
        self.heard = None;
        self.waiting.clear();
    }

    fn start(&mut self, ctx: &egui::Context, conn: &Connection) {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (api, flag, ctx) = (conn.api(), stop.clone(), ctx.clone());
        std::thread::spawn(move || listen(api, flag, tx, ctx));
        self.heard = Some(rx);
        self.stop = Some(stop);
        self.problem = None;
        if self.back.is_none() {
            let (tx, rx) = mpsc::channel();
            self.back_tx = Some(tx);
            self.back = Some(rx);
        }
    }

    /// Call on every frame. Listens only while `s` is unlocked and the account is on Soroi.
    pub fn tick(
        &mut self,
        ctx: &egui::Context,
        conn: Option<&Connection>,
        s: Option<&mut Session>,
    ) -> Option<String> {
        let (Some(conn), Some(s)) = (conn, s) else {
            self.stop();
            return None;
        };
        if s.account.local {
            self.stop();
            return None;
        }
        if !self.running() && self.problem.is_none() {
            self.start(ctx, conn);
        }
        let mut toast = None;
        while let Some(h) = self.heard.as_ref().and_then(|rx| rx.try_recv().ok()) {
            match h {
                Heard::Request(req) => self.handle(ctx, conn, s, req),
                Heard::Done(id) => self.waiting.retain(|a| a.req.request_id != id),
                Heard::Stopped(e) => {
                    self.stop();
                    self.problem = Some(e);
                }
            }
        }
        while let Some(b) = self.back.as_ref().and_then(|rx| rx.try_recv().ok()) {
            match b {
                Back::Pushed(results) => {
                    let mut report = Report::default();
                    if let Err(e) = s.apply_push(&results, &mut report) {
                        toast = Some(e);
                    }
                    self.changed = true;
                }
                Back::Histories(req, histories) => self.finish_undo(conn, s, req, histories),
                Back::Failed(req, e) => {
                    toast = Some(format!("{}: {e}", req.agent));
                    respond(conn.api(), req.request_id, Err(e));
                }
            }
        }
        toast
    }

    fn handle(&mut self, ctx: &egui::Context, conn: &Connection, s: &mut Session, req: Request) {
        let api = conn.api();
        match req.tool.as_str() {
            "find_items" => respond(api, req.request_id.clone(), Ok(find_items(s, &req.input))),
            "save_item" => match save_item(s, &req) {
                Ok(id) => self.push_for(
                    api,
                    s,
                    &id,
                    Some(req.request_id.clone()),
                    json!({ "ok": true }),
                ),
                Err(e) => respond(api, req.request_id, Err(e)),
            },
            "trash_item" => {
                match find_item(s, &text(&req.input, "vaultId"), &text(&req.input, "item")) {
                    Ok(e) => {
                        let summary = format!(
                            "{} wants to move \"{}\" in {} to the trash.",
                            req.agent,
                            e.data.name,
                            vault_name(s, &e.row.vault_id)
                        );
                        self.ask(ctx, req, summary);
                    }
                    Err(e) => respond(api, req.request_id, Err(e)),
                }
            }
            "undo_changes" => {
                let summary = format!(
                    "{} wants to undo its changes of the last {} hours.",
                    req.agent,
                    hours(&req.input)
                );
                self.ask(ctx, req, summary);
            }
            other => respond(
                api,
                req.request_id,
                Err(format!("This device does not know {other}.")),
            ),
        }
    }

    fn ask(&mut self, ctx: &egui::Context, req: Request, summary: String) {
        self.waiting.push(Asked { req, summary });
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    /// Pushes the new versions of one item, then answers the agent.
    fn push_for(
        &mut self,
        api: Api,
        s: &mut Session,
        id: &str,
        relay: Option<String>,
        output: Value,
    ) {
        let batch = s.plan_push(Some(id));
        let back = self.back_tx.clone();
        let request_id = relay.clone();
        std::thread::spawn(move || {
            let r = if batch.is_empty() {
                Ok(vec![])
            } else {
                api.push(&batch, relay.as_deref())
            };
            let answer = match &r {
                Ok(results)
                    if results
                        .iter()
                        .any(|(_, p)| !matches!(p, Pushed::Accepted(_))) =>
                {
                    Ok(
                        json!({ "ok": true, "note": "Saved on the device. The server had a newer version; the next sync merges them." }),
                    )
                }
                Ok(_) => Ok(output),
                Err(e) => Err(e.to_string()),
            };
            if let Some(id) = request_id {
                respond_now(&api, &id, answer);
            }
            if let (Ok(results), Some(tx)) = (r, back) {
                let _ = tx.send(Back::Pushed(results));
            }
        });
    }

    /// The person decided on the first waiting request.
    pub fn decide(&mut self, conn: Option<&Connection>, s: Option<&mut Session>, allow: bool) {
        if self.waiting.is_empty() {
            return;
        }
        let asked = self.waiting.remove(0);
        let (Some(conn), Some(s)) = (conn, s) else {
            return;
        };
        let api = conn.api();
        let req = asked.req;
        if !allow {
            return respond(api, req.request_id, Err(DECLINED.into()));
        }
        match req.tool.as_str() {
            "trash_item" => {
                let r = find_item(s, &text(&req.input, "vaultId"), &text(&req.input, "item"))
                    .map(|e| (e.row.id.clone(), e.data.clone()));
                match r.and_then(|(id, data)| {
                    s.write_version(&id, data, &req.source, Some(crate::model::now_iso()), true)
                        .map(|_| id)
                }) {
                    Ok(id) => {
                        self.push_for(api, s, &id, Some(req.request_id), json!({ "ok": true }))
                    }
                    Err(e) => respond(api, req.request_id, Err(e)),
                }
            }
            "undo_changes" => {
                let since = since(&req.input);
                let ids: Vec<String> = s
                    .entries
                    .iter()
                    .filter(|e| {
                        e.row.source == req.source
                            && e.row.updated_at.as_str() >= since.as_str()
                            && s.can_edit(&e.row.vault_id)
                    })
                    .map(|e| e.row.id.clone())
                    .collect();
                let back = self.back_tx.clone();
                std::thread::spawn(move || {
                    let mut out = BTreeMap::new();
                    for id in ids {
                        match api.history(&id) {
                            Ok(h) => {
                                out.insert(id, h);
                            }
                            Err(e) => {
                                if let Some(tx) = &back {
                                    let _ = tx.send(Back::Failed(req, e.to_string()));
                                }
                                return;
                            }
                        }
                    }
                    if let Some(tx) = back {
                        let _ = tx.send(Back::Histories(req, out));
                    }
                });
            }
            _ => {}
        }
    }

    fn finish_undo(
        &mut self,
        conn: &Connection,
        s: &mut Session,
        req: Request,
        histories: BTreeMap<String, Vec<VersionRow>>,
    ) {
        let since = since(&req.input);
        let mut restored = 0;
        for (id, versions) in histories {
            let Some(e) = s.entry(&id) else { continue };
            let vault_id = e.row.vault_id.clone();
            let current = e.data.clone();
            let target = undo_target(&versions, &req.source, &since);
            let (data, deleted) = match target {
                Some(v) => match s.open_blob(&vault_id, &id, v.version, v.key_version, &v.blob) {
                    Ok(d) => (d, v.deleted),
                    Err(_) => continue,
                },
                // An item the agent added goes to the trash.
                None => (current, true),
            };
            let at = deleted.then(crate::model::now_iso);
            if s.write_version(&id, data, "user", at, true).is_ok() {
                restored += 1;
            }
        }
        // The undo goes up as the person's own change, like on the web.
        respond(
            conn.api(),
            req.request_id,
            Ok(json!({ "restored": restored })),
        );
        self.changed = true;
    }
}

/// The version an undo puts back: the newest one that is not this agent's within the window.
/// None when the agent made the item.
pub fn undo_target<'a>(
    versions: &'a [VersionRow],
    source: &str,
    since: &str,
) -> Option<&'a VersionRow> {
    let mut ordered: Vec<&VersionRow> = versions.iter().collect();
    ordered.sort_by_key(|v| std::cmp::Reverse(v.version));
    ordered
        .into_iter()
        .find(|v| v.source != source || v.updated_at.as_str() < since)
}

fn hours(input: &Value) -> f64 {
    input["hours"].as_f64().filter(|h| *h > 0.0).unwrap_or(24.0)
}

fn since(input: &Value) -> String {
    let at =
        chrono::Utc::now() - chrono::Duration::milliseconds((hours(input) * 3_600_000.0) as i64);
    at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn text(input: &Value, key: &str) -> String {
    match &input[key] {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        v => v.to_string(),
    }
}

pub fn vault_name(s: &Session, vault_id: &str) -> String {
    let v = s.copy.vaults.iter().find(|v| v.id == vault_id);
    if v.is_some_and(|v| v.kind == "personal") {
        return "Personal".into();
    }
    s.vault_names.get(vault_id).cloned().unwrap_or_default()
}

fn main_field(d: &ItemData) -> &'static str {
    d.kind().unwrap_or(Kind::Login).main_field().0
}

/// Names, kinds, sites and field ids of the live items in the asked vaults. Never a value.
pub fn find_items(s: &Session, input: &Value) -> Value {
    let ids: Vec<&str> = input["vaultIds"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let wanted = text(input, "query").trim().to_lowercase();
    let items: Vec<Value> = s
        .entries
        .iter()
        .filter(|e| e.row.deleted_at.is_none() && ids.contains(&e.row.vault_id.as_str()))
        .filter(|e| {
            let d = &e.data;
            let hay = std::iter::once(&d.name)
                .chain([&d.username])
                .chain(d.urls.iter())
                .cloned()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase();
            wanted.is_empty() || hay.contains(&wanted)
        })
        .map(|e| {
            let d = &e.data;
            let vault = vault_name(s, &e.row.vault_id);
            json!({
                "id": e.row.id,
                "vault": vault,
                "name": d.name,
                "kind": d.kind,
                "sites": d.urls,
                "username": d.username,
                "fields": d.fields.iter().map(|f| f.id.clone()).collect::<Vec<_>>(),
                "ref": format!("secret://{vault}/{}/{}", d.name, main_field(d)),
            })
        })
        .collect();
    json!({ "items": items })
}

/// A live item by id, or by name without regard to case.
pub fn find_item<'a>(s: &'a Session, vault_id: &str, item: &str) -> Result<&'a Entry, String> {
    if !s.copy.vaults.iter().any(|v| v.id == vault_id) {
        return Err("This device cannot open that vault.".into());
    }
    let live = || {
        s.entries
            .iter()
            .filter(|e| e.row.vault_id == vault_id && e.row.deleted_at.is_none())
    };
    let wanted = item.trim();
    live()
        .find(|e| e.row.id == wanted)
        .or_else(|| live().find(|e| e.data.name.to_lowercase() == wanted.to_lowercase()))
        .ok_or_else(|| format!("No item \"{item}\" in {}.", vault_name(s, vault_id)))
}

/// The agent's changes on top of the item: named fields replaced or added, other keys as given.
pub fn merged(before: &ItemData, input: &Value) -> ItemData {
    let text = |k: &str| input[k].as_str().map(str::to_string);
    let mut d = before.clone();
    if let Some(fields) = input["fields"].as_object() {
        for (id, value) in fields {
            let value = value.as_str().unwrap_or_default().to_string();
            match d.fields.iter_mut().find(|f| f.id == *id) {
                Some(f) => f.value = value,
                None => d.fields.push(Field {
                    id: id.clone(),
                    label: id.clone(),
                    kind: "secret".into(),
                    value,
                    extra: Default::default(),
                }),
            }
        }
    }
    if let Some(k) = text("kind") {
        d.kind = k;
    }
    if let Some(n) = text("name") {
        d.name = n;
    }
    if let Some(u) = text("url").filter(|u| !u.is_empty()) {
        let rest: Vec<String> = before.urls.iter().skip(1).cloned().collect();
        d.urls = std::iter::once(u).chain(rest).collect();
    }
    if let Some(u) = text("username") {
        d.username = u;
    }
    if let Some(n) = text("notes") {
        d.notes = n;
    }
    d
}

fn save_item(s: &mut Session, req: &Request) -> Result<String, String> {
    let e = find_item(s, &text(&req.input, "vaultId"), &text(&req.input, "item"))?;
    let (id, data) = (e.row.id.clone(), merged(&e.data, &req.input));
    s.write_version(&id, data, &req.source, None, true)?;
    Ok(id)
}

fn respond(api: Api, request_id: String, answer: Result<Value, String>) {
    std::thread::spawn(move || respond_now(&api, &request_id, answer));
}

fn respond_now(api: &Api, request_id: &str, answer: Result<Value, String>) {
    let r = match answer {
        Ok(v) => api.relay_respond(request_id, Some(v), None),
        Err(e) => api.relay_respond(request_id, None, Some(&e)),
    };
    if let Err(e) = r {
        eprintln!("soroi-secrets: relay answer: {e}");
    }
}

/// Reads the event stream and reconnects after a drop. Stops for good on a removed device.
fn listen(api: Api, stop: Arc<AtomicBool>, tx: Sender<Heard>, ctx: egui::Context) {
    let mut wait = 2;
    while !stop.load(Ordering::Relaxed) {
        match api.relay_listen() {
            Ok(resp) => {
                wait = 2;
                let mut event = String::new();
                let mut data = String::new();
                let reader = BufReader::new(resp.into_body().into_reader());
                for line in reader.lines() {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let Ok(line) = line else { break };
                    if let Some(e) = line.strip_prefix("event:") {
                        event = e.trim().to_string();
                    } else if let Some(d) = line.strip_prefix("data:") {
                        data.push_str(d.trim_start());
                    } else if line.is_empty() && !data.is_empty() {
                        let heard = match event.as_str() {
                            "request" => serde_json::from_str::<Request>(&data)
                                .ok()
                                .map(Heard::Request),
                            "done" => serde_json::from_str::<Value>(&data).ok().and_then(|v| {
                                v["requestId"].as_str().map(|s| Heard::Done(s.to_string()))
                            }),
                            _ => None,
                        };
                        if let Some(h) = heard {
                            if tx.send(h).is_err() {
                                return;
                            }
                            ctx.request_repaint();
                        }
                        event.clear();
                        data.clear();
                    }
                }
            }
            Err(ApiError::Unauthorized(m)) => {
                let _ = tx.send(Heard::Stopped(m));
                ctx.request_repaint();
                return;
            }
            Err(_) => {}
        }
        for _ in 0..wait * 10 {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        wait = (wait * 2).min(60);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::tests::{login, temp_store};

    fn version(v: u32, source: &str, at: &str) -> VersionRow {
        VersionRow {
            item_id: "i".into(),
            version: v,
            key_version: 1,
            blob: String::new(),
            updated_at: at.into(),
            updated_by: "u".into(),
            source: source.into(),
            deleted: false,
            value_changed: true,
        }
    }

    #[test]
    fn undo_goes_back_to_before_the_agents_first_change() {
        let since = "2026-12-06T10:00:00.000Z";
        let h = vec![
            version(1, "user", "2026-12-01T10:00:00.000Z"),
            version(2, "user", "2026-12-06T11:00:00.000Z"),
            version(3, "agent:a", "2026-12-06T12:00:00.000Z"),
            version(4, "agent:a", "2026-12-06T13:00:00.000Z"),
        ];
        assert_eq!(
            undo_target(&h, "agent:a", since).map(|v| v.version),
            Some(2)
        );
        let made = vec![version(1, "agent:a", "2026-12-06T12:00:00.000Z")];
        assert!(undo_target(&made, "agent:a", since).is_none());
        let old = vec![
            version(1, "agent:a", "2026-12-01T12:00:00.000Z"),
            version(2, "agent:a", "2026-12-06T12:00:00.000Z"),
        ];
        assert_eq!(
            undo_target(&old, "agent:a", since).map(|v| v.version),
            Some(1)
        );
    }

    #[test]
    fn find_gives_names_never_values_and_save_merges_fields() {
        let (mut s, _) =
            Session::create(temp_store("relay"), "correct horse battery", None).unwrap();
        let vault = s.personal_vault().unwrap().id.clone();
        s.add(
            None,
            login("GitHub", "https://github.com", "me", "hunter22"),
        )
        .unwrap();
        let found = find_items(&s, &json!({ "query": "git", "vaultIds": [vault] }));
        let text = found.to_string();
        assert!(text.contains("secret://Personal/GitHub/password"));
        assert!(!text.contains("hunter22"));
        assert_eq!(
            find_items(&s, &json!({ "query": "", "vaultIds": [] }))["items"]
                .as_array()
                .unwrap()
                .len(),
            0
        );

        let req = Request {
            request_id: "r".into(),
            tool: "save_item".into(),
            input: json!({ "vaultId": vault, "item": "github", "fields": { "password": "new-pw", "token": "t1" }, "username": "me2" }),
            agent: "Claude Code".into(),
            source: "agent:s1".into(),
        };
        let id = save_item(&mut s, &req).unwrap();
        let e = s.entry(&id).unwrap();
        assert_eq!(e.data.password(), Some("new-pw"));
        assert_eq!(e.data.field("token").map(|f| f.value.as_str()), Some("t1"));
        assert_eq!(e.data.username, "me2");
        assert_eq!(e.data.urls, vec!["https://github.com".to_string()]);
        assert_eq!(e.row.source, "agent:s1");
        assert!(find_item(&s, &vault, "nope").is_err());
        assert!(find_item(&s, "other", "GitHub").is_err());
    }
}

/// Runs against a real server with an agent: see `cloud::live`. `SOROI_SECRETS_LIVE_MCP` is a
/// command that calls one MCP tool: `<cmd> <tool> <json arguments>`.
#[cfg(test)]
mod live {
    use super::*;
    use crate::vault::tests::{login, temp_store};
    use std::time::Instant;

    fn call(cmd: &str, tool: &str, args: Value) -> std::thread::JoinHandle<String> {
        let (cmd, tool) = (cmd.to_string(), tool.to_string());
        std::thread::spawn(move || {
            let out = std::process::Command::new(cmd)
                .env("CONN_ID", "0190aaaa-0000-7000-8000-00000000c0de")
                .args([tool, args.to_string()])
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr)
        })
    }

    /// Ticks the relay until the agent's call returns, and allows every approval.
    fn run(
        relay: &mut Relay,
        ctx: &egui::Context,
        conn: &Connection,
        s: &mut Session,
        h: std::thread::JoinHandle<String>,
    ) -> String {
        let end = Instant::now() + Duration::from_secs(60);
        while !h.is_finished() && Instant::now() < end {
            if let Some(e) = relay.tick(ctx, Some(conn), Some(s)) {
                println!("toast: {e}");
            }
            if !relay.waiting.is_empty() {
                println!("asked: {}", relay.waiting[0].summary);
                relay.decide(Some(conn), Some(s), true);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        for _ in 0..20 {
            relay.tick(ctx, Some(conn), Some(s));
            std::thread::sleep(Duration::from_millis(50));
        }
        h.join().unwrap()
    }

    #[test]
    #[ignore]
    fn live_relay_answers_an_agent() {
        let (Ok(dir), Ok(cmd)) = (
            std::env::var("SOROI_SECRETS_LIVE"),
            std::env::var("SOROI_SECRETS_LIVE_MCP"),
        ) else {
            return;
        };
        let mut conn =
            Connection::parse(&std::fs::read_to_string(format!("{dir}/conn-a")).unwrap()).unwrap();
        conn.register().unwrap();
        let api = conn.api();
        let sk = std::fs::read_to_string(format!("{dir}/kit")).unwrap();
        let acc = api.account_get().unwrap().unwrap();
        let mut s = Session::join(
            temp_store("live-relay"),
            &api,
            acc,
            "live test master password",
            &sk,
            None,
        )
        .unwrap();
        let name = format!("Relay {}", chrono::Utc::now().timestamp_millis());
        let id = s
            .add(
                None,
                login(&name, "https://relay.test", "before", "pw-relay-secret"),
            )
            .unwrap();
        s.sync(&api).unwrap();

        let ctx = egui::Context::default();
        let mut relay = Relay::default();
        relay.tick(&ctx, Some(&conn), Some(&mut s));
        std::thread::sleep(Duration::from_secs(2));

        let found = run(
            &mut relay,
            &ctx,
            &conn,
            &mut s,
            call(&cmd, "find_items", json!({ "query": name })),
        );
        println!("find_items: {found}");
        assert!(found.contains("secret://Personal/") && !found.contains("pw-relay-secret"));

        let saved = run(
            &mut relay,
            &ctx,
            &conn,
            &mut s,
            call(
                &cmd,
                "save_item",
                json!({ "vault": "Personal", "item": name, "username": "after", "fields": { "token": "t-1" } }),
            ),
        );
        println!("save_item: {saved}");
        let e = s.entry(&id).unwrap();
        assert_eq!(e.data.username, "after");
        assert!(e.row.source.starts_with("agent:"), "{}", e.row.source);

        let trashed = run(
            &mut relay,
            &ctx,
            &conn,
            &mut s,
            call(
                &cmd,
                "trash_item",
                json!({ "vault": "Personal", "item": name }),
            ),
        );
        println!("trash_item: {trashed}");
        assert!(s.entry(&id).unwrap().row.deleted_at.is_some());

        let undone = run(
            &mut relay,
            &ctx,
            &conn,
            &mut s,
            call(&cmd, "undo_changes", json!({ "hours": 1 })),
        );
        println!("undo_changes: {undone}");
        s.sync(&api).unwrap();
        let e = s.entry(&id).unwrap();
        assert!(e.row.deleted_at.is_none());
        assert_eq!(e.data.username, "before");
        assert_eq!(s.unsynced_count(), 0);
        let h = api.history(&id).unwrap();
        println!(
            "server history: {:?}",
            h.iter()
                .map(|v| (v.version, v.source.clone(), v.deleted))
                .collect::<Vec<_>>()
        );
        relay.stop();
    }
}
