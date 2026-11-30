//! Talks to the running dunst through `dunstctl` and `busctl`. No D-Bus library.

use std::process::Command;

use serde_json::Value;

use crate::format;
use crate::model::{Note, Server, Urgency};

pub fn run(cmd: &str, args: &[&str]) -> Result<String, String> {
    let out = Command::new(cmd).args(args).output().map_err(|e| format!("cannot run {cmd}: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let out = String::from_utf8_lossy(&out.stdout).trim().to_string();
        Err(if err.is_empty() { out } else { err })
    }
}

pub fn ctl(args: &[&str]) -> Result<String, String> {
    run("dunstctl", args)
}

/// Who owns the notification bus name. An empty name means no notification daemon runs.
pub fn server() -> Server {
    let mut s = Server::default();
    let Ok(out) = run(
        "busctl",
        &[
            "--user",
            "--json=short",
            "call",
            "org.freedesktop.Notifications",
            "/org/freedesktop/Notifications",
            "org.freedesktop.Notifications",
            "GetServerInformation",
        ],
    ) else {
        return s;
    };
    let v: Value = serde_json::from_str(&out).unwrap_or(Value::Null);
    let field = |i: usize| v["data"][i].as_str().unwrap_or_default().to_string();
    s.name = field(0);
    s.version = field(2).split_whitespace().next().unwrap_or_default().to_string();
    if !s.is_dunst() {
        return s;
    }
    s.paused = ctl(&["get-pause-level"]).ok().and_then(|o| o.trim().parse::<u32>().ok()).unwrap_or(0) > 0;
    if let Ok(out) = ctl(&["count"]) {
        for line in out.lines() {
            let Some((k, v)) = line.split_once(':') else {
                continue;
            };
            let n = v.trim().parse().unwrap_or(0);
            match k.trim() {
                "Waiting" => s.waiting = n,
                "Currently displayed" => s.displayed = n,
                _ => {}
            }
        }
    }
    s
}

/// The first part of /proc/sys/kernel/random/boot_id. Dunst time stamps restart at each boot.
pub fn boot_id() -> String {
    std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .map(|s| s.trim().chars().take(8).collect())
        .unwrap_or_default()
}

/// Dunst's history, newest first. `at` is the wall time that the dunst time stamp maps to now.
pub fn history(boot: &str) -> Result<Vec<Note>, String> {
    let out = ctl(&["history"])?;
    let mono = format::monotonic_us();
    let now = format::now();
    Ok(parse_history(&out, boot, mono, now))
}

pub fn parse_history(json: &str, boot: &str, mono_now: i64, now: i64) -> Vec<Note> {
    let v: Value = serde_json::from_str(json).unwrap_or(Value::Null);
    let Some(list) = v["data"][0].as_array() else {
        return Vec::new();
    };
    list.iter()
        .map(|e| {
            let s = |k: &str| e[k]["data"].as_str().unwrap_or_default().to_string();
            let n = |k: &str| e[k]["data"].as_i64().unwrap_or_default();
            let ts = n("timestamp");
            let id = n("id");
            Note {
                key: format!("{boot}-{ts}-{id}"),
                dunst_id: id,
                app: s("appname"),
                summary: format::plain(&s("summary")),
                body: format::plain(&s("body")),
                urgency: Urgency::parse(&s("urgency")),
                category: s("category"),
                icon: s("icon_path"),
                stack_tag: s("stack_tag"),
                urls: s("urls"),
                at: now - (mono_now - ts).max(0) / 1_000_000,
                live: true,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_history() {
        let json = r#"{"type":"aa{sv}","data":[[{"body":{"type":"s","data":"Saved &amp; <b>copied</b>"},
            "summary":{"type":"s","data":"Shot"},"appname":{"type":"s","data":"Viewfinder"},
            "id":{"type":"i","data":8},"timestamp":{"type":"x","data":5000000},
            "urgency":{"type":"s","data":"CRITICAL"}}]]}"#;
        let notes = parse_history(json, "abcd", 65_000_000, 1000);
        assert_eq!(notes.len(), 1);
        let n = &notes[0];
        assert_eq!(n.key, "abcd-5000000-8");
        assert_eq!(n.body, "Saved & copied");
        assert_eq!(n.at, 940);
        assert_eq!(n.urgency, Urgency::Critical);
        assert!(parse_history("not json", "", 0, 0).is_empty());
    }
}
