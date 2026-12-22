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

/// How the note of a failed try starts. The card finds the failure by it.
pub const FAILED: &str = "Could not set ";

/// Runs a short Haiku turn and returns its reply. Takes about 15 seconds, so call it off the UI thread.
pub fn close(program: &str, account: &Account, home: &Path, ticket: &str) -> String {
    let prompt = format!(
        "Find the Soroi Issues issue {ticket} in the workspaces where Soroi Issues is on and set its status \
         to Done. Change nothing else. If there is no such issue, or it is already Done or Canceled, change \
         nothing. Reply with one short line: what you did, or why you did nothing. If you cannot reach Soroi \
         Issues or the update fails, start the line with \"Failed:\" and say why."
    );
    // Without ToolSearch, Claude Code puts the tools of every MCP server in the prompt, which gets too long.
    let out = crate::mcp::command(program, account.dir.as_deref(), home)
        .args(["-p", &prompt, "--model", "haiku", "--no-session-persistence", "--tools", "ToolSearch"])
        .args(["--permission-mode", "dontAsk", "--allowedTools"])
        .args(TOOLS)
        .stdin(std::process::Stdio::null())
        .output();
    match out {
        Ok(o) => {
            note(ticket, o.status.success(), &String::from_utf8_lossy(&o.stdout), &String::from_utf8_lossy(&o.stderr))
        }
        Err(e) => failed(ticket, &e.to_string()),
    }
}

fn failed(ticket: &str, why: &str) -> String {
    format!("{FAILED}{ticket} to Done: {}", crate::format::line(why, 200))
}

/// The note for the card. Claude Code writes some errors to stdout, like a prompt that is too long.
fn note(ticket: &str, ok: bool, stdout: &str, stderr: &str) -> String {
    let line = stdout.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default().trim();
    if ok && let Some(why) = line.strip_prefix("Failed:") {
        return failed(ticket, why);
    }
    if ok && !line.is_empty() {
        return line.to_string();
    }
    let why = [stdout, stderr].into_iter().find(|s| !s.trim().is_empty());
    failed(ticket, why.unwrap_or("Claude Code gave no reason"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_says_why() {
        assert_eq!(note("KAA-1", true, "Set KAA-1 to Done.\n", "a warning"), "Set KAA-1 to Done.");
        let long = "Prompt is too long, the request is ~1064971 tokens (limit 1000000)\n";
        assert_eq!(note("KAA-1", false, long, ""), format!("Could not set KAA-1 to Done: {}", long.trim()));
        assert_eq!(note("KAA-1", false, "", "no login\n"), "Could not set KAA-1 to Done: no login");
        assert_eq!(note("KAA-1", true, "Failed: no Soroi tools", ""), "Could not set KAA-1 to Done: no Soroi tools");
        assert!(note("KAA-1", false, &"x".repeat(5000), "").chars().count() < 250);
    }
}
