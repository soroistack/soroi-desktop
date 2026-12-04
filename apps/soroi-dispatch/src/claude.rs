//! Runs Claude Code for one turn of a task: `claude -p` with stream-json in and out.
//! Permission questions come as `control_request` lines on stdout. The app answers them on stdin.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use eframe::egui;
use serde_json::{Value, json};

use crate::model::{Ask, tool_summary};

/// Tells Claude how to end a turn, so the app can move the card.
pub const SYSTEM: &str = "You work inside Dispatch, a kanban board for Claude Code tasks. \
The user sees one card per task and reads only the last line of your turn on that card. \
End every turn with exactly one last line in one of these forms:\n\
result: <one short line: what is done>\n\
needs input: <one short line: the decision, answer or action you need from the user>\n\
failed: <one short line: why the task cannot be done>\n\
Ask questions with a needs input line, not with a tool.\n\
When the user can look at what you made (a page, a UI change, a picture, a document), add one line \
for each thing to look at, at most 3, just before the last line:\n\
preview: <URL or absolute file path>\n\
Give the URL of a running dev server or of the deployed page when there is one. For a small visual \
change, you can also save a PNG screenshot and give its path.";

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Session(String),
    /// The model id the turn runs on, like `claude-opus-5-5`.
    Model(String),
    Text(String),
    Tool {
        name: String,
        summary: String,
    },
    ToolError(String),
    Ask(Ask),
    Result {
        text: String,
        error: bool,
        cost: f64,
    },
    /// Use of each window, 0 to 1, and when it resets in Unix seconds. `rejected`: the login is over
    /// its limit and this turn will not run.
    Limit {
        five_hour: f32,
        seven_day: f32,
        five_reset: i64,
        seven_reset: i64,
        rejected: bool,
    },
    /// The turn bills an API key, not the subscription. Holds where the key came from.
    ApiKey(String),
    Exit {
        ok: bool,
        detail: String,
    },
}

pub struct Spec {
    pub program: String,
    pub cwd: PathBuf,
    pub resume: Option<String>,
    pub model: String,
    /// `--effort`. Empty: the login's own default.
    pub effort: String,
    pub permission_mode: String,
    /// The folder for this task's preview screenshots. Claude gets write access to it.
    pub previews: Option<PathBuf>,
    /// `CLAUDE_CONFIG_DIR`: the Claude Code login and settings to use. None: plain `claude`.
    pub config_dir: Option<PathBuf>,
    pub message: String,
}

impl Spec {
    pub fn args(&self) -> Vec<String> {
        let mut a: Vec<String> = [
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--permission-prompt-tool",
            "stdio",
            "--disallowedTools",
            "AskUserQuestion",
        ]
        .map(String::from)
        .to_vec();
        for (flag, v) in
            [("--model", &self.model), ("--effort", &self.effort), ("--permission-mode", &self.permission_mode)]
        {
            if !v.trim().is_empty() {
                a.extend([flag.to_string(), v.trim().to_string()]);
            }
        }
        let mut system = SYSTEM.to_string();
        if let Some(dir) = &self.previews {
            system.push_str(&format!("\nSave preview screenshots in {}.", dir.display()));
            a.extend(["--add-dir".into(), dir.display().to_string()]);
        }
        a.extend(["--append-system-prompt".into(), system]);
        if let Some(s) = &self.resume {
            a.extend(["--resume".into(), s.clone()]);
        }
        a
    }
}

pub enum Answer {
    Allow,
    Always,
    Deny(String),
}

pub struct Run {
    pid: i32,
    stdin: Arc<Mutex<Option<ChildStdin>>>,
    /// User messages sent that have no result yet. At zero the app closes stdin and Claude exits.
    open: Arc<AtomicUsize>,
}

pub fn start(spec: Spec, task: u64, tx: Sender<(u64, Event)>, ctx: egui::Context) -> Result<Run, String> {
    let mut cmd = Command::new(&spec.program);
    match &spec.config_dir {
        Some(dir) => cmd.env("CLAUDE_CONFIG_DIR", dir),
        None => cmd.env_remove("CLAUDE_CONFIG_DIR"),
    };
    // Claude Code prefers an API key over the subscription login. Dispatch runs on the subscription only.
    cmd.env_remove("ANTHROPIC_API_KEY").env_remove("ANTHROPIC_AUTH_TOKEN");
    let mut child = cmd
        .args(spec.args())
        .current_dir(&spec.cwd)
        // Claude Code refuses to start inside another Claude Code session.
        .env_remove("CLAUDECODE")
        .env_remove("CLAUDE_CODE_ENTRYPOINT")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        // Its own process group, so Stop also ends the commands Claude started.
        .process_group(0)
        .spawn()
        .map_err(|e| format!("cannot start {}: {e}", spec.program))?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let mut stderr = child.stderr.take().ok_or("no stderr")?;
    let run = Run {
        pid: child.id() as i32,
        stdin: Arc::new(Mutex::new(child.stdin.take())),
        open: Arc::new(AtomicUsize::new(0)),
    };
    run.send(&spec.message);

    let err_text = Arc::new(Mutex::new(String::new()));
    let err_slot = err_text.clone();
    std::thread::spawn(move || {
        let mut s = String::new();
        let _ = stderr.read_to_string(&mut s);
        if let Ok(mut slot) = err_slot.lock() {
            *slot = s;
        }
    });

    let stdin = run.stdin.clone();
    let open = run.open.clone();
    let cwd = spec.cwd.clone();
    std::thread::spawn(move || {
        let send = |e: Event| {
            let _ = tx.send((task, e));
            ctx.request_repaint();
        };
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
            for e in parse(&v, &cwd) {
                if matches!(e, Event::Result { .. }) && open.fetch_sub(1, Ordering::SeqCst) <= 1 {
                    open.store(0, Ordering::SeqCst);
                    if let Ok(mut s) = stdin.lock() {
                        *s = None;
                    }
                }
                send(e);
            }
        }
        let status = child.wait();
        // The stderr thread ends with the process. Give it a moment to store the text.
        std::thread::sleep(std::time::Duration::from_millis(50));
        let err = err_text.lock().map(|s| s.clone()).unwrap_or_default();
        let ok = status.as_ref().is_ok_and(|s| s.success());
        let detail = match status {
            Ok(_) if ok => String::new(),
            Ok(s) => last_line(&err).unwrap_or_else(|| format!("Claude Code ended with {s}")),
            Err(e) => e.to_string(),
        };
        send(Event::Exit { ok, detail });
    });
    Ok(run)
}

fn last_line(s: &str) -> Option<String> {
    s.lines().map(str::trim).rfind(|l| !l.is_empty()).map(|l| crate::format::line(l, 240))
}

impl Run {
    fn write(&self, v: Value) -> bool {
        let Ok(mut slot) = self.stdin.lock() else { return false };
        let Some(w) = slot.as_mut() else { return false };
        let ok = writeln!(w, "{v}").and_then(|_| w.flush()).is_ok();
        if !ok {
            *slot = None;
        }
        ok
    }

    /// False when this turn already ended. Then the app starts a new run with `--resume`.
    pub fn send(&self, text: &str) -> bool {
        let msg = json!({
            "type": "user",
            "message": { "role": "user", "content": text },
            "parent_tool_use_id": null,
            "session_id": "",
        });
        self.open.fetch_add(1, Ordering::SeqCst);
        let ok = self.write(msg);
        if !ok {
            self.open.fetch_sub(1, Ordering::SeqCst);
        }
        ok
    }

    pub fn answer(&self, ask: &Ask, a: Answer) -> bool {
        let response = match a {
            Answer::Allow => json!({ "behavior": "allow", "updatedInput": ask.input }),
            Answer::Always => json!({
                "behavior": "allow", "updatedInput": ask.input, "updatedPermissions": ask.suggestions,
            }),
            Answer::Deny(message) => json!({ "behavior": "deny", "message": message }),
        };
        self.write(json!({
            "type": "control_response",
            "response": { "subtype": "success", "request_id": ask.request_id, "response": response },
        }))
    }

    /// Stops the turn like Esc in Claude Code. The session stays and can go on.
    pub fn interrupt(&self) -> bool {
        let id = format!("dispatch-{}", crate::format::now());
        self.write(json!({ "type": "control_request", "request_id": id, "request": { "subtype": "interrupt" } }))
    }

    pub fn kill(&self) {
        // SAFETY: kill(2) with a negative pid signals the process group made by process_group(0).
        unsafe {
            libc::kill(-self.pid, libc::SIGTERM);
        }
    }
}

/// Turns one stream-json line into app events.
pub fn parse(v: &Value, cwd: &Path) -> Vec<Event> {
    let s = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let mut out = Vec::new();
    match v.get("type").and_then(Value::as_str).unwrap_or_default() {
        "system" if s(v, "subtype") == "init" => {
            out.push(Event::Session(s(v, "session_id")));
            let model = s(v, "model");
            if !model.is_empty() {
                out.push(Event::Model(model));
            }
            let key = s(v, "apiKeySource");
            if !key.is_empty() && key != "none" {
                out.push(Event::ApiKey(key));
            }
        }
        "assistant" => {
            for b in v.pointer("/message/content").and_then(Value::as_array).into_iter().flatten() {
                match b.get("type").and_then(Value::as_str) {
                    Some("text") => out.push(Event::Text(s(b, "text"))),
                    Some("tool_use") => {
                        let name = s(b, "name");
                        let input = b.get("input").cloned().unwrap_or(Value::Null);
                        out.push(Event::Tool { summary: tool_summary(&name, &input, cwd), name });
                    }
                    _ => {}
                }
            }
        }
        "user" => {
            for b in v.pointer("/message/content").and_then(Value::as_array).into_iter().flatten() {
                if b.get("type").and_then(Value::as_str) == Some("tool_result")
                    && b.get("is_error").and_then(Value::as_bool) == Some(true)
                {
                    let text = match b.get("content") {
                        Some(Value::String(t)) => t.clone(),
                        Some(Value::Array(parts)) => parts.iter().map(|p| s(p, "text")).collect::<Vec<_>>().join(" "),
                        _ => String::new(),
                    };
                    out.push(Event::ToolError(crate::format::line(&text, 300)));
                }
            }
        }
        "control_request" => {
            let r = v.get("request").cloned().unwrap_or(Value::Null);
            if s(&r, "subtype") == "can_use_tool" {
                let tool = s(&r, "tool_name");
                let input = r.get("input").cloned().unwrap_or(Value::Null);
                let mut summary = tool_summary(&tool, &input, cwd);
                if summary.is_empty() {
                    summary = s(&r, "description");
                }
                out.push(Event::Ask(Ask {
                    request_id: s(v, "request_id"),
                    summary,
                    tool,
                    input,
                    suggestions: r.get("permission_suggestions").cloned().unwrap_or(json!([])),
                }));
            }
        }
        "result" => out.push(Event::Result {
            text: s(v, "result"),
            error: v.get("is_error").and_then(Value::as_bool).unwrap_or(false),
            cost: v.get("total_cost_usd").and_then(Value::as_f64).unwrap_or(0.0),
        }),
        "rate_limit_event" => {
            let w = |k: &str| {
                v.pointer(&format!("/rate_limit_info/unifiedWindows/{k}/utilization")).and_then(Value::as_f64)
            };
            if let (Some(a), Some(b)) = (w("five_hour"), w("seven_day")) {
                let rejected = v.pointer("/rate_limit_info/status").and_then(Value::as_str) == Some("rejected");
                let reset = |k: &str| {
                    v.pointer(&format!("/rate_limit_info/unifiedWindows/{k}/resetsAt"))
                        .and_then(Value::as_i64)
                        .unwrap_or(0)
                };
                out.push(Event::Limit {
                    five_hour: a as f32,
                    seven_day: b as f32,
                    five_reset: reset("five_hour"),
                    seven_reset: reset("seven_day"),
                    rejected,
                });
            }
        }
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_stream() {
        let cwd = Path::new("/w");
        let init = json!({"type": "system", "subtype": "init", "session_id": "s1"});
        assert_eq!(parse(&init, cwd), vec![Event::Session("s1".into())]);
        let keyed =
            json!({"type": "system", "subtype": "init", "session_id": "s2", "apiKeySource": "ANTHROPIC_API_KEY"});
        assert_eq!(parse(&keyed, cwd), vec![Event::Session("s2".into()), Event::ApiKey("ANTHROPIC_API_KEY".into())]);
        let tool = json!({"type": "assistant", "message": {"content": [
            {"type": "text", "text": "Looking."},
            {"type": "tool_use", "name": "Bash", "input": {"command": "ls"}},
        ]}});
        assert_eq!(
            parse(&tool, cwd),
            vec![Event::Text("Looking.".into()), Event::Tool { name: "Bash".into(), summary: "ls".into() }]
        );
        let ask = json!({"type": "control_request", "request_id": "r1", "request": {
            "subtype": "can_use_tool", "tool_name": "Write", "description": "hello.txt",
            "input": {"file_path": "/w/hello.txt", "content": "hi"},
            "permission_suggestions": [{"type": "setMode", "mode": "acceptEdits"}],
        }});
        let Event::Ask(a) = &parse(&ask, cwd)[0] else { panic!() };
        assert_eq!((a.request_id.as_str(), a.tool.as_str(), a.summary.as_str()), ("r1", "Write", "hello.txt"));
        let res = json!({"type": "result", "result": "result: ok", "is_error": false, "total_cost_usd": 0.5});
        assert_eq!(parse(&res, cwd), vec![Event::Result { text: "result: ok".into(), error: false, cost: 0.5 }]);
        let lim = json!({"type": "rate_limit_event", "rate_limit_info": {"unifiedWindows": {
            "five_hour": {"utilization": 0.5}, "seven_day": {"utilization": 0.25}}}});
        assert_eq!(
            parse(&lim, cwd),
            vec![Event::Limit { five_hour: 0.5, seven_day: 0.25, five_reset: 0, seven_reset: 0, rejected: false }]
        );
        let err = json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "is_error": true, "content": "denied"}]}});
        assert_eq!(parse(&err, cwd), vec![Event::ToolError("denied".into())]);
    }

    #[test]
    fn builds_args() {
        let spec = Spec {
            program: "claude".into(),
            cwd: "/w".into(),
            resume: Some("s1".into()),
            model: " opus ".into(),
            effort: "high".into(),
            permission_mode: String::new(),
            previews: Some("/cache/p/7".into()),
            config_dir: None,
            message: "hi".into(),
        };
        let a = spec.args();
        assert!(a.windows(2).any(|w| w == ["--model", "opus"]));
        assert!(a.windows(2).any(|w| w == ["--resume", "s1"]));
        assert!(a.windows(2).any(|w| w == ["--effort", "high"]));
        assert!(a.windows(2).any(|w| w == ["--add-dir", "/cache/p/7"]));
        let system = a.iter().position(|x| x == "--append-system-prompt").map(|i| &a[i + 1]).unwrap();
        assert!(system.contains("preview:") && system.ends_with("in /cache/p/7."));
        assert!(!a.iter().any(|x| x == "--permission-mode"));
    }
}
