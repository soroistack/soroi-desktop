//! The message of a cleanup turn. Dispatch deletes the card when the turn ends with `result:`.
//!
//! A cleanup runs in a new short session with a brief from the task's transcript. Resuming the
//! task's own session would write its whole old context to the prompt cache again.

use std::path::Path;

use serde_json::Value;

use crate::model::Task;

const RULES: &str = "Remove what this task left behind, and only that:\n\
- Stop the dev servers, watchers and other background processes this task started.\n\
- Remove the git worktrees and branches this task made when their work is merged (check against \
origin's default branch, or the PR or MR state for a squash merge) or when they hold no work.\n\
- Remove dependencies, packages, containers, databases, test data and temporary files you added \
only for this task, when nothing else uses them.\n\
Follow the cleanup rules in CLAUDE.md and in your memory. Never lose unmerged commits or \
uncommitted changes, and never touch the main checkout or what other tasks or the user still use. \
Do not commit, push, release or deploy. When you are not sure, keep it.\n\
End with result: <what you removed> when nothing is left that needs the user. Dispatch then \
deletes this card. End with needs input: when the user must decide, like unmerged work.";

/// For a cleanup that resumes the task's own session, when its transcript is gone.
pub fn resumed() -> String {
    format!("Dispatch cleanup. This task has been in Done for a while and the user does not need it any more. {RULES}")
}

/// Bash commands with these words can leave something behind. Read-only commands stay out of the brief.
#[rustfmt::skip]
const MARKS: &[&str] = &[
    "worktree add", "checkout -b", "switch -c", "git clone", "docker run", "docker compose",
    "podman run", "createdb", "create database", "npm i", "pnpm add", "pnpm i", "yarn add", "bun add",
    "bun i", "cargo install", "pip install", "pacman -s", "yay -s", "paru -s", "brew install", "systemctl",
    "nohup", "setsid", "disown", "mkdir", "mktemp", "ln -s", "tmux",
];
const MAX_ITEMS: usize = 60;
const ITEM_CHARS: usize = 200;
const PROMPT_CHARS: usize = 1500;
const LAST_CHARS: usize = 3000;

/// The cleanup message with what the task did. None when the transcript has nothing to read.
pub fn brief(t: &Task, transcript: &Path, days: i64) -> Option<String> {
    let text = std::fs::read_to_string(transcript).ok()?;
    let (items, last) = scan(&text);
    if items.is_empty() && last.is_empty() {
        return None;
    }
    let mut m = format!(
        "Dispatch cleanup of the task \"{}\". It ran in {} in another Claude Code session and has been \
         in Done for {days} days. The user does not need it any more. {RULES}\n\n\
         Below is what the task did, from its session. Much of it can be gone already, so check the \
         current state yourself (like `git worktree list`, `git branch`, `ps`, `ss -ltnp`).\n\n\
         The task's prompt:\n{}\n",
        t.title,
        t.cwd.display(),
        cut(&t.prompt, PROMPT_CHARS),
    );
    if !last.is_empty() {
        m.push_str(&format!("\nClaude's last message in the task:\n{}\n", tail(&last, LAST_CHARS)));
    }
    if !items.is_empty() {
        m.push_str("\nCommands of the task that can leave something behind, oldest first:\n");
        for i in &items {
            m.push_str(&format!("- {i}\n"));
        }
    }
    Some(m)
}

/// The tool calls worth a look and Claude's last text, from a session transcript.
fn scan(text: &str) -> (Vec<String>, String) {
    let mut items: Vec<String> = Vec::new();
    let mut last = String::new();
    // Transcripts can be tens of MB. Only assistant lines hold tool calls, so the rest is not parsed.
    for line in text.lines().filter(|l| l.contains("\"assistant\"")) {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if v.get("type").and_then(Value::as_str) != Some("assistant")
            || v.get("isSidechain").and_then(Value::as_bool) == Some(true)
        {
            continue;
        }
        let blocks = v.pointer("/message/content").and_then(Value::as_array).into_iter().flatten();
        for b in blocks {
            match b.get("type").and_then(Value::as_str) {
                Some("text") => {
                    let t = b.get("text").and_then(Value::as_str).unwrap_or_default().trim();
                    if !t.is_empty() {
                        last = t.to_string();
                    }
                }
                Some("tool_use") => {
                    let name = b.get("name").and_then(Value::as_str).unwrap_or_default();
                    if let Some(item) = item(name, b.get("input").unwrap_or(&Value::Null)) {
                        items.retain(|i| *i != item);
                        items.push(item);
                    }
                }
                _ => {}
            }
        }
    }
    let skip = items.len().saturating_sub(MAX_ITEMS);
    (items.split_off(skip), last)
}

fn item(name: &str, input: &Value) -> Option<String> {
    let s = |k: &str| input.get(k).and_then(Value::as_str).unwrap_or_default();
    match name {
        "Bash" => {
            let cmd = s("command");
            let low = cmd.to_lowercase();
            let background = input.get("run_in_background").and_then(Value::as_bool) == Some(true);
            if !background && !MARKS.iter().any(|m| low.contains(m)) {
                return None;
            }
            let tag = if background { " (in the background)" } else { "" };
            Some(format!("`{}`{tag}", cut(&cmd.replace('\n', "; "), ITEM_CHARS)))
        }
        "EnterWorktree" => Some(format!("EnterWorktree {}", cut(&input.to_string(), ITEM_CHARS))),
        "Write" => {
            let path = s("file_path");
            let outside = ["/tmp/", "/.cache/", "/.local/", "/.config/"].iter().any(|p| path.contains(p));
            outside.then(|| format!("Write {path}"))
        }
        _ => None,
    }
}

fn cut(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max { s.to_string() } else { format!("{}…", s.chars().take(max).collect::<String>()) }
}

fn tail(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max { s.to_string() } else { format!("…{}", s.chars().skip(n - max).collect::<String>()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn line(content: Value) -> String {
        json!({ "type": "assistant", "message": { "content": content } }).to_string()
    }

    #[test]
    fn keeps_what_leaves_something_behind() {
        let text = [
            line(json!([{ "type": "tool_use", "name": "Bash", "input": { "command": "git status" } }])),
            line(json!([{ "type": "tool_use", "name": "Bash", "input": {
                "command": "git worktree add .claude/worktrees/x -b x" } }])),
            line(json!([{ "type": "tool_use", "name": "Bash", "input": {
                "command": "pnpm dev --port 3001", "run_in_background": true } }])),
            line(json!([{ "type": "tool_use", "name": "Write", "input": { "file_path": "/home/u/Code/a.rs" } }])),
            line(json!([{ "type": "tool_use", "name": "Write", "input": { "file_path": "/tmp/x/run.sh" } }])),
            line(json!([{ "type": "tool_use", "name": "mcp__dokkr__create_database", "input": { "name": "t" } }])),
            line(json!([{ "type": "text", "text": "First" }])),
            json!({ "type": "assistant", "isSidechain": true, "message": { "content": [
                { "type": "text", "text": "Agent" }] } })
            .to_string(),
            line(json!([{ "type": "text", "text": "Worktree x, dev server on :3001.\nresult: done" }])),
            "not json".into(),
        ]
        .join("\n");
        let (items, last) = scan(&text);
        assert_eq!(
            items,
            vec![
                "`git worktree add .claude/worktrees/x -b x`",
                "`pnpm dev --port 3001` (in the background)",
                "Write /tmp/x/run.sh",
            ]
        );
        assert_eq!(last, "Worktree x, dev server on :3001.\nresult: done");
    }

    #[test]
    fn repeats_once_at_the_last_place() {
        let mk = |c: &str| line(json!([{ "type": "tool_use", "name": "Bash", "input": { "command": c } }]));
        let text = [mk("mkdir /tmp/a"), mk("mkdir /tmp/b"), mk("mkdir /tmp/a")].join("\n");
        assert_eq!(scan(&text).0, vec!["`mkdir /tmp/b`", "`mkdir /tmp/a`"]);
    }

    #[test]
    fn brief_names_the_task() {
        let dir = std::env::temp_dir().join(format!("dispatch-cleanup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("s.jsonl");
        let t = Task::new(3, "Fix login", std::path::PathBuf::from("/code/app"), "Fix the login test");
        std::fs::write(&file, "").unwrap();
        assert_eq!(brief(&t, &file, 7), None);
        let cmd = line(json!([{ "type": "tool_use", "name": "Bash", "input": { "command": "git worktree add w" } }]));
        std::fs::write(&file, cmd).unwrap();
        let b = brief(&t, &file, 7).unwrap();
        assert!(b.contains("\"Fix login\". It ran in /code/app"));
        assert!(b.contains("Fix the login test"));
        assert!(b.contains("- `git worktree add w`"));
        assert!(!b.contains("last message"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
