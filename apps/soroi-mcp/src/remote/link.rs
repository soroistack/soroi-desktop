//! The link to Soroi: asks for requests in a loop, runs the allowed ones and sends the answers.

use std::fs::{File, TryLockError};
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};

use super::settings::{Settings, State, state_file};
use super::{allowable, guard, history};
use crate::tools;

/// Soroi holds a call for up to 25 seconds when there is nothing to do.
const HOLD: Duration = Duration::from_secs(40);
const CONFIRM_WITHIN: Duration = Duration::from_secs(600);

#[derive(Deserialize)]
struct Request {
    id: String,
    tool: String,
    #[serde(default)]
    arguments: Value,
    /// "read" or "write": what the person lets this agent do, set in Soroi Account.
    access: String,
    agent: String,
}

#[derive(Deserialize)]
struct Next {
    requests: Vec<Request>,
}

/// The lock that the link holds while it runs.
fn lock() -> Result<Option<File>, String> {
    let path = state_file("remote.lock");
    std::fs::create_dir_all(path.parent().unwrap_or(&path)).map_err(|e| e.to_string())?;
    let f = File::options().create(true).write(true).truncate(false).open(path).map_err(|e| e.to_string())?;
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e.to_string()),
    }
}

pub fn is_running() -> bool {
    matches!(lock(), Ok(None))
}

/// Returns the status and the body.
fn post(s: &Settings, path: &str, body: &Value, timeout: Duration) -> Result<(u16, String), String> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        // A redirect could carry the key to another server.
        .max_redirects(0)
        .build();
    let mut r = ureq::Agent::new_with_config(config)
        .post(format!("{}/api/computer/{path}", s.server))
        .header("Authorization", format!("Bearer {}", s.key))
        .header("Content-Type", "application/json")
        .send(body.to_string())
        .map_err(|e| e.to_string())?;
    let text = r.body_mut().read_to_string().map_err(|e| e.to_string())?;
    Ok((r.status().as_u16(), text))
}

/// Tells Soroi to forget this computer. The link here stops without it too.
pub fn end(s: &Settings) {
    if let Err(e) = post(s, "end", &json!({}), Duration::from_secs(3)) {
        eprintln!("soroi-mcp: cannot tell Soroi: {e}");
    }
}

pub fn run() -> Result<(), String> {
    let Some(_lock) = lock()? else { return Err("it runs already".into()) };
    let s = Settings::load();
    if s.key.is_empty() {
        return Err("it is off".into());
    }
    let mut state = State { now: "connecting".into(), linked: State::load().linked, ..Default::default() };
    state.save();
    history::trim()?;
    let key = s.key.clone();
    std::thread::spawn(move || {
        while Settings::load().key == key {
            std::thread::sleep(Duration::from_millis(200));
        }
        // Drops the open connection and every answer on its way.
        std::process::exit(0);
    });
    let tools = allowable();
    let began = Instant::now();
    loop {
        let now = Settings::load();
        let allowed: Vec<_> = tools.iter().copied().filter(|t| now.allowed.iter().any(|a| a == t.name)).collect();
        let body = json!({ "tools": tools::describe(&allowed) });
        let (next, wait) = match post(&s, "next", &body, HOLD) {
            Ok((200, text)) => {
                state.linked = true;
                match serde_json::from_str::<Next>(&text) {
                    Ok(n) => {
                        for r in n.requests {
                            let s = s.clone();
                            std::thread::spawn(move || answer(&s, r));
                        }
                        ("connected", 0)
                    }
                    Err(_) => ("offline", 3),
                }
            }
            Ok((404, _)) if state.linked => {
                state.ended = true;
                state.note = "Soroi ended this link. Turn it on to link this computer again.".into();
                state.save();
                return Ok(());
            }
            Ok((404, _)) if began.elapsed() > CONFIRM_WITHIN => {
                state.note = "Nobody confirmed this computer in 10 minutes.".into();
                state.save();
                return Ok(());
            }
            Ok((404, _)) => ("confirm", 1),
            _ => ("offline", 3),
        };
        if state.now != next {
            state.now = next.into();
            state.save();
        }
        std::thread::sleep(Duration::from_secs(wait));
    }
}

fn answer(link: &Settings, r: Request) {
    // The newest settings: the person can have taken the tool back a second ago.
    let s = Settings::load();
    if s.key != link.key {
        return;
    }
    let checked = guard::check(&s, &r.tool, &r.arguments, r.access == "write");
    history::add(&r.agent, &r.tool, &r.arguments, checked.as_ref().err().map_or("", String::as_str));
    let result = match checked.and_then(|args| tools::call(&r.tool, &args, &|line| guard::may_show(&s, line))) {
        Ok(content) => json!({ "content": content, "isError": false }),
        Err(e) => json!({ "content": [tools::text(&e)], "isError": true }),
    };
    if let Err(e) = post(link, "answer", &json!({ "id": r.id, "result": result }), HOLD) {
        eprintln!("soroi-mcp: answer: {e}");
    }
}
