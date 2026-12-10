//! Transcript reading for cleanup, and the message of a cleanup turn. Dispatch cleans up by
//! itself (see sweep.rs). Claude gets a turn only when you reply to what Dispatch kept, and a
//! `result:` then deletes the card.

use std::path::Path;

use serde_json::Value;

/// The first message of a cleanup turn: what Dispatch kept and your answer about it. It starts a
/// new short session, so the task's long context is not written to the prompt cache again.
pub fn kept(title: &str, cwd: &Path, done: &[String], kept: &[String], reply: &str) -> String {
    let list = |v: &[String]| v.iter().map(|i| format!("- {i}")).collect::<Vec<_>>().join("\n");
    let mut m = format!(
        "Dispatch cleanup of the task \"{title}\", which ran in {}. The task is done and the user does not \
         need it any more. Dispatch removed what it could by itself",
        cwd.display()
    );
    if done.is_empty() {
        m.push_str(".\n");
    } else {
        m.push_str(&format!(":\n{}\n", list(done)));
    }
    m.push_str(&format!(
        "\nIt kept this work of the task, which is on no remote:\n{}\n\nThe user's answer about them:\n{reply}\n\n\
         Do what the user says about these, and only that. Check the current state first. Follow the cleanup \
         rules in CLAUDE.md and in your memory. Never lose unmerged commits or uncommitted changes unless the \
         user says so. Do not commit, push, release or deploy.\n\
         End with result: <what you removed> when nothing is left that needs the user. Dispatch then deletes \
         this card. End with needs input: when the user must decide more.",
        list(kept)
    ));
    m
}

/// Every tool call of the main session, oldest first, by name and input.
pub fn tools(text: &str) -> Vec<(String, Value)> {
    blocks(text)
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"))
        .map(|b| {
            let name = b.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
            (name, b.get("input").cloned().unwrap_or(Value::Null))
        })
        .collect()
}

/// The content blocks of Claude's messages in the main session. Agents' messages stay out.
fn blocks(text: &str) -> impl Iterator<Item = Value> + '_ {
    // Transcripts can be tens of MB. Only assistant lines hold tool calls, so the rest is not parsed.
    text.lines()
        .filter(|l| l.contains("\"assistant\""))
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|v| {
            v.get("type").and_then(Value::as_str) == Some("assistant")
                && v.get("isSidechain").and_then(Value::as_bool) != Some(true)
        })
        .flat_map(|v| match v.pointer("/message/content") {
            Some(Value::Array(a)) => a.clone(),
            _ => Vec::new(),
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn line(content: Value) -> String {
        json!({ "type": "assistant", "message": { "content": content } }).to_string()
    }

    #[test]
    fn reads_main_session_tool_calls() {
        let text = [
            line(json!([{ "type": "tool_use", "name": "Bash", "input": { "command": "git status" } }])),
            line(json!([{ "type": "text", "text": "hi" }])),
            json!({ "type": "assistant", "isSidechain": true, "message": { "content": [
                { "type": "tool_use", "name": "Bash", "input": { "command": "agent" } }] } })
            .to_string(),
            "not json".into(),
        ]
        .join("\n");
        assert_eq!(tools(&text), vec![("Bash".to_string(), json!({ "command": "git status" }))]);
    }

    #[test]
    fn message_lists_what_was_kept() {
        let m = kept("Fix login", Path::new("/code/app"), &[], &["branch y".into()], "delete it");
        assert!(m.contains("\"Fix login\", which ran in /code/app"));
        assert!(m.contains("by itself.\n"));
        assert!(m.contains("- branch y\n\nThe user's answer about them:\ndelete it"));
    }
}
