use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::model::{Agent, AgentState, Ask, Column, Entry, Kind, Need, Task};
use crate::ticket::{Issue, State};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Board {
    pub tasks: Vec<Task>,
    /// The last usage seen per account, so the top bar has numbers before the first turn.
    pub limits: BTreeMap<String, Usage>,
    /// The highest task id ever used. A deleted card's id never comes back, so a late event of
    /// its run cannot reach a new card.
    pub last_id: u64,
    /// Cards that cleanup deleted. The Done column lists them for a day.
    pub cleaned: Vec<Cleaned>,
}

impl Board {
    pub fn new_id(&mut self) -> u64 {
        let max = self.tasks.iter().map(|t| t.id).max().unwrap_or(0);
        self.last_id = self.last_id.max(max) + 1;
        self.last_id
    }

    /// The cleaned cards younger than a day, newest first.
    pub fn recently_cleaned(&self, now: i64) -> impl Iterator<Item = &Cleaned> {
        self.cleaned.iter().rev().filter(move |c| now - c.at < CLEANED_FOR)
    }
}

/// How long the Done column lists a cleaned card, in seconds.
pub const CLEANED_FOR: i64 = 86_400;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cleaned {
    pub title: String,
    pub at: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    pub five_hour: f32,
    pub seven_day: f32,
    /// When each window starts over, in Unix seconds. 0: not known.
    pub five_reset: i64,
    pub seven_reset: i64,
}

impl Usage {
    /// A window that has reset since Claude Code sent the numbers counts as unused.
    pub fn now(&self, now: i64) -> (f32, f32) {
        let fresh = |v: f32, reset: i64| if reset > 0 && now >= reset { 0.0 } else { v };
        (fresh(self.five_hour, self.five_reset), fresh(self.seven_day, self.seven_reset))
    }
}

pub fn path() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("soroi-dispatch").join("tasks.json"))
}

pub fn load() -> Board {
    let Some(p) = path() else { return Board::default() };
    let Ok(text) = std::fs::read_to_string(&p) else { return Board::default() };
    // An unreadable file would be replaced by an empty board on the first save. Keep it aside.
    if serde_json::from_str::<Value>(&text).is_err() {
        let aside = p.with_extension(format!("json.broken-{}", crate::format::now()));
        let _ = std::fs::rename(&p, &aside);
        eprintln!("soroi-dispatch: cannot read {}, kept it as {}", p.display(), aside.display());
        return Board::default();
    }
    parse(&text)
}

/// Locks the board for this window. `None`: another Dispatch window has it open.
/// The lock goes away when the file closes, also when the window crashes.
pub fn lock() -> Option<std::fs::File> {
    let p = path()?.with_file_name("window.lock");
    std::fs::create_dir_all(p.parent()?).ok()?;
    let f = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&p).ok()?;
    match f.try_lock() {
        Ok(()) => Some(f),
        Err(std::fs::TryLockError::WouldBlock) => None,
        // A file system without locks: open anyway rather than never.
        Err(std::fs::TryLockError::Error(_)) => Some(f),
    }
}

/// Asks the open window to come to the front.
pub fn ask_raise() {
    if let Some(p) = path() {
        let _ = std::fs::write(p.with_file_name("raise"), "");
    }
}

/// True once after another start of Dispatch called [`ask_raise`].
pub fn take_raise() -> bool {
    path().is_some_and(|p| std::fs::remove_file(p.with_file_name("raise")).is_ok())
}

const BACKUPS: usize = 10;

/// Copies tasks.json to `backups/` at each start and keeps the newest copies.
pub fn backup() {
    let Some(p) = path() else { return };
    let Some(dir) = p.parent().map(|d| d.join("backups")) else { return };
    if !p.is_file() || std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let _ = std::fs::copy(&p, dir.join(format!("tasks-{ms}.json")));
    let mut old: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    old.sort();
    for f in old.iter().rev().skip(BACKUPS) {
        let _ = std::fs::remove_file(f);
    }
}

/// When the file was last written, to see a write by someone else.
pub type Stamp = Option<(u64, std::time::SystemTime)>;

pub fn stamp() -> Stamp {
    let m = std::fs::metadata(path()?).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// Takes the cards someone else added to the file since `since`, so a save never drops them.
/// Cards with an id this board already used stay as this board has them (or deleted).
pub fn take_newer(board: &mut Board, since: Stamp) -> usize {
    if stamp() == since {
        return 0;
    }
    let disk = load();
    let known = board.last_id.max(board.tasks.iter().map(|t| t.id).max().unwrap_or(0));
    let newer: Vec<Task> = disk.tasks.into_iter().filter(|t| t.id > known).collect();
    board.last_id = board.last_id.max(disk.last_id);
    let n = newer.len();
    board.tasks.extend(newer);
    n
}

/// Writes to a temp file first, so a crash never leaves half a file.
pub fn save(board: &Board) -> Result<(), String> {
    let p = path().ok_or("no data folder")?;
    write(&p, &serialize(board))
}

fn write(p: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = p.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, p).map_err(|e| e.to_string())
}

pub fn serialize(b: &Board) -> String {
    let tasks: Vec<Value> = b
        .tasks
        .iter()
        .map(|t| {
            json!({
                "id": t.id, "title": t.title, "cwd": t.cwd.display().to_string(), "prompt": t.prompt,
                "session": t.session, "account": t.account, "model": t.model, "effort": t.effort, "previews": t.previews, "ticket": t.ticket, "worktrees": t.worktrees, "run": t.run, "run_offset": t.run_offset, "job": t.job,
                "ask": t.ask.as_ref().map(|a| json!({
                    "request_id": a.request_id, "tool": a.tool, "summary": a.summary,
                    "input": a.input, "suggestions": a.suggestions,
                })),
                "column": t.column.key(), "need": t.need.key(), "status": t.status,
                "created": t.created, "updated": t.updated, "entered": t.entered, "cost": t.cost, "context": t.context, "window": t.window, "archived": t.archived, "cleanup": t.cleanup, "cleanup_session": t.cleanup_session,
                "issue": t.issue.as_ref().map(|i| json!({ "state": i.state.key(), "note": i.note, "at": i.at })),
                "left": t.left, "swept": t.swept, "browser": t.browser, "from": t.from,
                "agents": t.agents.iter().map(agent_json).collect::<Vec<_>>(),
                "log": t.log.iter().map(|e| json!([e.kind.key(), e.text, e.at])).collect::<Vec<_>>(),
            })
        })
        .collect();
    let limits: serde_json::Map<String, Value> = b
        .limits
        .iter()
        .map(|(k, u)| (k.clone(), json!([u.five_hour, u.seven_day, u.five_reset, u.seven_reset])))
        .collect();
    let now = crate::format::now();
    let cleaned: Vec<Value> =
        b.cleaned.iter().filter(|c| now - c.at < CLEANED_FOR).map(|c| json!([c.title, c.at])).collect();
    format!(
        "{:#}\n",
        json!({ "version": 1, "last_id": b.last_id, "limits": limits, "cleaned": cleaned, "tasks": tasks })
    )
}

fn agent_json(a: &Agent) -> Value {
    json!({
        "id": a.id, "tool_use": a.tool_use, "kind": a.kind, "description": a.description,
        "prompt": a.prompt, "background": a.background, "state": a.state.key(), "tools": a.tools,
        "tokens": a.tokens, "ms": a.ms, "steps": a.steps, "report": a.report, "started": a.started,
    })
}

fn agent(o: &Value) -> Agent {
    let s = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let n = |k: &str| o.get(k).and_then(Value::as_u64).unwrap_or_default();
    Agent {
        id: s("id"),
        tool_use: s("tool_use"),
        kind: s("kind"),
        description: s("description"),
        prompt: s("prompt"),
        background: o.get("background").and_then(Value::as_bool).unwrap_or_default(),
        state: AgentState::from_key(&s("state")),
        tools: n("tools"),
        tokens: n("tokens"),
        ms: n("ms"),
        steps: strings(o, "steps"),
        report: s("report"),
        started: o.get("started").and_then(Value::as_i64).unwrap_or_default(),
    }
}

/// Skips what it cannot read, so a file from another version still opens.
pub fn parse(text: &str) -> Board {
    let Ok(v) = serde_json::from_str::<Value>(text) else { return Board::default() };
    let s = |o: &Value, k: &str| o.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let i = |o: &Value, k: &str| o.get(k).and_then(Value::as_i64).unwrap_or_default();
    let tasks = v
        .get("tasks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|o| {
            let id = o.get("id")?.as_u64()?;
            let log = o
                .get("log")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|e| {
                    let kind = Kind::from_key(e.get(0)?.as_str()?)?;
                    let at = e.get(2).and_then(Value::as_i64).unwrap_or_default();
                    Some(Entry { kind, text: e.get(1)?.as_str()?.to_string(), at })
                })
                .collect();
            Some(Task {
                id,
                title: s(o, "title"),
                cwd: PathBuf::from(s(o, "cwd")),
                prompt: s(o, "prompt"),
                session: o.get("session").and_then(Value::as_str).map(str::to_string),
                account: s(o, "account"),
                model: s(o, "model"),
                effort: s(o, "effort"),
                ticket: s(o, "ticket"),
                issue: o.get("issue").and_then(|v| {
                    Some(Issue { state: State::from_key(&s(v, "state"))?, note: s(v, "note"), at: i(v, "at") })
                }),
                worktrees: o
                    .get("worktrees")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                    .unwrap_or_default(),
                run: s(o, "run"),
                job: s(o, "job"),
                run_offset: o.get("run_offset").and_then(Value::as_u64).unwrap_or_default(),
                previews: o
                    .get("previews")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                    .unwrap_or_default(),
                // Older files had a Todo column. Its cards wait in Needs you until you send them.
                column: Column::from_key(&s(o, "column")).unwrap_or(Column::NeedsYou),
                need: if s(o, "column") == "todo" { Need::Question } else { Need::from_key(&s(o, "need")) },
                status: s(o, "status"),
                log,
                pushed: 0,
                created: i(o, "created"),
                updated: i(o, "updated"),
                entered: o.get("entered").and_then(Value::as_i64).unwrap_or_else(|| i(o, "updated")),
                cost: o.get("cost").and_then(Value::as_f64).unwrap_or_default(),
                context: o.get("context").and_then(Value::as_u64).unwrap_or_default(),
                window: o.get("window").and_then(Value::as_u64).unwrap_or_default(),
                archived: o.get("archived").and_then(Value::as_bool).unwrap_or_default(),
                cleanup: o.get("cleanup").and_then(Value::as_bool).unwrap_or_default(),
                cleanup_session: o.get("cleanup_session").and_then(Value::as_str).map(str::to_string),
                swept: strings(o, "swept"),
                left: strings(o, "left"),
                agents: o.get("agents").and_then(Value::as_array).into_iter().flatten().map(agent).collect(),
                browser: o.get("browser").and_then(Value::as_bool).unwrap_or_default(),
                from: o.get("from").and_then(Value::as_u64).unwrap_or_default(),
                // A permission question stays open while its turn runs, also across restarts.
                ask: o.get("ask").filter(|a| a.is_object()).map(|a| Ask {
                    request_id: s(a, "request_id"),
                    tool: s(a, "tool"),
                    summary: s(a, "summary"),
                    input: a.get("input").cloned().unwrap_or_default(),
                    suggestions: a.get("suggestions").cloned().unwrap_or_default(),
                }),
            })
        })
        .collect();
    let limits = v
        .get("limits")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(k, a)| {
            let n = |i: usize| a.get(i).and_then(Value::as_f64);
            let reset = |i: usize| n(i).unwrap_or(0.0) as i64;
            Some((
                k.clone(),
                Usage { five_hour: n(0)? as f32, seven_day: n(1)? as f32, five_reset: reset(2), seven_reset: reset(3) },
            ))
        })
        .collect();
    let last_id = v.get("last_id").and_then(Value::as_u64).unwrap_or_default();
    let cleaned = v
        .get("cleaned")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| Some(Cleaned { title: c.get(0)?.as_str()?.to_string(), at: c.get(1)?.as_i64()? }))
        .collect();
    Board { tasks, limits, last_id, cleaned }
}

fn strings(o: &Value, k: &str) -> Vec<String> {
    o.get(k).and_then(Value::as_array).into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut t = Task::new(7, "Fix login", PathBuf::from("/code/app"), "Fix the flaky login test");
        t.session = Some("abc".into());
        t.account = "claudep".into();
        t.set(Column::NeedsYou, Need::Failed, "pnpm missing");
        t.push(Kind::You, "Fix the flaky login test");
        t.push(Kind::Tool, "Bash  pnpm test");
        t.push_script("Read  a.rs");
        t.push_script("Edit  a.rs");
        t.browser = true;
        t.from = 3;
        t.cost = 0.25;
        t.cleanup = true;
        t.cleanup_session = Some("def".into());
        t.left = vec!["branch x".into()];
        t.swept = vec!["deleted /tmp/x".into()];
        t.issue = Some(Issue { state: State::Open, note: "KAA-1 stays open: the phone part".into(), at: 5 });
        t.add_agent(Agent {
            id: "a1".into(),
            tool_use: "toolu_1".into(),
            kind: "Explore".into(),
            description: "Find the login code".into(),
            state: AgentState::Done,
            tools: 3,
            tokens: 4200,
            steps: vec!["Grep  login".into()],
            report: "It is in auth.rs".into(),
            ..Agent::default()
        });
        t.pushed = 0;
        let mut b = Board {
            tasks: vec![t],
            limits: BTreeMap::from([(
                "claudep".into(),
                Usage { five_hour: 0.5, seven_day: 0.25, five_reset: 9, seven_reset: 99 },
            )]),
            last_id: 9,
            cleaned: vec![Cleaned { title: "Old".into(), at: crate::format::now() - 60 }],
        };
        assert_eq!(parse(&serialize(&b)), b);
        assert_eq!(b.tasks[0].log.last().map(|e| e.text.as_str()), Some("Read  a.rs\nEdit  a.rs"));
        b.cleaned.insert(0, Cleaned { title: "Gone".into(), at: crate::format::now() - CLEANED_FOR });
        assert_eq!(parse(&serialize(&b)).cleaned.len(), 1);
        assert_eq!(b.recently_cleaned(crate::format::now()).count(), 1);
        assert_eq!(b.new_id(), 10);
        b.tasks.clear();
        assert_eq!(b.new_id(), 11);
        assert_eq!(parse("not json"), Board::default());
        assert_eq!(parse(r#"{"tasks":[{"title":"no id"}]}"#).tasks.len(), 0);
        let old = parse(r#"{"tasks":[{"id":1,"log":[["you","hi"]]}]}"#);
        assert_eq!(old.tasks[0].log, [crate::model::Entry { kind: Kind::You, text: "hi".into(), at: 0 }]);
    }

    #[test]
    fn one_window_and_no_lost_tasks() {
        let dir = std::env::temp_dir().join(format!("dispatch-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // SAFETY: no other test in this crate reads the environment.
        unsafe { std::env::set_var("XDG_DATA_HOME", &dir) };

        let first = lock().expect("first window gets the lock");
        assert!(lock().is_none(), "second window must not open");
        drop(first);
        // A test that spawns a process at the same time can hold the lock's file in its child
        // until exec closes it, so try again for a moment.
        let free = (0..50).any(|_| {
            lock().is_some() || {
                std::thread::sleep(std::time::Duration::from_millis(20));
                false
            }
        });
        assert!(free, "lock is free after the window closes");

        let task = |id| Task::new(id, "t", PathBuf::from("/"), "p");
        let mut mine = Board { tasks: vec![task(1), task(2)], last_id: 2, ..Default::default() };
        save(&mine).unwrap();
        let since = stamp();
        assert_eq!(take_newer(&mut mine, since), 0);

        // Another writer added task 3 and dropped task 2.
        std::thread::sleep(std::time::Duration::from_millis(20));
        save(&Board { tasks: vec![task(1), task(3)], last_id: 3, ..Default::default() }).unwrap();
        assert_eq!(take_newer(&mut mine, since), 1);
        assert_eq!(mine.tasks.iter().map(|t| t.id).collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!(mine.last_id, 3);

        for _ in 0..BACKUPS + 3 {
            backup();
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        assert_eq!(std::fs::read_dir(dir.join("soroi-dispatch/backups")).unwrap().count(), BACKUPS);

        std::fs::write(path().unwrap(), "{ not json").unwrap();
        assert_eq!(load(), Board::default());
        assert!(!path().unwrap().exists(), "broken file moves aside");
        let kept = std::fs::read_dir(dir.join("soroi-dispatch")).unwrap().flatten();
        assert!(kept.into_iter().any(|e| e.file_name().to_string_lossy().contains("broken")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn writes_atomically() {
        let dir = std::env::temp_dir().join(format!("dispatch-store-atomic-{}", std::process::id()));
        let p = dir.join("tasks.json");
        write(&p, "{}").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "{}");
        assert!(!p.with_extension("json.tmp").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
