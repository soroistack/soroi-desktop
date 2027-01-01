//! Runs Claude Code for one turn of a task: `claude -p` with stream-json in and out, through a
//! runner process (see runner.rs). Permission questions come as `control_request` lines on stdout.
//! The app answers them on stdin.

use std::collections::HashSet;
use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui;
use serde_json::{Value, json};

use crate::model::{Ask, tool_summary};
use crate::runner;

/// Tells Claude how to end a turn, so the app can move the card.
pub const SYSTEM: &str = "You work inside Dispatch, a kanban board for Claude Code tasks. \
The user sees one card per task and reads only the last line of your turn on that card. \
End every turn with exactly one last line in one of these forms:\n\
can close: <one short line: what is done>\n\
not merged: <one short line: what is built and what to look at>\n\
not released: <one short line: what is merged and what is left>\n\
result: <one short line: what is done and what is still open>\n\
needs input: <one short line: the decision, answer or action you need from the user>\n\
failed: <one short line: why the task cannot be done>\n\
Ask questions with a needs input line, not with a tool. The words before the colon are the label on \
the card, and the user closes the card when it says can close. When you need no answer and did not fail, \
check git and take the first of these that is true:\n\
1. not merged: this task changed files in a git repository and the change is not on the remote default \
branch. Uncommitted edits, a local commit and a pushed branch all count, also when the user asked for no more.\n\
2. not released: the change is on the remote default branch, but the project's release or deploy is still open.\n\
3. result: something else is still open, like a draft to send or a check only the user can do. Name it.\n\
4. can close: nothing is left.\n\
When the user can look at what you made (a page, a UI change, a picture, a document), add one line \
for each thing to look at, at most 3, just before the last line:\n\
preview: [<what it shows or does, 3 to 6 plain words>](<URL, absolute file path or shell command>)\n\
The user picks from a list by the words in brackets, so write them for someone who forgot the details, like \
Orders page with the new filter or Start the phone app with test data. Never put a file name, an address, \
a command or a bare word like Report there.\n\
Give the URL of a running dev server or of the deployed page, or the path of the picture or \
document the task asked for. Never write an HTML report or a summary file to have something to show: \
the user wants to see the change itself. For a desktop app, CLI or TUI, give the shell command that \
starts it: Dispatch runs it in the task's folder, an installed window app directly and anything \
else in a terminal. For a review in Twofold give only twofold <review.json>, never a script around it: \
what must start first goes in the \"serve\" command of the review (twofold --guide). Give a PNG screenshot only for a small visual change with nothing else to \
open. Put the newest thing first. Your newest preview \
lines replace all older ones, so repeat one that still counts. Point only at what already exists: \
a preview line never needs an extra tool, skill or review step. Leave it out when there is nothing \
to look at.\n\
When you learn that the task belongs to an issue or ticket (from the user, a branch name, a commit, \
Linear, GitHub or any other tracker), add one line with its id, like the id people say aloud:\n\
ticket: <id, like KAA-50 or #123>\n\
When you end a turn only to wait for a background command (a test run, a build, a sleep before \
you check a deploy) and you go on by yourself when it finishes, end with this line instead:\n\
waiting: <what you wait for>\n\
Never write a needs input line when you need nothing from the user.\n\
Cards have numbers for commands and for briefs to other chats, but Dispatch never shows them to the user. \
When you tell the user about another card, write its title in quotes, shortened when it is long, never its number.";

/// Added when Dispatch sets the ticket to Done itself, so Claude leaves the status alone.
const ISSUES_RULE: &str = "\nNever move a Soroi Issues issue to In Review or Done unless the user asks for it in this \
chat. When the user marks this card done, Dispatch checks the ticket and sets it to Done only when all of it is \
finished. When a part of the ticket is left, say in your last message which one.";

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Session(String),
    /// The model id the turn runs on, like `claude-opus-5-5`.
    Model(String),
    /// The time is when Claude wrote it: a window that was closed reads it later.
    Text {
        text: String,
        at: i64,
    },
    /// Tokens in the model's context after this reply: input plus cache reads and writes.
    /// Only the main conversation counts, not subagents.
    Context(u64),
    /// The size at which Claude Code compacts the context, in tokens. It can be below the model's window.
    Window {
        model: String,
        tokens: u64,
    },
    Tool {
        name: String,
        summary: String,
        /// A call from a Code Mode script.
        script: bool,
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
    /// The window has read the runner's output up to here, in bytes.
    Read(u64),
    /// A command Claude sent to the background that ends by itself, like a test run or `sleep 45`
    /// before a deploy check. Claude Code starts a new turn by itself when it ends.
    WaitStarted(String),
    /// A background task ended.
    TaskEnded(String),
    /// Claude started a sub-agent.
    AgentStarted(crate::model::Agent),
    /// How far a sub-agent got: tool calls, tokens and time so far.
    AgentProgress {
        id: String,
        tools: u64,
        tokens: u64,
        ms: u64,
    },
    /// A tool call of the sub-agent that the Agent call `parent` started.
    AgentStep {
        parent: String,
        text: String,
    },
    /// The text a sub-agent gave back, by the Agent call that started it.
    AgentReport {
        tool_use: String,
        text: String,
    },
    AgentEnded {
        id: String,
        state: crate::model::AgentState,
        report: String,
    },
    /// The runner had closed Claude Code's stdin when this message came. It needs a new run.
    Dropped {
        text: String,
        uuid: String,
    },
    /// Claude Code's state of a message you sent: `queued`, `started` (Claude took it in),
    /// `completed` or `cancelled`.
    Lifecycle {
        uuid: String,
        state: String,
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
    /// `--chrome`: the login turned Claude in Chrome on.
    pub chrome: bool,
    /// A browser chat: Code Mode off and `--chrome`.
    pub browser: bool,
    /// The login's name. A chat Claude makes with `--spawn` gets it too.
    pub account: String,
    /// Dispatch sets the card's Soroi issue to Done when the card is marked done.
    pub close_tickets: bool,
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
        // Code Mode: Claude chains tool calls in one script. `claude -p` reads the switch only from --settings.
        // Claude Code turns Claude in Chrome off in Code Mode, so a browser chat runs without it.
        let code_mode = if self.browser { "0" } else { "1" };
        a.extend(["--settings".into(), format!(r#"{{"env":{{"CLAUDE_CODE_EXPERIMENTAL_CODE_MODE":"{code_mode}"}}}}"#)]);
        for (flag, v) in
            [("--model", &self.model), ("--effort", &self.effort), ("--permission-mode", &self.permission_mode)]
        {
            if !v.trim().is_empty() {
                a.extend([flag.to_string(), v.trim().to_string()]);
            }
        }
        if self.chrome || self.browser {
            a.push("--chrome".into());
        }
        let mut system = SYSTEM.to_string();
        if self.close_tickets {
            system.push_str(ISSUES_RULE);
        }
        system.push_str(&spawn_help(&runner::program()));
        if !self.browser {
            system.push_str(&browser_help(&runner::program()));
        }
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

/// Tells Claude how to make another chat on the board. The current chat stays open.
fn spawn_help(program: &Path) -> String {
    format!(
        "\nWhen the user asks for another chat or a new task for something (\"make another chat for this\"), \
make it with this command, with a brief on stdin:\n\
{} --spawn <<'EOF'\n\
<the brief>\n\
EOF\n\
The new chat cannot see this one. Write the brief as the user's first message to a new Claude: the goal \
in the first line (it becomes the card title), then what you know that it needs: folders, branches, files, \
decisions so far and what is still open. Add --title \"<title>\" for another card title. The new card \
starts at once in your current folder on the same login. This chat stays open: say in one line what you \
handed off and go on with this task, or end the turn when nothing else is left.",
        program.display()
    )
}

/// Tells a Code Mode chat how to hand a browser step to a browser chat and get its result back.
fn browser_help(program: &Path) -> String {
    format!(
        "\nThis chat has no browser: Claude Code turns Claude in Chrome off in Code Mode. When a step needs a \
browser (a page behind a login, clicks, forms, a live page to look at) and no fetch, API or connector does the job, \
hand it to a browser chat with this command, with a brief on stdin:\n\
{} --spawn --browser <<'EOF'\n\
<the brief>\n\
EOF\n\
It runs in the background, off the board, with Claude in Chrome and without Code Mode. It cannot see this chat, \
so the brief must stand alone: the URLs, what to do or find, and exactly what to report back. Its last message comes \
back to this chat as a message from the user once it is finished or failed. Meanwhile go on with what \
does not need it, or end the turn with \"waiting: browser chat\". A login, CAPTCHA or question there shows up for \
the user as its own card.",
        program.display()
    )
}

pub enum Answer {
    Allow,
    Always,
    Deny(String),
}

/// One turn, run by a `soroi-dispatch --runner` process that outlives the window.
pub struct Run {
    pub dir: PathBuf,
    /// User messages sent that have no result yet. At zero the window lets Claude Code end the turn.
    open: Arc<AtomicUsize>,
    /// The turn takes no more input. Then the app starts a new run with `--resume`.
    closed: Arc<AtomicBool>,
    write_lock: Arc<Mutex<()>>,
}

impl Run {
    /// True while Claude Code still has a message of yours to answer in this run.
    pub fn busy(&self) -> bool {
        self.open.load(Ordering::SeqCst) > 0
    }
}

/// A random v4 UUID. Claude Code names a message by it in `command_lifecycle` and `cancel_async_message`.
pub fn new_uuid() -> String {
    let mut b = [0u8; 16];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut b);
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

/// Pasted images go to Claude as image blocks next to the text, like a paste in Claude Code.
fn user_message(text: &str, uuid: &str) -> Value {
    let (rest, paths) = crate::model::split_images(text);
    let content = if paths.is_empty() {
        json!(text)
    } else {
        let mut blocks: Vec<Value> = paths
            .iter()
            .filter_map(|p| std::fs::read(p).ok())
            .map(|b| {
                json!({ "type": "image", "source": {
                    "type": "base64", "media_type": "image/png", "data": crate::model::base64(&b),
                }})
            })
            .collect();
        if !rest.is_empty() {
            blocks.push(json!({ "type": "text", "text": rest }));
        }
        json!(blocks)
    };
    json!({
        "type": "user",
        "uuid": uuid,
        "message": { "role": "user", "content": content },
        "parent_tool_use_id": null,
        "session_id": "",
    })
}

/// Starts a turn in a runner of its own. Its events come on `tx` like a running process's.
pub fn start(spec: Spec, task: u64, tx: Sender<(u64, Event)>, ctx: egui::Context) -> Result<Run, String> {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let dir = runner::runs_dir().ok_or("no data folder")?.join(format!("{task}-{stamp}"));
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    let file = json!({
        "program": spec.program,
        "cwd": spec.cwd,
        "args": spec.args(),
        "config_dir": spec.config_dir.as_ref().map(|d| d.display().to_string()).unwrap_or_default(),
        "task": task.to_string(),
        "account": spec.account,
        "message": user_message(&spec.message, &new_uuid()),
    });
    std::fs::write(dir.join("spec.json"), file.to_string()).map_err(|e| e.to_string())?;
    runner::mkfifo(&dir.join("in"))?;
    std::fs::File::create(dir.join("out.jsonl")).map_err(|e| e.to_string())?;
    runner::spawn(&dir)?;
    Ok(attach(dir, task, 0, true, spec.cwd, tx, ctx))
}

/// The result text of the turn that ended last before `offset`, when no turn started after it.
pub fn ended_turn(dir: &std::path::Path, offset: u64) -> Option<String> {
    let mut bytes = std::fs::read(dir.join("out.jsonl")).ok()?;
    bytes.truncate(offset as usize);
    let mut last = None;
    for line in bytes.split(|b| *b == b'\n') {
        let Ok(v) = serde_json::from_slice::<Value>(line) else { continue };
        if runner::turn_start(&v) {
            last = None;
        } else if v.get("type").and_then(Value::as_str) == Some("result") && !runner::empty_result(&v) {
            last = Some(v.get("result").and_then(Value::as_str).unwrap_or_default().to_string());
        }
    }
    last
}

/// Follows a runner's output from `offset` on. Dispatch calls it again after a restart. `busy`: a
/// message of yours still waits for its result.
pub fn attach(
    dir: PathBuf,
    task: u64,
    offset: u64,
    busy: bool,
    cwd: PathBuf,
    tx: Sender<(u64, Event)>,
    ctx: egui::Context,
) -> Run {
    let run = Run {
        dir: dir.clone(),
        open: Arc::new(AtomicUsize::new(busy.into())),
        closed: Arc::new(AtomicBool::new(false)),
        write_lock: Arc::new(Mutex::new(())),
    };
    let (open, closed, lock) = (run.open.clone(), run.closed.clone(), run.write_lock.clone());
    std::thread::spawn(move || {
        let send = |e: Event| {
            let _ = tx.send((task, e));
            ctx.request_repaint();
        };
        let Ok(mut file) = std::fs::File::open(dir.join("out.jsonl")) else {
            send(Event::Exit { ok: false, detail: "The turn's output file is gone".into() });
            return;
        };
        let _ = file.seek(SeekFrom::Start(offset));
        let (mut pos, mut buf, mut chunk) = (offset, Vec::new(), vec![0u8; 65536]);
        let mut gone = 0;
        // A result that leaves messages of yours counted waits here until the next turn starts.
        let mut held: Option<(Instant, usize, Vec<Event>)> = None;
        let mut started = HashSet::new();
        let release = |(_, left, events): (Instant, usize, Vec<Event>), merged: bool| {
            if merged {
                let _ = runner::take(&open, left);
            }
            events.into_iter().for_each(&send);
        };
        loop {
            // No new turn came, so Claude Code took those messages into the turn that just ended.
            if held.as_ref().is_some_and(|h| h.0.elapsed() > runner::MERGE_WAIT) {
                release(held.take().unwrap(), true);
            }
            let n = file.read(&mut chunk).unwrap_or(0);
            if n == 0 {
                // A runner that ended without its exit line was killed.
                gone = if runner::alive(&dir, "runner.pid") { 0 } else { gone + 1 };
                if gone > 3 {
                    if let Some(h) = held.take() {
                        release(h, true);
                    }
                    send(Event::Exit { ok: false, detail: "The Dispatch runner stopped".into() });
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
                continue;
            }
            buf.extend_from_slice(&chunk[..n]);
            while let Some(i) = buf.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = buf.drain(..=i).collect();
                pos += line.len() as u64;
                let Ok(v) = serde_json::from_slice::<Value>(&line) else { continue };
                if v.get("type").and_then(Value::as_str) == Some("dispatch_exit") {
                    if let Some(h) = held.take() {
                        release(h, true);
                    }
                    send(Event::Read(pos));
                    let ok = v.get("ok").and_then(Value::as_bool).unwrap_or(false);
                    let detail = v.get("detail").and_then(Value::as_str).unwrap_or_default().to_string();
                    send(Event::Exit { ok, detail });
                    return;
                }
                if runner::turn_start(&v)
                    && let Some(h) = held.take()
                {
                    release(h, false);
                }
                let mut events = Vec::new();
                match v.get("type").and_then(Value::as_str) {
                    Some("dispatch_closed") => {
                        let _held = lock.lock();
                        closed.store(true, Ordering::SeqCst);
                    }
                    Some("dispatch_dropped") => {
                        let text = message_text(v.pointer("/message/message/content").unwrap_or(&Value::Null));
                        let uuid = v.pointer("/message/uuid").and_then(Value::as_str).unwrap_or_default().to_string();
                        events.push(Event::Dropped { text, uuid });
                    }
                    Some("command_lifecycle") => {
                        let field = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
                        let (uuid, state) = (field("command_uuid"), field("state"));
                        if runner::withdrawn(&v, &mut started) {
                            runner::take(&open, 1);
                        }
                        // Not held with a result: a message you took back goes into the box at once.
                        send(Event::Lifecycle { uuid, state });
                    }
                    _ => {}
                }
                for e in parse(&v, &cwd) {
                    if matches!(e, Event::Result { .. }) {
                        let before = runner::take(&open, 1);
                        let left = before.saturating_sub(1);
                        if left > 0 && held.is_none() {
                            held = Some((Instant::now(), left, Vec::new()));
                        }
                    }
                    events.push(e);
                }
                events.push(Event::Read(pos));
                match held.as_mut() {
                    Some(h) => h.2.extend(events),
                    None => events.into_iter().for_each(&send),
                }
            }
        }
    });
    run
}

/// The text blocks of a user message. Its images stay behind: this runs only for a message that
/// came in the same moment the runner closed.
fn message_text(content: &Value) -> String {
    if let Some(s) = content.as_str() {
        return s.to_string();
    }
    let blocks = content.as_array().into_iter().flatten();
    blocks.filter_map(|b| b.get("text").and_then(Value::as_str)).collect::<Vec<_>>().join("\n")
}

/// Writes one line to the runner's pipe. Fails when the runner is gone.
fn write_pipe(dir: &Path, v: &Value) -> bool {
    let Ok(f) = OpenOptions::new().write(true).custom_flags(libc::O_NONBLOCK).open(dir.join("in")) else {
        return false;
    };
    // SAFETY: fcntl changes the flags of a file descriptor we own, so the write below blocks until done.
    unsafe {
        let fd = f.as_raw_fd();
        libc::fcntl(fd, libc::F_SETFL, libc::fcntl(fd, libc::F_GETFL) & !libc::O_NONBLOCK);
    }
    (&f).write_all(format!("{v}\n").as_bytes()).is_ok()
}

impl Run {
    fn write(&self, v: Value) -> bool {
        let _held = self.write_lock.lock();
        !self.closed.load(Ordering::SeqCst) && write_pipe(&self.dir, &v)
    }

    /// The message's uuid, or None when this turn already ended. Then the app starts a new run with `--resume`.
    pub fn send(&self, text: &str) -> Option<String> {
        let uuid = new_uuid();
        self.open.fetch_add(1, Ordering::SeqCst);
        let ok = self.write(user_message(text, &uuid));
        if !ok {
            self.open.fetch_sub(1, Ordering::SeqCst);
        }
        ok.then_some(uuid)
    }

    /// Asks Claude Code to drop a message it has not taken in yet. A `cancelled` lifecycle event confirms it.
    pub fn withdraw(&self, uuid: &str) -> bool {
        self.write(json!({
            "type": "control_request",
            "request_id": format!("dispatch-withdraw-{uuid}"),
            "request": { "subtype": "cancel_async_message", "message_uuid": uuid },
        }))
    }

    pub fn reconnect_mcp(&self, server: &str) -> bool {
        self.write(json!({
            "type": "control_request",
            "request_id": format!("dispatch-mcp-{}", new_uuid()),
            "request": { "subtype": "mcp_reconnect", "serverName": server },
        }))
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
        write_pipe(
            &self.dir,
            &json!({ "type": "control_request", "request_id": id, "request": { "subtype": "interrupt" } }),
        )
    }

    pub fn kill(&self) {
        let pid: i32 =
            std::fs::read_to_string(self.dir.join("claude.pid")).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        if pid > 0 {
            // SAFETY: kill(2) with a negative pid signals the process group the runner made.
            unsafe {
                libc::kill(-pid, libc::SIGTERM);
            }
        }
    }
}

/// A background command that ends by itself, like a test run, a build or a wait, by its
/// description. A dev server or a watcher does not end, so Claude does not go on after it.
/// "start" and "launch" mean a server only when no job word follows, so "Run the launch
/// roles test" is a wait.
fn ends_by_itself(description: &str) -> bool {
    let d = description.to_lowercase();
    if ["wait", "sleep", "poll", "until"].iter().any(|w| d.contains(w)) {
        return true;
    }
    let words: Vec<&str> = d.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let has = |set: &[&str]| words.iter().any(|w| set.iter().any(|s| w.starts_with(s)));
    let server = [
        "server", "servers", "serve", "serving", "dev", "watch", "watcher", "watching", "preview", "daemon", "listen",
        "listener", "tunnel", "emulator", "tail",
    ];
    if words.iter().any(|w| server.contains(w)) {
        return false;
    }
    if has(&["test", "build", "check", "lint", "compile", "install", "migrat", "deploy", "release", "script", "suite"])
    {
        return true;
    }
    !has(&["start", "launch"])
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
        "system" if s(v, "subtype") == "task_started" => {
            let backgrounded = v.get("is_backgrounded").and_then(Value::as_bool).unwrap_or(false);
            if backgrounded && ends_by_itself(&s(v, "description")) {
                out.push(Event::WaitStarted(s(v, "task_id")));
            }
            if s(v, "task_type").contains("agent") {
                out.push(Event::AgentStarted(crate::model::Agent {
                    id: s(v, "task_id"),
                    tool_use: s(v, "tool_use_id"),
                    kind: s(v, "subagent_type"),
                    description: s(v, "description"),
                    prompt: s(v, "prompt"),
                    background: backgrounded,
                    started: crate::format::now(),
                    ..Default::default()
                }));
            }
        }
        "system" if s(v, "subtype") == "task_progress" => {
            let n = |k: &str| v.pointer(&format!("/usage/{k}")).and_then(Value::as_u64).unwrap_or(0);
            out.push(Event::AgentProgress {
                id: s(v, "task_id"),
                tools: n("tool_uses"),
                tokens: n("total_tokens"),
                ms: n("duration_ms"),
            });
        }
        "system" if s(v, "subtype") == "task_notification" => {
            out.push(Event::TaskEnded(s(v, "task_id")));
            let report = v.pointer("/handback_report/text").and_then(Value::as_str).unwrap_or_default();
            out.push(Event::AgentEnded {
                id: s(v, "task_id"),
                state: crate::model::AgentState::from_key(&s(v, "status")),
                report: report.to_string(),
            });
        }
        // A sub-agent's own messages. They go to its card in the agents view, not the chat.
        "assistant" | "user" if !s(v, "parent_tool_use_id").is_empty() => {
            let parent = s(v, "parent_tool_use_id");
            if s(v, "type") == "assistant" {
                for b in v.pointer("/message/content").and_then(Value::as_array).into_iter().flatten() {
                    if b.get("type").and_then(Value::as_str) == Some("tool_use") {
                        let name = s(b, "name");
                        let input = b.get("input").cloned().unwrap_or(Value::Null);
                        let text = format!("{name}  {}", tool_summary(&name, &input, cwd));
                        out.push(Event::AgentStep { parent: parent.clone(), text });
                    }
                }
            }
        }
        "assistant" => {
            let usage = v.pointer("/message/usage").filter(|_| v.get("parent_tool_use_id").is_none_or(Value::is_null));
            if let Some(u) = usage {
                let n = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or_default();
                let used = n("input_tokens") + n("cache_read_input_tokens") + n("cache_creation_input_tokens");
                if used > 0 {
                    out.push(Event::Context(used));
                }
            }
            let at = crate::tokens::unix(&s(v, "timestamp")).unwrap_or_else(crate::format::now);
            for b in v.pointer("/message/content").and_then(Value::as_array).into_iter().flatten() {
                match b.get("type").and_then(Value::as_str) {
                    Some("text") => out.push(Event::Text { text: s(b, "text"), at }),
                    Some("tool_use") => {
                        let name = s(b, "name");
                        let input = b.get("input").cloned().unwrap_or(Value::Null);
                        // Code Mode gives the calls of one script ids of their own.
                        let script = s(b, "id").starts_with("toolu_cc_");
                        out.push(Event::Tool { summary: tool_summary(&name, &input, cwd), name, script });
                    }
                    _ => {}
                }
            }
        }
        "user" => {
            // The answer of an Agent call is the sub-agent's report.
            if v.get("tool_use_result").and_then(|r| r.get("agentId").or_else(|| r.get("totalToolUseCount"))).is_some()
            {
                for b in v.pointer("/message/content").and_then(Value::as_array).into_iter().flatten() {
                    if b.get("type").and_then(Value::as_str) == Some("tool_result") {
                        let text = match b.get("content") {
                            Some(Value::String(t)) => t.clone(),
                            Some(Value::Array(parts)) => {
                                parts.iter().map(|p| s(p, "text")).collect::<Vec<_>>().join("\n")
                            }
                            _ => String::new(),
                        };
                        out.push(Event::AgentReport { tool_use: s(b, "tool_use_id"), text });
                    }
                }
            }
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
        "control_response" => {
            let r = v.pointer("/response/response").unwrap_or(&Value::Null);
            let n = |k: &str| r.get(k).and_then(Value::as_u64);
            if let Some(max) = n("maxTokens") {
                // A new chat still reports the model's full window, and the lower one it moves to later.
                let tokens = n("autoWindowAhead").map_or(max, |ahead| ahead.min(max));
                out.push(Event::Window { model: s(r, "model"), tokens });
            }
        }
        "result" if runner::empty_result(v) => {}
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

    /// A sub-agent's start, progress, tool calls and end go to its own entry, not the chat.
    #[test]
    fn sub_agent_events() {
        let cwd = Path::new("/code");
        let start = json!({"type": "system", "subtype": "task_started", "task_id": "a1", "tool_use_id": "toolu_1",
            "description": "Read the guide", "subagent_type": "web-fetch", "is_backgrounded": false,
            "task_type": "local_agent", "prompt": "Read https://x.ee"});
        let ev = parse(&start, cwd);
        assert!(
            matches!(&ev[..], [Event::AgentStarted(a)] if a.id == "a1" && a.tool_use == "toolu_1" && a.kind == "web-fetch")
        );
        let bash = json!({"type": "system", "subtype": "task_started", "task_id": "b1", "task_type": "local_bash",
            "description": "Run tests", "is_backgrounded": false});
        assert!(parse(&bash, cwd).is_empty());
        let progress = json!({"type": "system", "subtype": "task_progress", "task_id": "a1",
            "usage": {"total_tokens": 3765, "tool_uses": 1, "duration_ms": 1692}});
        assert!(matches!(&parse(&progress, cwd)[..], [Event::AgentProgress { tools: 1, tokens: 3765, ms: 1692, .. }]));
        let step = json!({"type": "assistant", "parent_tool_use_id": "toolu_1", "message": {"content": [
            {"type": "tool_use", "name": "WebFetch", "input": {"url": "https://x.ee"}}]}});
        assert!(
            matches!(&parse(&step, cwd)[..], [Event::AgentStep { parent, text }] if parent == "toolu_1" && text == "WebFetch  https://x.ee")
        );
        let child_error = json!({"type": "user", "parent_tool_use_id": "toolu_1", "message": {"content": [
            {"type": "tool_result", "is_error": true, "content": "404"}]}});
        assert!(parse(&child_error, cwd).is_empty());
        let end = json!({"type": "system", "subtype": "task_notification", "task_id": "a1", "status": "completed",
            "handback_report": {"text": "Names should decline well."}});
        let ev = parse(&end, cwd);
        assert!(
            matches!(&ev[1], Event::AgentEnded { state: crate::model::AgentState::Done, report, .. } if report == "Names should decline well.")
        );
        let result = json!({"type": "user", "tool_use_result": {"agentId": "a1", "status": "completed"},
            "message": {"content": [{"type": "tool_result", "tool_use_id": "toolu_1", "content": [{"type": "text", "text": "Report"}]}]}});
        assert!(
            matches!(&parse(&result, cwd)[..], [Event::AgentReport { tool_use, text }] if tool_use == "toolu_1" && text == "Report")
        );
    }

    /// A message Claude Code took into a running turn gets no result. The card must not stay busy.
    #[test]
    fn merged_message_ends_the_turn() {
        let dir = std::env::temp_dir().join(format!("dispatch-merge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("runner.pid"), std::process::id().to_string()).unwrap();
        let init = json!({"type": "system", "subtype": "init", "session_id": "s"});
        let result = json!({"type": "result", "result": "result: ok", "is_error": false});
        std::fs::write(dir.join("out.jsonl"), format!("{init}\n{result}\n")).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let run = attach(dir.clone(), 1, 0, true, "/w".into(), tx, egui::Context::default());
        run.open.fetch_add(1, Ordering::SeqCst);
        let first = std::time::Instant::now();
        let got_result = |rx: &std::sync::mpsc::Receiver<(u64, Event)>| loop {
            let (_, e) = rx.recv_timeout(std::time::Duration::from_secs(10)).expect("no result");
            if matches!(e, Event::Result { .. }) {
                break;
            }
        };
        got_result(&rx);
        assert!(first.elapsed() >= runner::MERGE_WAIT);
        assert!(!run.busy());

        // A message that waits for its own turn keeps the run busy.
        run.open.fetch_add(2, Ordering::SeqCst);
        let mut f = OpenOptions::new().append(true).open(dir.join("out.jsonl")).unwrap();
        write!(f, "{result}\n{init}\n").unwrap();
        got_result(&rx);
        assert!(run.busy());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Send now: the stop cancels the stopped turn's message, and the waiting one starts its own turn.
    #[test]
    fn send_now_stays_busy() {
        let dir = std::env::temp_dir().join(format!("dispatch-rush-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("runner.pid"), std::process::id().to_string()).unwrap();
        let life = |u: &str, s: &str| json!({"type": "command_lifecycle", "command_uuid": u, "state": s});
        let init = json!({"type": "system", "subtype": "init", "session_id": "s"});
        let result = json!({"type": "result", "subtype": "error_during_execution", "is_error": true});
        let lines = [life("a", "started"), init.clone(), life("b", "queued"), result, life("a", "cancelled")]
            .map(|v| v.to_string())
            .join("\n");
        std::fs::write(dir.join("out.jsonl"), format!("{lines}\n")).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let run = attach(dir.clone(), 1, 0, true, "/w".into(), tx, egui::Context::default());
        run.open.fetch_add(1, Ordering::SeqCst);
        let mut f = OpenOptions::new().append(true).open(dir.join("out.jsonl")).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        write!(f, "{}\n{init}\n", life("b", "started")).unwrap();
        loop {
            let (_, e) = rx.recv_timeout(std::time::Duration::from_secs(10)).expect("no result");
            if matches!(e, Event::Result { .. }) {
                break;
            }
        }
        assert!(run.busy());

        let mut started = HashSet::new();
        assert!(runner::withdrawn(&life("c", "cancelled"), &mut started));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn finds_the_turn_that_ended() {
        let dir = std::env::temp_dir().join(format!("dispatch-ended-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let init = json!({"type": "system", "subtype": "init"});
        let result = json!({"type": "result", "result": "needs input: commit?"});
        let text = format!("{init}\n{result}\n");
        std::fs::write(dir.join("out.jsonl"), format!("{text}{init}\n")).unwrap();
        assert_eq!(ended_turn(&dir, text.len() as u64).as_deref(), Some("needs input: commit?"));
        assert_eq!(ended_turn(&dir, (text.len() + init.to_string().len() + 1) as u64), None);
        assert_eq!(ended_turn(&dir, init.to_string().len() as u64 + 1), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_background_waits() {
        let cwd = Path::new("/w");
        let task = |d: &str, bg: bool| json!({"type": "system", "subtype": "task_started", "task_id": "b1", "description": d, "is_backgrounded": bg});
        assert_eq!(parse(&task("Wait for the release", true), cwd), vec![Event::WaitStarted("b1".into())]);
        assert_eq!(parse(&task("Run full role test script", true), cwd), vec![Event::WaitStarted("b1".into())]);
        assert!(parse(&task("Start split dev server", true), cwd).is_empty());
        assert!(parse(&task("Run vite in watch mode", true), cwd).is_empty());
        assert!(parse(&task("Wait for the release", false), cwd).is_empty());
        assert_eq!(parse(&task("Run the launch roles test", true), cwd), vec![Event::WaitStarted("b1".into())]);
        assert_eq!(parse(&task("Build the device image", true), cwd), vec![Event::WaitStarted("b1".into())]);
        assert!(parse(&task("Start the app", true), cwd).is_empty());
        assert!(parse(&task("Launch Expo", true), cwd).is_empty());
        assert!(parse(&task("Start test server", true), cwd).is_empty());
        let end = json!({"type": "system", "subtype": "task_notification", "task_id": "b1", "status": "completed"});
        assert_eq!(parse(&end, cwd)[0], Event::TaskEnded("b1".into()));
    }

    #[test]
    fn skips_the_resume_notice_result() {
        let cwd = Path::new("/w");
        let notice = json!({"type": "result", "subtype": "success", "result": "", "is_error": false, "num_turns": 0});
        assert!(parse(&notice, cwd).is_empty());
        let stopped = json!({"type": "result", "subtype": "error_during_execution", "is_error": true, "num_turns": 0});
        assert_eq!(parse(&stopped, cwd).len(), 1);
        let usage = json!({"type": "result", "result": "Usage: 5%", "is_error": false, "num_turns": 0});
        assert_eq!(parse(&usage, cwd).len(), 1);
    }

    #[test]
    fn parses_the_stream() {
        let cwd = Path::new("/w");
        let init = json!({"type": "system", "subtype": "init", "session_id": "s1"});
        assert_eq!(parse(&init, cwd), vec![Event::Session("s1".into())]);
        let keyed =
            json!({"type": "system", "subtype": "init", "session_id": "s2", "apiKeySource": "ANTHROPIC_API_KEY"});
        assert_eq!(parse(&keyed, cwd), vec![Event::Session("s2".into()), Event::ApiKey("ANTHROPIC_API_KEY".into())]);
        let tool = json!({"type": "assistant", "timestamp": "1970-01-02T00:00:01.5Z", "message": {"content": [
            {"type": "text", "text": "Looking."},
            {"type": "tool_use", "name": "Bash", "input": {"command": "ls"}},
        ]}});
        assert_eq!(
            parse(&tool, cwd),
            vec![
                Event::Text { text: "Looking.".into(), at: 86_401 },
                Event::Tool { name: "Bash".into(), summary: "ls".into(), script: false }
            ]
        );
        let ask = json!({"type": "control_request", "request_id": "r1", "request": {
            "subtype": "can_use_tool", "tool_name": "Write", "description": "hello.txt",
            "input": {"file_path": "/w/hello.txt", "content": "hi"},
            "permission_suggestions": [{"type": "setMode", "mode": "acceptEdits"}],
        }});
        let Event::Ask(a) = &parse(&ask, cwd)[0] else { panic!() };
        assert_eq!((a.request_id.as_str(), a.tool.as_str(), a.summary.as_str()), ("r1", "Write", "hello.txt"));
        let used = json!({"type": "assistant", "parent_tool_use_id": null, "message": {"content": [],
            "usage": {"input_tokens": 2, "cache_read_input_tokens": 300, "cache_creation_input_tokens": 40}}});
        assert_eq!(parse(&used, cwd), vec![Event::Context(342)]);
        let sub = json!({"type": "assistant", "parent_tool_use_id": "toolu_1", "message": {"content": [],
            "usage": {"input_tokens": 9}}});
        assert!(parse(&sub, cwd).is_empty());
        let window = |usage: Value| {
            let answer = json!({"type": "control_response", "response": {"subtype": "success", "response": usage}});
            parse(&answer, cwd)
        };
        let compacts_at = |tokens| vec![Event::Window { model: "claude-opus-5-6".into(), tokens }];
        assert_eq!(window(json!({"model": "claude-opus-5-6", "maxTokens": 300000})), compacts_at(300_000));
        assert_eq!(
            window(json!({"model": "claude-opus-5-6", "maxTokens": 1000000, "autoWindowAhead": 400000})),
            compacts_at(400_000)
        );
        assert!(window(json!({})).is_empty());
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
            chrome: true,
            browser: false,
            account: "work".into(),
            close_tickets: false,
            message: "hi".into(),
        };
        let a = spec.args();
        assert!(a.iter().any(|x| x == "--chrome"));
        assert!(a.windows(2).any(|w| w == ["--model", "opus"]));
        assert!(a.windows(2).any(|w| w == ["--resume", "s1"]));
        assert!(a.windows(2).any(|w| w == ["--effort", "high"]));
        assert!(a.windows(2).any(|w| w[0] == "--settings" && w[1].contains("CLAUDE_CODE_EXPERIMENTAL_CODE_MODE")));
        assert!(a.windows(2).any(|w| w == ["--add-dir", "/cache/p/7"]));
        let system = a.iter().position(|x| x == "--append-system-prompt").map(|i| &a[i + 1]).unwrap();
        assert!(system.contains("preview:") && system.ends_with("in /cache/p/7."));
        assert!(system.contains(" --spawn <<'EOF'"));
        assert!(!system.contains("In Review"));
        assert!(!a.iter().any(|x| x == "--permission-mode"));
        assert!(system.contains(" --spawn --browser <<'EOF'"));
    }

    #[test]
    fn browser_chat_turns_code_mode_off() {
        let spec = Spec {
            program: "claude".into(),
            cwd: "/w".into(),
            resume: None,
            model: String::new(),
            effort: String::new(),
            permission_mode: String::new(),
            previews: None,
            config_dir: None,
            chrome: false,
            browser: true,
            account: "work".into(),
            close_tickets: false,
            message: "hi".into(),
        };
        let a = spec.args();
        assert!(a.iter().any(|x| x == "--chrome"));
        assert!(
            a.windows(2).any(|w| w[0] == "--settings" && w[1].contains(r#""CLAUDE_CODE_EXPERIMENTAL_CODE_MODE":"0""#))
        );
        let system = a.iter().position(|x| x == "--append-system-prompt").map(|i| &a[i + 1]).unwrap();
        assert!(!system.contains("--browser"));
    }
}
