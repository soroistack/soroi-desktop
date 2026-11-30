//! Ask Claude: runs the Claude Code CLI and streams its answer into the window.

pub mod chat;
pub mod markdown;

use std::io::{BufRead, BufReader, Read};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};

use eframe::egui;

use crate::features::apps::Launch;
use crate::items::{Accent, Action, Item, Run, Visual};
use crate::settings::Claude;
use crate::theme::parts::Icon;

const TOOLS: &str = "Read,Glob,Grep,WebFetch,WebSearch,Bash";

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Text(String),
    /// A new text block starts. It gets a blank line before it.
    BlockStart,
    Tool(String),
    Session(String),
    Error(String),
    Done,
}

#[derive(Clone, Debug, Default)]
pub struct Exchange {
    pub q: String,
    pub a: String,
    pub tool: Option<String>,
    pub error: Option<String>,
    pub done: bool,
}

#[derive(Default)]
pub struct Chat {
    pub exchanges: Vec<Exchange>,
    pub session: Option<String>,
    rx: Option<Receiver<Event>>,
    pid: Option<u32>,
}

/// The fallback row under the results: asks Claude the query as typed.
pub fn fallback(q: &str) -> Item {
    Item {
        id: "claude:ask".into(),
        title: "Ask Claude".into(),
        subtitle: q.trim().to_string(),
        keywords: Vec::new(),
        visual: Visual::Glyph(Icon::Sparkle, Accent::Iris),
        kind: "AI",
        actions: vec![Action::new("Ask Claude", Icon::Sparkle, Run::AskClaude(q.trim().to_string())).hint("Tab")],
    }
}

fn system_prompt() -> String {
    format!(
        "Answer concisely: lead with the answer in the fewest words possible, minimal markdown, no preamble or recap. \
         Use tools only when the question needs local or live information. \
         Today is {}. The user runs Linux and asks from a desktop launcher.",
        today()
    )
}

pub fn args(prompt: &str, session: Option<&str>, c: &Claude) -> Vec<String> {
    let mut a: Vec<String> = [
        "-p",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--safe-mode",
        "--tools",
        TOOLS,
        "--permission-mode",
        "plan",
        "--model",
        &c.model,
        "--effort",
        &c.effort,
        "--system-prompt",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    a.push(system_prompt());
    if let Some(id) = session {
        a.push("--resume".into());
        a.push(id.into());
    }
    a.push("--".into());
    a.push(prompt.into());
    a
}

fn config_dir(c: &Claude) -> Option<String> {
    let dir = c.config_dir.trim();
    if dir.is_empty() {
        return std::env::var("CLAUDE_CONFIG_DIR").ok().filter(|d| !d.is_empty());
    }
    Some(match dir.strip_prefix("~/") {
        Some(rest) => dirs::home_dir().map(|h| h.join(rest).to_string_lossy().into_owned()).unwrap_or(dir.into()),
        None => dir.into(),
    })
}

/// Claude keeps sessions per folder, so every run and resume uses the home folder.
fn home() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"))
}

/// Events in one line of `claude -p --output-format stream-json --include-partial-messages`.
pub fn parse_line(line: &str) -> Vec<Event> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(line) else { return Vec::new() };
    let mut out = Vec::new();
    if let Some(id) = v.get("session_id").and_then(|s| s.as_str()) {
        out.push(Event::Session(id.to_string()));
    }
    let s = |val: &serde_json::Value, k: &str| val.get(k).and_then(|x| x.as_str()).map(str::to_string);
    match s(&v, "type").as_deref() {
        Some("stream_event") => {
            let Some(e) = v.get("event") else { return out };
            match s(e, "type").as_deref() {
                Some("content_block_delta") => {
                    let d = &e["delta"];
                    if s(d, "type").as_deref() == Some("text_delta") {
                        out.extend(s(d, "text").map(Event::Text));
                    }
                }
                Some("content_block_start") => {
                    let b = &e["content_block"];
                    match s(b, "type").as_deref() {
                        Some("text") => out.push(Event::BlockStart),
                        Some("tool_use") | Some("server_tool_use") => out.extend(s(b, "name").map(Event::Tool)),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        Some("result") => {
            if v.get("is_error").and_then(|b| b.as_bool()) == Some(true) {
                let msg = s(&v, "result")
                    .filter(|r| !r.is_empty())
                    .or_else(|| s(&v, "subtype"))
                    .unwrap_or("Claude reported an error".into());
                out.push(Event::Error(msg));
            }
            out.push(Event::Done);
        }
        _ => {}
    }
    out
}

/// Plain words for a tool name, shown while Claude uses it.
pub fn tool_label(name: &str) -> String {
    match name {
        "WebSearch" | "web_search" => "Searching the web".into(),
        "WebFetch" | "web_fetch" => "Reading a page".into(),
        "Read" => "Reading a file".into(),
        "Glob" | "Grep" => "Looking through files".into(),
        "Bash" => "Running a command".into(),
        other => format!("Using {other}"),
    }
}

impl Chat {
    /// A made-up conversation for screenshots. It starts no process.
    pub fn demo() -> Chat {
        let a = "Use `ss`:\n\n```\nss -ltnp 'sport = :3000'\n```\n\nThe last column shows the process and its PID. Then stop it:\n\n- **Politely:** `kill <pid>`\n- **Right away:** `kill -9 <pid>`\n\nOr do both steps at once with `fuser -k 3000/tcp`.";
        let ex = Exchange {
            q: "What listens on port 3000 and how do I stop it?".into(),
            a: a.into(),
            done: true,
            ..Exchange::default()
        };
        Chat { exchanges: vec![ex], session: Some("demo".into()), rx: None, pid: None }
    }

    pub fn busy(&self) -> bool {
        self.rx.is_some()
    }

    pub fn last_answer(&self) -> Option<&str> {
        self.exchanges.iter().rev().map(|e| e.a.trim()).find(|a| !a.is_empty())
    }

    pub fn ask(&mut self, ctx: &egui::Context, c: &Claude, q: &str) {
        self.stop();
        self.exchanges.push(Exchange { q: q.to_string(), ..Exchange::default() });
        let mut cmd = Command::new(&c.binary);
        cmd.args(args(q, self.session.as_deref(), c))
            .current_dir(home())
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(d) = config_dir(c) {
            cmd.env("CLAUDE_CONFIG_DIR", d);
        }
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let mut child = match cmd.spawn() {
            Ok(ch) => ch,
            Err(e) => {
                let msg = if e.kind() == std::io::ErrorKind::NotFound {
                    format!(
                        "Cannot find `{}`. Install Claude Code, or set claude_binary in ~/.config/beacon/settings.",
                        c.binary
                    )
                } else {
                    format!("Cannot start {}: {e}", c.binary)
                };
                let _ = tx.send(Event::Error(msg));
                let _ = tx.send(Event::Done);
                return;
            }
        };
        self.pid = Some(child.id());
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut finished = false;
            if let Some(out) = child.stdout.take() {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    for ev in parse_line(&line) {
                        finished |= ev == Event::Done;
                        if tx.send(ev).is_err() {
                            return;
                        }
                    }
                    ctx.request_repaint();
                }
            }
            let mut err = String::new();
            if let Some(mut e) = child.stderr.take() {
                let _ = e.read_to_string(&mut err);
            }
            let status = child.wait();
            if !finished {
                let tail = err.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim().to_string();
                let msg = match status {
                    Ok(s) if !s.success() && !tail.is_empty() => tail,
                    Ok(s) if !s.success() => format!("Claude stopped ({s})"),
                    _ => String::new(),
                };
                if !msg.is_empty() {
                    let _ = tx.send(Event::Error(msg));
                }
                let _ = tx.send(Event::Done);
            }
            ctx.request_repaint();
        });
    }

    pub fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };
        let mut done = false;
        while let Ok(ev) = rx.try_recv() {
            let Some(ex) = self.exchanges.last_mut() else { continue };
            match ev {
                Event::Text(t) => {
                    ex.a.push_str(&t);
                    ex.tool = None;
                }
                Event::BlockStart if !ex.a.trim().is_empty() => ex.a.push_str("\n\n"),
                Event::BlockStart => {}
                Event::Tool(name) => ex.tool = Some(tool_label(&name)),
                Event::Session(id) => self.session = Some(id),
                Event::Error(e) => ex.error = Some(e),
                Event::Done => done = true,
            }
        }
        if done {
            if let Some(ex) = self.exchanges.last_mut() {
                ex.done = true;
                ex.tool = None;
            }
            self.rx = None;
            self.pid = None;
        }
    }

    /// Stops a running answer. What arrived so far stays.
    pub fn stop(&mut self) {
        if let Some(pid) = self.pid.take() {
            unsafe { libc::kill(pid as i32, libc::SIGTERM) };
        }
        self.rx = None;
        if let Some(ex) = self.exchanges.last_mut().filter(|e| !e.done) {
            ex.done = true;
            ex.tool = None;
            if ex.a.trim().is_empty() && ex.error.is_none() {
                ex.error = Some("Stopped".into());
            }
        }
    }

    /// Opens this conversation in Claude Code in a terminal.
    pub fn resume_in_terminal(&self, c: &Claude) -> Option<Run> {
        let id = self.session.as_ref()?;
        let mut argv = Vec::new();
        if let Some(d) = config_dir(c) {
            argv.extend(["env".to_string(), format!("CLAUDE_CONFIG_DIR={d}")]);
        }
        argv.extend([c.binary.clone(), "--resume".into(), id.clone()]);
        Some(Run::Launch(Launch { argv, terminal: true, dir: Some(home()) }))
    }
}

impl Drop for Chat {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Today's date as YYYY-MM-DD, from the system clock in UTC.
fn today() -> String {
    let days = (crate::search::usage::now() / 86_400) as i64;
    // Howard Hinnant's days-to-civil algorithm.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_lines_become_events() {
        let delta = r#"{"type":"stream_event","session_id":"s1","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Hi"}}}"#;
        assert_eq!(parse_line(delta), [Event::Session("s1".into()), Event::Text("Hi".into())]);
        let tool = r#"{"type":"stream_event","event":{"type":"content_block_start","content_block":{"type":"tool_use","name":"WebSearch"}}}"#;
        assert_eq!(parse_line(tool), [Event::Tool("WebSearch".into())]);
        let fail = r#"{"type":"result","is_error":true,"result":"Not logged in"}"#;
        assert_eq!(parse_line(fail), [Event::Error("Not logged in".into()), Event::Done]);
        let ok = r#"{"type":"result","is_error":false,"result":"Hi"}"#;
        assert_eq!(parse_line(ok), [Event::Done]);
        assert!(parse_line("not json").is_empty());
    }

    #[test]
    fn args_resume_and_end_with_the_prompt() {
        let c = crate::settings::Settings::default().claude;
        let a = args("-what?", Some("abc"), &c);
        assert_eq!(&a[a.len() - 4..], ["--resume", "abc", "--", "-what?"]);
        assert!(a.windows(2).any(|w| w == ["--model", "haiku"]));
    }

    #[test]
    fn date_is_iso() {
        let d = today();
        assert_eq!(d.len(), 10);
        assert!(d.starts_with("20"));
    }
}
