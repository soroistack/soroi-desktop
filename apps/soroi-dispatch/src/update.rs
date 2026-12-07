//! Claude Code updates: the installed version against the newest one on its release channel.

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use serde_json::Value;

const RELEASES: &str = "https://downloads.claude.ai/claude-code-releases";

/// The installed Claude Code version, like `2.1.337`.
pub fn installed(program: &str) -> Option<String> {
    let out = Command::new(program).arg("--version").stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let v = text.split_whitespace().next()?;
    parse(v).is_some().then(|| v.to_string())
}

/// The newest version on the channel Claude Code updates from: `autoUpdatesChannel` in the
/// login's settings.json, `latest` when unset.
pub fn latest(config_dir: &Path) -> Option<String> {
    let settings: Value = std::fs::read_to_string(config_dir.join("settings.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    let channel = match settings.get("autoUpdatesChannel").and_then(Value::as_str) {
        Some("stable") => "stable",
        _ => "latest",
    };
    let agent = ureq::Agent::new_with_config(
        ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(15))).build(),
    );
    let body = agent.get(format!("{RELEASES}/{channel}")).call().ok()?.body_mut().read_to_string().ok()?;
    let v = body.trim();
    parse(v).is_some().then(|| v.to_string())
}

/// True when `latest` is a higher version than `installed`.
pub fn newer(installed: &str, latest: &str) -> bool {
    matches!((parse(installed), parse(latest)), (Some(a), Some(b)) if b > a)
}

fn parse(v: &str) -> Option<Vec<u64>> {
    let parts: Option<Vec<u64>> = v.split('.').map(|p| p.parse().ok()).collect();
    parts.filter(|p| p.len() >= 2)
}

/// Runs `claude update`. Returns the last line of its output on failure.
pub fn run(program: &str, home: &Path) -> Result<(), String> {
    let out = Command::new(program)
        .arg("update")
        .current_dir(home)
        .stdin(Stdio::null())
        .env_remove("CLAUDECODE")
        .env_remove("CLAUDE_CODE_ENTRYPOINT")
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    Err(text.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("claude update failed").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(newer("2.1.337", "2.1.338"));
        assert!(newer("2.1.99", "2.1.100"));
        assert!(!newer("2.1.337", "2.1.337"));
        assert!(!newer("2.1.337", "2.1.332"));
        assert!(!newer("2.1.337", "<html>"));
    }
}
