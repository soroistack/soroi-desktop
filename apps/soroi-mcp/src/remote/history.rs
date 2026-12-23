//! The log of what other devices asked for, one JSON object per line. The person reads it in Tailor.

use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Value, json};

use super::settings::{state_file, write};

const FILE: &str = "remote-log.jsonl";
const KEEP: usize = 1000;

/// `refused` is empty for a request that ran.
pub fn add(agent: &str, tool: &str, args: &Value, refused: &str) {
    let at = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let t = crate::tools::find(tool);
    let line = json!({
        "at": at,
        "agent": agent,
        "tool": tool,
        "title": t.map_or(tool, |t| t.title),
        "changes": t.is_some_and(|t| t.changes),
        "args": args.to_string().chars().take(300).collect::<String>(),
        "refused": refused,
    });
    let file = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(state_file(FILE));
    if let Err(e) = file.and_then(|mut f| writeln!(f, "{line}")) {
        eprintln!("soroi-mcp: log: {e}");
    }
}

/// The newest entries, newest first.
pub fn last(n: usize) -> Vec<Value> {
    let text = std::fs::read_to_string(state_file(FILE)).unwrap_or_default();
    text.lines().rev().filter_map(|l| serde_json::from_str(l).ok()).take(n).collect()
}

/// Drops the oldest entries of a long log.
pub fn trim() -> Result<(), String> {
    let text = std::fs::read_to_string(state_file(FILE)).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= KEEP {
        return Ok(());
    }
    write(&state_file(FILE), &(lines[lines.len() - KEEP..].join("\n") + "\n"))
}
