//! Sets the Soroi Issues issue of a card to Done when you mark the card done. Claude Code does it
//! through the login's Soroi connector, so Dispatch needs no Soroi sign-in of its own.

use std::path::Path;

use crate::accounts::Account;

/// Only these tools run, so the turn can change nothing but the issue.
const TOOLS: [&str; 3] = [
    "mcp__claude_ai_Soroi__list_workspaces",
    "mcp__claude_ai_Soroi__issues_get_issue",
    "mcp__claude_ai_Soroi__issues_update_issue",
];

/// Runs a short Haiku turn and returns its reply. Takes about 15 seconds, so call it off the UI thread.
pub fn close(program: &str, account: &Account, home: &Path, ticket: &str) -> String {
    let prompt = format!(
        "Find the Soroi Issues issue {ticket} in the workspaces where Soroi Issues is on and set its status \
         to Done. Change nothing else. If there is no such issue, or it is already Done or Canceled, change \
         nothing. Reply with one short line: what you did, or why you did nothing."
    );
    let out = crate::mcp::command(program, account.dir.as_deref(), home)
        .args(["-p", &prompt, "--model", "haiku", "--no-session-persistence", "--tools", "", "--allowedTools"])
        .args(TOOLS)
        .stdin(std::process::Stdio::null())
        .output();
    match out {
        Ok(o) => {
            let text = String::from_utf8_lossy(&o.stdout);
            let line = text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default().trim();
            if o.status.success() && !line.is_empty() {
                line.to_string()
            } else {
                format!("Could not set {ticket} to Done: {}", String::from_utf8_lossy(&o.stderr).trim())
            }
        }
        Err(e) => format!("Could not set {ticket} to Done: {e}"),
    }
}
