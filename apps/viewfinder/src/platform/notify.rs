use std::process::{Child, Command, Stdio};

/// One stack tag, so each new notice replaces the last one instead of piling up.
const TAG: &str = "string:x-dunst-stack-tag:viewfinder";

pub fn send(summary: &str, body: &str) {
    if super::dry() {
        eprintln!("dry: notice {summary}: {body}");
        return;
    }
    let _ = Command::new("notify-send")
        .args(["-a", "Viewfinder", "-h", TAG, summary, body])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

pub fn error(summary: &str, body: &str) {
    if super::dry() {
        eprintln!("dry: error notice {summary}: {body}");
        return;
    }
    let _ = Command::new("notify-send")
        .args([
            "-a",
            "Viewfinder",
            "-u",
            "critical",
            "-h",
            TAG,
            summary,
            body,
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// A notice that stays until it is clicked. The child prints `default` when the user clicks it.
pub fn sticky_action(summary: &str, body: &str, label: &str) -> Option<Child> {
    if super::dry() {
        eprintln!("dry: sticky notice {summary}");
        return None;
    }
    Command::new("notify-send")
        .args([
            "-a",
            "Viewfinder",
            "-t",
            "0",
            "-h",
            TAG,
            "-A",
            &format!("default={label}"),
            summary,
            body,
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()
}
