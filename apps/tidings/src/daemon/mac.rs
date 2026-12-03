//! `tidings daemon` on macOS. Notification Center draws the popups. Tidings adds the history,
//! the app rules and do not disturb. Scripts send with `tidings send`, the window talks over the socket.

use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use super::core::{Core, Incoming, Reason};
use crate::model::Urgency;
use crate::{archive, client, format, rules};

/// Shows what the core put on screen, then takes it off again. Notification Center keeps its own popups.
fn flush(c: &mut Core) {
    let now = Instant::now();
    let shown: Vec<(u32, String, String)> =
        c.popups.iter().map(|p| (p.id, p.note.summary.clone(), p.note.body.clone())).collect();
    for (id, summary, body) in shown {
        soroi_desktop_mac::notify(&summary, &body);
        c.close(id, Reason::Expired, now);
    }
    c.out.clear();
}

pub fn urgency_of(s: &str) -> Option<Urgency> {
    match s {
        "low" => Some(Urgency::Low),
        "critical" => Some(Urgency::Critical),
        "normal" => Some(Urgency::Normal),
        _ => None,
    }
}

fn handle(c: &mut Core, req: &Value) -> Value {
    let s = |k: &str| req[k].as_str().unwrap_or_default().to_string();
    let now = Instant::now();
    let result: Result<(), String> = match req["op"].as_str() {
        Some("status") => return json!({ "paused": c.paused, "waiting": c.waiting.len() }),
        Some("notify") => {
            let n = Incoming {
                app: if s("app").is_empty() { "Script".into() } else { s("app") },
                summary: format::plain(&s("summary")),
                body: format::plain(&s("body")),
                urgency: urgency_of(&s("urgency")),
                expire: -1,
                ..Default::default()
            };
            let rule = rules::rule_of(&n.app);
            let at_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
            let (_, save) = c.notify(n, rule, now, at_ms);
            save.map_or(Ok(()), |note| archive::append(&[note]))
        }
        Some("paused") => {
            c.set_paused(req["on"].as_bool().unwrap_or(false), now);
            Ok(())
        }
        Some("show_again") => match archive::load().into_iter().find(|n| n.key == s("key")) {
            Some(note) => {
                c.show_again(note, None, now);
                Ok(())
            }
            None => Err("it is no longer in the history".into()),
        },
        Some("close_all") => {
            c.close_all(now);
            Ok(())
        }
        Some("delete") => {
            let keys: HashSet<String> =
                req["keys"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect();
            archive::remove(&keys)
        }
        Some("clear") => archive::clear(),
        _ => Err("unknown request".into()),
    };
    flush(c);
    match result {
        Ok(()) => json!({}),
        Err(e) => json!({ "error": e }),
    }
}

fn serve(c: &mut Core, s: UnixStream) {
    let mut line = String::new();
    if BufReader::new(&s).read_line(&mut line).is_err() {
        return;
    }
    let reply = match serde_json::from_str::<Value>(&line) {
        Ok(req) => handle(c, &req),
        Err(e) => json!({ "error": e.to_string() }),
    };
    let _ = writeln!(&s, "{reply}");
}

pub fn run(_output: Option<String>) -> Result<(), String> {
    let path = client::socket_path();
    if UnixStream::connect(&path).is_ok() {
        return Err("another Tidings daemon already runs".into());
    }
    // Nobody answers, so the file is left over from a crash.
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut core = Core::default();
    // One request at a time keeps the history file writes in order.
    for s in listener.incoming().flatten() {
        serve(&mut core, s);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paused_notes_wait_and_show_after() {
        let mut c = Core::default();
        handle(&mut c, &json!({ "op": "paused", "on": true }));
        let at = Instant::now();
        let n = Incoming { app: "x".into(), summary: "hi".into(), expire: -1, ..Default::default() };
        c.notify(n, crate::model::Rule::Show, at, 0);
        assert_eq!(c.waiting.len(), 1);
        assert_eq!(handle(&mut c, &json!({ "op": "status" }))["waiting"], 1);
        assert_eq!(urgency_of("critical"), Some(Urgency::Critical));
        assert!(handle(&mut c, &json!({ "op": "bogus" }))["error"].is_string());
    }
}
