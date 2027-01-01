use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use serde_json::Value;

use crate::format;
use crate::ticket::{Issue, State};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
/// A task starts when you write it, like a chat in Claude Code, so there is no Todo column.
pub enum Column {
    Working,
    NeedsYou,
    Done,
}

impl Column {
    pub const ALL: [Column; 3] = [Column::Working, Column::NeedsYou, Column::Done];

    pub fn key(self) -> &'static str {
        match self {
            Column::Working => "working",
            Column::NeedsYou => "needs-you",
            Column::Done => "done",
        }
    }

    pub fn from_key(s: &str) -> Option<Column> {
        Column::ALL.into_iter().find(|c| c.key() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            Column::Working => "Working",
            Column::NeedsYou => "Needs you",
            Column::Done => "Done",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    You,
    Claude,
    Tool,
    Error,
    Note,
    /// The tool calls of Code Mode scripts in a row, one `<tool>  <summary>` line each.
    Script,
    /// Where a turn left the card: `<column>\t<need>\t<status>`. It stays at that point of the chat.
    Outcome,
}

impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Kind::You => "you",
            Kind::Claude => "claude",
            Kind::Tool => "tool",
            Kind::Error => "error",
            Kind::Note => "note",
            Kind::Script => "script",
            Kind::Outcome => "outcome",
        }
    }

    pub fn from_key(s: &str) -> Option<Kind> {
        [Kind::You, Kind::Claude, Kind::Tool, Kind::Error, Kind::Note, Kind::Script, Kind::Outcome]
            .into_iter()
            .find(|k| k.key() == s)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub kind: Kind,
    pub text: String,
    /// Unix seconds. 0: not known, for chats saved before Dispatch kept it.
    pub at: i64,
}

/// A permission question from Claude that waits for the user.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub request_id: String,
    pub tool: String,
    /// One line: the command, the file or the URL.
    pub summary: String,
    pub input: Value,
    /// Rules Claude Code offers for "always allow".
    pub suggestions: Value,
}

/// Why a card is in "Needs you". It picks the card's color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    None,
    Ask,
    Question,
    Failed,
    /// Claude says nothing is left, so you can mark the task done.
    Ready,
    /// The work is built but not on the default branch.
    Unmerged,
    /// The work is on the default branch but not released or deployed.
    Unreleased,
    /// Claude finished, and something else is still open, like a draft to send.
    Review,
}

impl Need {
    pub fn key(self) -> &'static str {
        match self {
            Need::None => "none",
            Need::Ask => "ask",
            Need::Question => "question",
            Need::Failed => "failed",
            Need::Ready => "ready",
            Need::Unmerged => "unmerged",
            Need::Unreleased => "unreleased",
            Need::Review => "review",
        }
    }

    pub fn from_key(s: &str) -> Need {
        use Need::*;
        [Ask, Question, Failed, Ready, Unmerged, Unreleased, Review]
            .into_iter()
            .find(|n| n.key() == s)
            .unwrap_or(Need::None)
    }

    /// The word that tells you what to do with a card in "Needs you".
    pub fn label(self) -> &'static str {
        match self {
            Need::None | Need::Ask | Need::Question => "Needs you",
            Need::Failed => "Failed",
            Need::Ready => "Can close",
            Need::Unmerged => "Not merged",
            Need::Unreleased => "Not released",
            Need::Review => "Check",
        }
    }
}

/// A sub-agent Claude started in a task, like an Explore or a web-fetch agent.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Agent {
    /// Claude Code's id of the agent's run.
    pub id: String,
    /// The Agent tool call that started it. The agent's own messages name it as their parent.
    pub tool_use: String,
    /// The agent type, like `Explore`. Empty: the general one.
    pub kind: String,
    pub description: String,
    pub prompt: String,
    pub background: bool,
    pub state: AgentState,
    pub tools: u64,
    pub tokens: u64,
    pub ms: u64,
    /// Its tool calls, oldest first, in the form of the transcript's tool lines.
    pub steps: Vec<String>,
    /// What it gave back to Claude. Empty until it ends.
    pub report: String,
    pub started: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum AgentState {
    #[default]
    Running,
    Done,
    Failed,
    Stopped,
}

impl AgentState {
    pub fn key(self) -> &'static str {
        match self {
            AgentState::Running => "running",
            AgentState::Done => "done",
            AgentState::Failed => "failed",
            AgentState::Stopped => "stopped",
        }
    }

    /// Takes Dispatch's own keys and Claude Code's task statuses.
    pub fn from_key(s: &str) -> AgentState {
        match s {
            "running" | "pending" => AgentState::Running,
            "done" | "completed" => AgentState::Done,
            "failed" | "error" => AgentState::Failed,
            _ => AgentState::Stopped,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub id: u64,
    pub title: String,
    pub cwd: PathBuf,
    /// The first message. A card that has not started sends it when it starts.
    pub prompt: String,
    /// The Claude Code session, for `--resume`.
    pub session: Option<String>,
    /// The login that runs the task, by account name. Empty: the default account from Settings.
    pub account: String,
    /// The model id of the last turn, like `claude-opus-5-5`. Empty before the first turn.
    pub model: String,
    /// The effort of the last turn. Empty: not known.
    pub effort: String,
    /// Links and files Claude gave to look at, newest last.
    pub previews: Vec<String>,
    /// The issue or ticket id Claude says this task belongs to, like `KAA-50`. Empty: none.
    pub ticket: String,
    pub issue: Option<Issue>,
    /// The git worktrees the chat made or worked in, read from its transcript, oldest first.
    /// Empty: none known, the header shows `cwd`.
    pub worktrees: Vec<String>,
    /// The folder of the runner of the turn that runs now. Empty: no turn runs.
    pub run: String,
    /// How far the window has read the runner's output, so a restart goes on from there.
    pub run_offset: u64,
    /// The Claude Code background job that still holds this task's session, like `67d8f101`.
    /// Empty: none. Dispatch stops it only when you say so.
    pub job: String,
    pub column: Column,
    pub need: Need,
    /// One line under the title: what Claude does now, what it needs, or its result.
    pub status: String,
    pub log: Vec<Entry>,
    /// Not saved: how many entries and script lines came in since Dispatch started. The live graph follows it.
    pub pushed: usize,
    pub created: i64,
    pub updated: i64,
    /// When the card came into its column. The board sorts by it, so cards keep their place
    /// while Claude works on them.
    pub entered: i64,
    pub cost: f64,
    /// Tokens in Claude's context after its last reply. 0: not known yet.
    pub context: u64,
    /// The size at which Claude Code compacts the context, in tokens. 0: not known yet.
    pub window: u64,
    pub archived: bool,
    /// Claude cleans up after the task. A `result:` then deletes the card.
    pub cleanup: bool,
    /// The cleanup turn's own short session. The task's `session` stays as it was.
    pub cleanup_session: Option<String>,
    /// This task's unpushed work the last cleanup asked you about. Empty: nothing.
    pub left: Vec<String>,
    /// What the last cleanup removed, for Claude when you reply to what it kept.
    pub swept: Vec<String>,
    /// Sub-agents Claude started in this chat, oldest first.
    pub agents: Vec<Agent>,
    /// A browser chat: Code Mode off and Claude in Chrome on, since Claude Code turns the browser off in Code Mode.
    pub browser: bool,
    /// The chat that made this one with `--spawn`. 0: none. A browser chat sends its result there.
    pub from: u64,
    /// Not saved: a permission question lives only as long as its process.
    pub ask: Option<Ask>,
}

/// Tool calls, errors and notes are cut to this many characters, so the task file stays small.
/// Your messages and Claude's stay whole: you copy and resend them.
const ENTRY_MAX: usize = 6000;
const LOG_MAX: usize = 600;
const AGENTS_MAX: usize = 40;
const STEPS_MAX: usize = 150;
const RETRY: i64 = 6 * 3600;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Check,
    Look,
    CleanUp,
}

/// How often each tool is in `names`, in the order they first came.
pub fn by_tool<'a>(names: impl Iterator<Item = &'a str>) -> Vec<(&'a str, usize)> {
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for name in names {
        match counts.iter_mut().find(|(n, _)| *n == name) {
            Some(c) => c.1 += 1,
            None => counts.push((name, 1)),
        }
    }
    counts
}

fn cut(text: &str) -> String {
    let text = text.trim();
    if text.chars().count() > ENTRY_MAX {
        format!("{}\u{2026}", text.chars().take(ENTRY_MAX).collect::<String>())
    } else {
        text.to_string()
    }
}

impl Task {
    /// False for a card from an older board that was saved to Todo and never sent.
    /// The session the next turn resumes: the cleanup's own one during a cleanup.
    pub fn live_session(&self) -> Option<&String> {
        if self.cleanup { self.cleanup_session.as_ref() } else { self.session.as_ref() }
    }

    /// How full Claude's context is, 0 to 1. None until both counts are known.
    pub fn context_share(&self) -> Option<f32> {
        (self.context > 0 && self.window > 0).then(|| self.context as f32 / self.window as f32)
    }

    pub fn started(&self) -> bool {
        self.session.is_some() || self.log.iter().any(|e| e.kind == Kind::You)
    }

    /// The last turn ended on an error, like the usage limit or a lost connection, not on Claude's own
    /// `failed:` line. A resume may then pick the work up again.
    pub fn cut_off(&self) -> bool {
        let own_fail = self
            .log
            .iter()
            .rev()
            .take_while(|e| e.kind != Kind::You)
            .any(|e| e.kind == Kind::Claude && matches!(outcome(&e.text), Outcome::Failed(_)));
        self.column == Column::NeedsYou && self.need == Need::Failed && self.job.is_empty() && !own_fail
    }

    /// A browser chat runs in the background of the chat that made it, so the board shows it only
    /// when it needs you. Once that chat is gone or done, it is a card of its own.
    pub fn in_background(&self, parent: Option<&Task>) -> bool {
        self.browser
            && !matches!(self.need, Need::Ask | Need::Question | Need::Failed)
            && parent.is_some_and(|p| !p.archived && p.column != Column::Done)
    }

    /// The last turn ended because the login's sign-in expired. Notes after it, like "Signed in
    /// again", end that.
    pub fn signed_out(&self) -> bool {
        self.column == Column::NeedsYou
            && self
                .log
                .iter()
                .rev()
                .find(|e| !matches!(e.kind, Kind::Outcome | Kind::Tool | Kind::Script))
                .is_some_and(|e| matches!(e.kind, Kind::Claude | Kind::Error) && signed_out(&e.text))
    }

    pub fn open_issue(&self) -> Option<&Issue> {
        self.issue.as_ref().filter(|i| self.column == Column::Done && i.state != State::Closed)
    }

    pub fn next_step(&self, now: i64, days: u32, check_issues: bool) -> Option<Step> {
        if self.column != Column::Done {
            return None;
        }
        let due = days > 0 && now - self.entered >= i64::from(days) * 86_400;
        let step = match &self.issue {
            _ if !check_issues || self.ticket.is_empty() => Step::CleanUp,
            None => Step::Check,
            Some(i) if i.state == State::Closed => Step::CleanUp,
            Some(i) if i.state == State::Failed => return (now - i.at >= RETRY).then_some(Step::Check),
            Some(i) => return (due && now - i.at >= 86_400).then_some(Step::Look),
        };
        due.then_some(step)
    }

    pub fn new(id: u64, title: &str, cwd: PathBuf, prompt: &str) -> Task {
        let now = format::now();
        Task {
            id,
            title: title.trim().to_string(),
            cwd,
            prompt: prompt.trim().to_string(),
            session: None,
            account: String::new(),
            model: String::new(),
            effort: String::new(),
            previews: Vec::new(),
            ticket: String::new(),
            issue: None,
            worktrees: Vec::new(),
            run: String::new(),
            run_offset: 0,
            job: String::new(),
            column: Column::NeedsYou,
            need: Need::Question,
            status: String::new(),
            log: Vec::new(),
            pushed: 0,
            created: now,
            updated: now,
            entered: now,
            cost: 0.0,
            context: 0,
            window: 0,
            archived: false,
            cleanup: false,
            cleanup_session: None,
            left: Vec::new(),
            swept: Vec::new(),
            agents: Vec::new(),
            browser: false,
            from: 0,
            ask: None,
        }
    }

    pub fn running_agents(&self) -> usize {
        self.agents.iter().filter(|a| a.state == AgentState::Running).count()
    }

    pub fn add_agent(&mut self, mut a: Agent) {
        a.prompt = cut(&a.prompt);
        self.agents.retain(|x| x.id != a.id);
        self.agents.push(a);
        if self.agents.len() > AGENTS_MAX {
            self.agents.drain(..self.agents.len() - AGENTS_MAX);
        }
    }

    pub fn agent_mut(&mut self, id: &str) -> Option<&mut Agent> {
        self.agents.iter_mut().rev().find(|a| a.id == id)
    }

    /// Adds a tool call to the agent that `parent` names. False: no agent of this task has it.
    pub fn agent_step(&mut self, parent: &str, text: &str) -> bool {
        let Some(a) = self.agents.iter_mut().rev().find(|a| a.tool_use == parent) else { return false };
        a.steps.push(format::line(text, 300));
        if a.steps.len() > STEPS_MAX {
            a.steps.drain(..a.steps.len() - STEPS_MAX);
        }
        true
    }

    /// Sets the report of the agent that the Agent call `tool_use` started, if it has none yet.
    pub fn agent_report(&mut self, tool_use: &str, text: &str) {
        if let Some(a) = self.agents.iter_mut().rev().find(|a| a.tool_use == tool_use)
            && a.report.is_empty()
        {
            a.report = cut(text);
        }
    }

    pub fn end_agent(&mut self, id: &str, state: AgentState, report: &str) {
        if let Some(a) = self.agent_mut(id) {
            a.state = state;
            if !report.trim().is_empty() {
                a.report = cut(report);
            }
        }
    }

    /// Claude Code ended, so agents it still ran end with it.
    pub fn stop_agents(&mut self) {
        for a in self.agents.iter_mut().filter(|a| a.state == AgentState::Running) {
            a.state = AgentState::Stopped;
        }
    }

    pub fn push(&mut self, kind: Kind, text: &str) {
        self.push_at(kind, text, format::now());
    }

    pub fn push_at(&mut self, kind: Kind, text: &str, at: i64) {
        let text = text.trim_end();
        if text.trim().is_empty() {
            return;
        }
        let text = if matches!(kind, Kind::You | Kind::Claude) { text.to_string() } else { cut(text) };
        self.log.push(Entry { kind, text, at });
        self.pushed += 1;
        if self.log.len() > LOG_MAX {
            self.log.drain(..self.log.len() - LOG_MAX);
        }
    }

    /// Adds a Code Mode tool call to the script entry at the end of the chat, or starts one.
    pub fn push_script(&mut self, line: &str) {
        match self.log.last_mut() {
            Some(e) if e.kind == Kind::Script && e.text.chars().count() < ENTRY_MAX => {
                e.text.push('\n');
                e.text.push_str(line.trim_end());
                self.pushed += 1;
            }
            _ => self.push(Kind::Script, line),
        }
    }

    pub fn set(&mut self, column: Column, need: Need, status: &str) {
        if self.column != column {
            self.entered = format::now();
        }
        self.column = column;
        self.need = need;
        self.status = format::line(status, 300);
        self.updated = format::now();
        // A permission question has its own box, which goes away once you answer it.
        if column != Column::Working && need != Need::Ask {
            let line = format!("{}\t{}\t{}", column.key(), need.key(), self.status);
            if self.log.last().is_none_or(|e| e.kind != Kind::Outcome || e.text != line) {
                self.push(Kind::Outcome, &line);
            }
        }
    }

    /// Moves the card by the last line of Claude's turn.
    pub fn finish_turn(&mut self, text: &str) {
        match outcome(text) {
            // Only you move a task to Done: Claude's "done" may be one step of a bigger task.
            Outcome::Done(need, s) => self.set(Column::NeedsYou, need, &s),
            Outcome::Needs(s) => self.set(Column::NeedsYou, Need::Question, &s),
            Outcome::Failed(s) => self.set(Column::NeedsYou, Need::Failed, &s),
            Outcome::Waiting(s) => self.set(Column::Working, Need::None, &s),
            Outcome::Plain(s) => self.set(Column::NeedsYou, Need::Question, &s),
        }
    }

    /// Takes a card back out of Done with the need and status it had in Needs you before.
    pub fn undo_done(&mut self) {
        let before = self
            .log
            .iter()
            .rev()
            .filter(|e| e.kind == Kind::Outcome)
            .map(|e| outcome_entry(&e.text))
            .find(|(c, n, _)| *c == Column::NeedsYou && *n != Need::Ask)
            .map(|(_, n, s)| (n, s.to_string()));
        let (need, status) = before.unwrap_or_else(|| (Need::Review, self.status.clone()));
        let need = if need == Need::None { Need::Review } else { need };
        self.set(Column::NeedsYou, need, &status);
    }
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Claude finished its turn's work. The need says what is still open.
    Done(Need, String),
    Needs(String),
    Failed(String),
    /// Claude ends the turn only to wait for a background command and goes on by itself.
    Waiting(String),
    /// No marker line: Claude stopped and waits for a reply.
    Plain(String),
}

impl Outcome {
    /// A needs input line that asks for nothing, like "nothing yet, the test still runs; I'll
    /// report once it ends". Claude sometimes writes it instead of a waiting line.
    fn asks_nothing(&self) -> bool {
        let Outcome::Needs(s) = self else { return false };
        let s = s.to_lowercase();
        ["nothing", "none", "no input", "n/a"].iter().any(|w| s.starts_with(w))
            || [
                "i'll report",
                "i will report",
                "i'll continue",
                "i'll go on",
                "once it ends",
                "once it finishes",
                "when it finishes",
            ]
            .iter()
            .any(|w| s.contains(w))
    }

    /// The card stays in Working after this turn. `background`: a command that looks like a wait
    /// still runs. It can also be a server left on for you, so it never holds back a clear answer.
    pub fn waits(&self, background: bool) -> bool {
        match self {
            Outcome::Waiting(_) => true,
            Outcome::Plain(_) => background,
            Outcome::Needs(_) => background && self.asks_nothing(),
            Outcome::Done(..) | Outcome::Failed(_) => false,
        }
    }

    pub fn text(&self) -> &str {
        match self {
            Outcome::Done(_, s) | Outcome::Needs(s) | Outcome::Failed(s) | Outcome::Waiting(s) | Outcome::Plain(s) => s,
        }
    }
}

/// A card title from the first message: its first line, cut to fit.
/// The text without its `[Image #N]` tags.
pub fn without_tags(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find("[Image #") {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 8..];
        let digits = tail.len() - tail.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits > 0 && tail[digits..].starts_with(']') {
            rest = &tail[digits + 1..];
        } else {
            out.push_str("[Image #");
            rest = tail;
        }
    }
    out.push_str(rest);
    out.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}

pub fn title_from(prompt: &str) -> String {
    let first = prompt.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("New task");
    format::line(&first.replace("**", "").replace('`', ""), 64)
}

/// Claude's text without its last marker line. The task view shows that line in its own box.
pub fn without_marker(text: &str) -> String {
    let t = text.trim_end();
    let (head, last) = t.rsplit_once('\n').unwrap_or(("", t));
    let body = if matches!(outcome(last), Outcome::Plain(_)) { t } else { head.trim_end() };
    body.lines()
        .filter(|l| preview_of(l).is_none() && ticket_of(l).is_none())
        .collect::<Vec<_>>()
        .join("\n")
        .trim_end()
        .to_string()
}

/// The value of a `name:` line, without Markdown around it.
fn tagged(line: &str, name: &str) -> Option<String> {
    let clean = line.trim().trim_start_matches(['*', '_', '>', '-', ' ']).replace("**", "");
    let n = name.len();
    let rest = clean.get(..n).filter(|p| p.eq_ignore_ascii_case(name)).map(|_| clean[n..].to_string())?;
    let v = rest.trim().trim_matches(['`', '<', '>', '*', '_', ' ']).to_string();
    (!v.is_empty()).then_some(v)
}

/// A pasted image goes in the message as a line of its own: `[image: /path/1.png]`.
pub fn image_line(path: &std::path::Path) -> String {
    format!("[image: {}]", path.display())
}

/// A sent message back as a draft: its image lines go, and its `[Image #N]` tags count on from
/// `before` images already pasted. Returns the draft and its image files in tag order.
pub fn retag_images(text: &str, before: usize) -> (String, Vec<PathBuf>) {
    let (mut rest, paths) = split_images(text);
    // reply() adds image N only while its tag is in the text, so tags and files share an order.
    let mut tags: Vec<usize> =
        rest.split("[Image #").skip(1).filter_map(|s| s.split_once(']').and_then(|(n, _)| n.parse().ok())).collect();
    tags.sort_unstable();
    tags.dedup();
    tags.truncate(paths.len());
    for (k, old) in tags.iter().enumerate() {
        rest = rest.replace(&format!("[Image #{old}]"), &format!("\u{0}{k}\u{0}"));
    }
    for k in 0..tags.len() {
        rest = rest.replace(&format!("\u{0}{k}\u{0}"), &format!("[Image #{}]", before + k + 1));
    }
    let n = tags.len();
    (rest, paths.into_iter().take(n).collect())
}

/// The message text without its image lines, and the image files in order.
pub fn split_images(text: &str) -> (String, Vec<PathBuf>) {
    let mut paths = Vec::new();
    let mut rest = Vec::new();
    for line in text.lines() {
        match line.trim().strip_prefix("[image: ").and_then(|l| l.strip_suffix(']')) {
            Some(p) => paths.push(PathBuf::from(p)),
            None => rest.push(line),
        }
    }
    (rest.join("\n").trim_end().to_string(), paths)
}

pub fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { A[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// Reads a `Kind::Outcome` entry back.
pub fn outcome_entry(text: &str) -> (Column, Need, &str) {
    let mut it = text.splitn(3, '\t');
    let column = it.next().and_then(Column::from_key).unwrap_or(Column::NeedsYou);
    let need = Need::from_key(it.next().unwrap_or_default());
    (column, need, it.next().unwrap_or_default())
}

/// The job id in Claude Code's "That session is running in the background (67d8f101)" error.
pub fn background_job(text: &str) -> Option<String> {
    let rest = text.split("running in the background (").nth(1)?;
    let id = rest.split(')').next()?.trim();
    (!id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then(|| id.to_string())
}

/// A Claude Code error that only a new sign-in fixes, like "Failed to authenticate: this login
/// reached its time limit" or "Session expired. Please run /login". Only a short one-line text,
/// so a reply that talks about these errors does not count.
pub fn signed_out(text: &str) -> bool {
    let t = text.trim();
    t.len() < 400
        && !t.contains('\n')
        && (t.starts_with("Failed to authenticate:") || t.contains("Please run /login") || t.contains("`claude auth login`"))
}

/// The id of a `ticket:` line, like `KAA-50`. Only its first word, so a title after it stays out.
fn ticket_of(line: &str) -> Option<String> {
    let v = tagged(line, "ticket:")?;
    let id: String = v.split_whitespace().next()?.trim_matches(['`', ',', '.', '(', ')']).chars().take(24).collect();
    (!id.is_empty()).then_some(id)
}

/// The last `ticket:` id in Claude's text.
pub fn ticket(text: &str) -> Option<String> {
    text.lines().filter_map(ticket_of).next_back()
}

fn preview_of(line: &str) -> Option<String> {
    tagged(line, "preview:").filter(|v| !split_preview(v).1.is_empty())
}

pub fn split_preview(preview: &str) -> (Option<&str>, &str) {
    let Some((name, target)) = preview.rsplit_once("](") else { return (None, preview) };
    let name = name.trim_matches(['[', '`', ' ']);
    let target = target.strip_suffix(')').unwrap_or(target).trim_matches(['`', '<', '>', ' ']);
    ((!name.is_empty()).then_some(name), target)
}

/// The `preview:` lines in Claude's text, in order.
pub fn previews(text: &str) -> Vec<String> {
    text.lines().filter_map(preview_of).collect()
}

/// A preview line that is a shell command to run in a terminal, like `cargo run -p burrow` or
/// `/home/me/start.sh --demo`: not a link, and not a path unless it starts with a program.
pub fn is_command(preview: &str) -> bool {
    if preview.starts_with(['/', '~']) {
        let program = format::expand(preview.split_whitespace().next().unwrap_or_default());
        return program.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0);
    }
    // A command can have a link in it, like `BASE_URL=http://localhost:3104 pnpm dev`.
    !preview.split_once("://").is_some_and(|(scheme, _)| scheme.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// A command that only starts an installed app with its own window, like `twofold review.json`.
pub fn opens_window(command: &str) -> bool {
    let program = command.split_whitespace().next().unwrap_or_default();
    !command.contains([';', '|', '&', '<', '>']) && soroi_desktop_terminal::has_window(program)
}

pub struct Look {
    pub name: String,
    pub kind: String,
    pub detail: String,
    pub open: Open,
}

pub enum Open {
    Preview(String),
    Window(String, PathBuf),
    Terminal(String),
}

const TWOFOLD: &str = "Before and after in Twofold";

pub fn looks(previews: &[String], worktrees: Vec<Look>) -> Vec<Look> {
    let (mut looks, rest): (Vec<Look>, Vec<Look>) = previews.iter().map(|p| look(p)).partition(|l| l.kind == TWOFOLD);
    looks.extend(worktrees);
    looks.extend(rest);
    looks
}

fn look(preview: &str) -> Look {
    let (name, target) = split_preview(preview);
    let file = || format::folder_name(std::path::Path::new(target));
    let (kind, detail, title) = if let Some(review) = target.strip_prefix("twofold ") {
        let name = format::folder_name(std::path::Path::new(review)).trim_end_matches(".json").to_string();
        (TWOFOLD, name, review_title(review))
    } else if is_command(target) {
        (if opens_window(target) { "App" } else { "Runs in a terminal" }, short_command(target), None)
    } else if let Some((_, address)) = target.split_once("://") {
        ("Web page", address.trim_end_matches('/').to_string(), None)
    } else if is_image(target) {
        ("Picture", file(), None)
    } else if target.ends_with(".html") {
        ("Web page", file(), page_title(target))
    } else {
        ("File", file(), None)
    };
    let name = name.map(str::to_string).or(title).unwrap_or_else(|| detail.clone());
    let detail = if name == detail { String::new() } else { detail };
    Look { name, kind: kind.to_string(), detail, open: Open::Preview(preview.to_string()) }
}

fn short_command(command: &str) -> String {
    let last = command.rsplit("&&").next().unwrap_or(command);
    let words = last.split_whitespace().skip_while(|w| w.contains('='));
    words
        .map(|w| if w.starts_with(['/', '~']) { format::folder_name(std::path::Path::new(w)) } else { w.to_string() })
        .collect::<Vec<_>>()
        .join(" ")
}

fn review_title(path: &str) -> Option<String> {
    let review: Value = serde_json::from_str(&std::fs::read_to_string(format::expand(path)).ok()?).ok()?;
    review.get("title")?.as_str().map(str::to_string)
}

fn page_title(path: &str) -> Option<String> {
    let html = std::fs::read_to_string(format::expand(path)).ok()?;
    let title = html.split_once("<title>")?.1.split_once("</title>")?.0.trim().replace("&amp;", "&");
    (!title.is_empty()).then_some(title)
}

pub fn is_image(path: &str) -> bool {
    let ext = std::path::Path::new(path).extension().map(|e| e.to_string_lossy().to_lowercase());
    matches!(ext.as_deref(), Some("png" | "jpg" | "jpeg" | "gif" | "webp"))
}

/// Reads the line Claude ends its turn with, like `can close:`, `not merged:` or `needs input:`.
pub fn outcome(text: &str) -> Outcome {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    for l in lines.iter().rev().take(6) {
        let clean = l.trim_start_matches(['*', '_', '`', '>', '-', ' ']).replace("**", "");
        let lower = clean.to_lowercase();
        for (mark, make) in [
            ("can close:", (|s| Outcome::Done(Need::Ready, s)) as fn(String) -> Outcome),
            ("not merged:", |s| Outcome::Done(Need::Unmerged, s)),
            ("not released:", |s| Outcome::Done(Need::Unreleased, s)),
            ("result:", |s| Outcome::Done(Need::Review, s)),
            ("needs input:", Outcome::Needs),
            ("failed:", Outcome::Failed),
            ("waiting:", Outcome::Waiting),
        ] {
            if let Some(rest) = lower.strip_prefix(mark) {
                let start = clean.len() - rest.len();
                return make(clean[start..].trim().to_string());
            }
        }
    }
    Outcome::Plain(lines.last().map_or_else(|| "Claude stopped. Reply to go on.".into(), |l| l.to_string()))
}

/// One line for a tool call: the command, the path or the query.
pub fn tool_summary(tool: &str, input: &Value, cwd: &std::path::Path) -> String {
    let s = |k: &str| input.get(k).and_then(Value::as_str).map(str::to_string);
    let path = |k: &str| {
        s(k).map(|p| {
            let pb = PathBuf::from(&p);
            pb.strip_prefix(cwd).map_or_else(|_| format::tilde(&pb), |r| r.display().to_string())
        })
    };
    let v = match tool {
        "Bash" => s("command"),
        "Read" | "Write" | "Edit" | "MultiEdit" | "NotebookEdit" => path("file_path").or_else(|| path("notebook_path")),
        "Glob" | "Grep" => s("pattern"),
        "WebFetch" => s("url"),
        "WebSearch" => s("query"),
        "Task" | "Agent" => s("description"),
        "TodoWrite" => Some("updates its plan".into()),
        _ => None,
    };
    let v = v.or_else(|| input.as_object().and_then(|o| o.values().find_map(|v| v.as_str().map(str::to_string))));
    format::line(&v.unwrap_or_default(), 200)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn browser_chat_shows_only_when_it_needs_you() {
        let parent = Task::new(1, "p", PathBuf::from("/tmp"), "p");
        let mut b = Task::new(2, "b", PathBuf::from("/tmp"), "b");
        (b.browser, b.from) = (true, 1);
        b.set(Column::Working, Need::None, "");
        assert!(b.in_background(Some(&parent)));
        b.set(Column::NeedsYou, Need::Question, "Solve the CAPTCHA");
        assert!(!b.in_background(Some(&parent)));
        b.set(Column::Working, Need::None, "");
        assert!(!b.in_background(None));
    }

    #[test]
    fn retag_images_counts_on() {
        let sent = "see [Image #3] and [Image #1]\n[image: /tmp/a.png]\n[image: /tmp/b.png]";
        let (text, imgs) = retag_images(sent, 1);
        assert_eq!(text, "see [Image #3] and [Image #2]");
        assert_eq!(imgs, vec![PathBuf::from("/tmp/a.png"), PathBuf::from("/tmp/b.png")]);
    }

    #[test]
    fn titles_skip_image_tags() {
        assert_eq!(
            title_from(&without_tags("[Image #1]\nFix the [Image #2] header [Image #x]")),
            "Fix the header [Image #x]"
        );
    }

    #[test]
    fn reads_the_marker_line() {
        assert_eq!(
            outcome("Fixed it.\n\nresult: login test is stable"),
            Outcome::Done(Need::Review, "login test is stable".into())
        );
        assert_eq!(outcome("**Needs input:** which port?\n"), Outcome::Needs("which port?".into()));
        assert_eq!(outcome("x\nFAILED: `cargo` is missing"), Outcome::Failed("`cargo` is missing".into()));
        assert_eq!(outcome("Here is the answer.\nIt is 4."), Outcome::Plain("It is 4.".into()));
        assert!(matches!(outcome(""), Outcome::Plain(_)));
        assert_eq!(outcome("Deploy runs.\nwaiting: deploy #14"), Outcome::Waiting("deploy #14".into()));
        assert!(outcome("waiting: deploy #14").waits(false));
        assert!(outcome("The role test still runs.").waits(true));
        assert!(!outcome("The role test still runs.").waits(false));
        assert!(
            outcome("needs input: nothing yet, the role test is still running; I'll report once it ends").waits(true)
        );
        assert!(outcome("needs input: None, I'll continue when it finishes").waits(true));
        for clear in ["needs input: which port should the server use?", "result: ready to check", "failed: no login"] {
            assert!(!outcome(clear).waits(true), "{clear}");
        }
        assert_eq!(without_marker("Did it.\n\nresult: ok\n"), "Did it.");
        assert_eq!(without_marker("result: ok"), "");
        assert_eq!(without_marker("Just text."), "Just text.");
        let text = "Done.\npreview: http://localhost:5173/x\n**Preview:** `/tmp/a.png`\nresult: made it";
        assert_eq!(previews(text), vec!["http://localhost:5173/x", "/tmp/a.png"]);
        assert_eq!(without_marker(text), "Done.");
        let named = previews("preview: [Orders with the new filter](cd /w && PORT=1 pnpm dev)");
        assert_eq!(split_preview(&named[0]), (Some("Orders with the new filter"), "cd /w && PORT=1 pnpm dev"));
        assert_eq!(split_preview("https://a.dev/p"), (None, "https://a.dev/p"));
        assert_eq!(previews("preview: `cargo run -p burrow`"), vec!["cargo run -p burrow"]);
        assert!(is_command("cargo run -p burrow"));
        assert!(!is_command("http://localhost:5173/x") && !is_command("/tmp/a.png"));
        assert!(is_command("cd /tmp && BASE_URL=http://localhost:3104 pnpm dev"));
        assert!(is_command("/bin/sh --demo") && !is_command("/etc/passwd") && !is_command("/tmp"));
        let shown = looks(
            &["https://a.dev/p".into(), named[0].clone(), "[Cart before and after](twofold ~/none/fix-cart.json)".into()],
            vec![Look {
                name: "Code changes in fix-cart".into(),
                kind: "Diff in Nib".into(),
                detail: String::new(),
                open: Open::Terminal(String::new()),
            }],
        );
        assert_eq!(
            shown.iter().map(|l| (l.name.as_str(), l.kind.as_str(), l.detail.as_str())).collect::<Vec<_>>(),
            [
                ("Cart before and after", TWOFOLD, "fix-cart"),
                ("Code changes in fix-cart", "Diff in Nib", ""),
                ("a.dev/p", "Web page", ""),
                ("Orders with the new filter", "Runs in a terminal", "pnpm dev"),
            ]
        );
        let text = "Fixed.\n**Ticket:** `KAA-50` Dispatch\nresult: done";
        assert_eq!(ticket(text).as_deref(), Some("KAA-50"));
        assert_eq!(without_marker(text), "Fixed.");
        assert_eq!(ticket("No ticket here."), None);
        let err = "Error: That session is running in the background (67d8f101). Run `claude attach 67d8f101`";
        assert_eq!(background_job(err).as_deref(), Some("67d8f101"));
        assert_eq!(background_job("Error: other"), None);
        let (text, imgs) = split_images("look at [Image #1]\n[image: /tmp/a 1.png]");
        assert_eq!((text.as_str(), imgs), ("look at [Image #1]", vec![PathBuf::from("/tmp/a 1.png")]));
        assert_eq!((base64(b"Man"), base64(b"Ma"), base64(b"M")), ("TWFu".into(), "TWE=".into(), "TQ==".into()));
        assert_eq!(title_from("\n  Fix the login test\nmore"), "Fix the login test");
        assert_eq!(title_from("Make **bold** `code` work"), "Make bold code work");
    }

    #[test]
    fn moves_by_the_turn() {
        let mut t = Task::new(1, "t", PathBuf::from("/tmp"), "p");
        t.finish_turn("done\nresult: ok");
        assert_eq!((t.column, t.need, t.status.as_str()), (Column::NeedsYou, Need::Review, "ok"));
        assert_eq!(outcome("x\nresult: shipped").text(), "shipped");
        for (line, need) in [
            ("**Can close:** it is live", Need::Ready),
            ("not merged: it is live", Need::Unmerged),
            ("not released: it is live", Need::Unreleased),
        ] {
            t.finish_turn(line);
            assert_eq!((t.column, t.need, t.status.as_str()), (Column::NeedsYou, need, "it is live"));
            assert_eq!(Need::from_key(need.key()), need);
        }
        t.finish_turn("failed: no network");
        assert_eq!((t.column, t.need), (Column::NeedsYou, Need::Failed));
    }

    #[test]
    fn undo_done_restores_the_need() {
        let mut t = Task::new(1, "t", PathBuf::from("/tmp"), "p");
        t.finish_turn("needs input: which port?");
        t.set(Column::Done, Need::None, "which port?");
        t.undo_done();
        assert_eq!((t.column, t.need, t.status.as_str()), (Column::NeedsYou, Need::Question, "which port?"));
        let mut t = Task::new(2, "t", PathBuf::from("/tmp"), "p");
        t.set(Column::Done, Need::None, "Marked done");
        t.undo_done();
        assert_eq!((t.column, t.need), (Column::NeedsYou, Need::Review));
    }

    #[test]
    fn cut_off_only_on_errors() {
        let mut t = Task::new(1, "t", PathBuf::from("/tmp"), "p");
        t.push(Kind::You, "p");
        t.push(Kind::Claude, "Checked it.\nfailed: no network");
        t.set(Column::NeedsYou, Need::Failed, "no network");
        assert!(!t.cut_off());
        t.push(Kind::You, "try again");
        t.push(Kind::Error, "Claude Code ended with exit status: 1");
        t.set(Column::NeedsYou, Need::Failed, "Claude Code ended with exit status: 1");
        assert!(t.cut_off());
        t.job = "abc".into();
        assert!(!t.cut_off());
    }

    #[test]
    fn cleanup_waits_for_the_issue() {
        let mut t = Task::new(1, "t", PathBuf::from("/tmp"), "p");
        t.set(Column::Done, Need::None, "Ready");
        let now = t.entered + 90_000;
        assert_eq!(t.next_step(now, 1, true), Some(Step::CleanUp));
        t.ticket = "KAA-1".into();
        assert_eq!(t.next_step(t.entered, 1, true), None);
        assert_eq!(t.next_step(now, 1, true), Some(Step::Check));
        assert_eq!(t.next_step(now, 1, false), Some(Step::CleanUp));
        let issue = |state, at| Some(Issue { state, note: String::new(), at });
        t.issue = issue(State::Open, t.entered);
        assert_eq!(t.next_step(now, 1, true), Some(Step::Look));
        assert_eq!(t.next_step(now, 7, true), None);
        t.issue = issue(State::Open, now - 60);
        assert_eq!(t.next_step(now, 1, true), None);
        t.issue = issue(State::Failed, t.entered);
        assert_eq!(t.next_step(now, 7, true), Some(Step::Check));
        t.issue = issue(State::Closed, now);
        assert_eq!(t.next_step(now, 1, true), Some(Step::CleanUp));
        t.set(Column::NeedsYou, Need::Review, "");
        assert_eq!(t.next_step(now, 1, true), None);
    }

    #[test]
    fn signed_out_only_on_sign_in_errors() {
        let mut t = Task::new(1, "t", PathBuf::from("/tmp"), "p");
        t.push(Kind::You, "p");
        t.push(Kind::Claude, "Failed to authenticate: this login reached its time limit and cannot be renewed. Run `claude auth login` to sign in again");
        t.finish_turn("Failed to authenticate: this login reached its time limit and cannot be renewed.");
        assert!(t.signed_out());
        t.push(Kind::Note, "Signed in to claudep again");
        assert!(!t.signed_out());
        assert!(signed_out("Session expired. Please run /login to sign in again."));
        assert!(!signed_out("Failed to authenticate. API Error: 400 duplicate tool_use ID in conversation history."));
        assert!(!signed_out("Fixed it.\nThe error said \"Failed to authenticate: ...\""));
    }

    #[test]
    fn summarizes_tools() {
        let cwd = std::path::Path::new("/home/x/app");
        assert_eq!(tool_summary("Bash", &json!({"command": "pnpm  test\n"}), cwd), "pnpm test");
        assert_eq!(tool_summary("Edit", &json!({"file_path": "/home/x/app/src/a.rs"}), cwd), "src/a.rs");
        assert_eq!(tool_summary("mcp__x__y", &json!({"q": "hi"}), cwd), "hi");
    }

    #[test]
    fn keeps_the_log_small() {
        let mut t = Task::new(1, "t", PathBuf::from("/tmp"), "p");
        for i in 0..LOG_MAX + 5 {
            t.push(Kind::Note, &i.to_string());
        }
        t.push(Kind::Note, "   ");
        assert_eq!(t.log.len(), LOG_MAX);
        assert_eq!(t.log[0].text, "5");
        let long = "x".repeat(ENTRY_MAX + 500);
        for (kind, len) in [(Kind::You, ENTRY_MAX + 500), (Kind::Claude, ENTRY_MAX + 500), (Kind::Error, ENTRY_MAX + 1)]
        {
            t.push(kind, &long);
            assert_eq!(t.log.last().unwrap().text.chars().count(), len);
        }
    }
}
